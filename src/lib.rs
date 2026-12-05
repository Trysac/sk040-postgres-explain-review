// The README is the crate documentation, so its usage example runs as a doc test.
#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

mod format;
mod parser;
mod rules;

use std::fmt;
use std::fs;
use std::path::Path;

pub use format::{format_analysis, format_diff};
pub use parser::{MAX_INPUT_BYTES, MAX_PARSE_DEPTH, parse_plan};
pub use rules::{evaluate_plan, evaluate_sql};

/// Stable error type returned by all fallible library operations.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Input was empty or contained only whitespace.
    Blank,
    /// Input exceeded the maximum allowed byte length.
    InputTooLarge {
        /// Actual input byte size.
        size: usize,
        /// Maximum allowed byte size.
        limit: usize,
    },
    /// Nested plan or `JSON` structure exceeded the maximum recursion depth.
    DepthLimitExceeded {
        /// Maximum allowed depth.
        limit: usize,
    },
    /// Input could not be parsed as a valid `JSON` or text `EXPLAIN` plan.
    InvalidPlan(String),
    /// File I/O failure.
    Io(String),
    /// Invalid CLI arguments or flags.
    Usage(String),
}

impl Error {
    /// Returns a stable machine-readable error code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Blank => "ERR_BLANK_INPUT",
            Self::InputTooLarge { .. } => "ERR_INPUT_TOO_LARGE",
            Self::DepthLimitExceeded { .. } => "ERR_DEPTH_LIMIT_EXCEEDED",
            Self::InvalidPlan(_) => "ERR_INVALID_PLAN",
            Self::Io(_) => "ERR_IO",
            Self::Usage(_) => "ERR_USAGE",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank => f.write_str("input is blank"),
            Self::InputTooLarge { size, limit } => {
                write!(f, "input size {size} exceeds limit of {limit} bytes")
            }
            Self::DepthLimitExceeded { limit } => {
                write!(f, "input nesting depth exceeds limit of {limit}")
            }
            Self::InvalidPlan(msg) => write!(f, "invalid plan: {msg}"),
            Self::Io(msg) => write!(f, "io error: {msg}"),
            Self::Usage(msg) => write!(f, "usage error: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

/// Rule identifiers supported by `postgres-explain-review`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuleId {
    /// `SK040-R01`: `Seq Scan` with filter discarding more than 90% of rows.
    R01SeqScanHighFilterDiscard,
    /// `SK040-R02`: Row estimate off by more than 10x or less than 0.1x.
    R02BadRowEstimate,
    /// `SK040-R03`: Sort operation spilling to disk (`Sort Method: external`).
    R03ExternalSort,
    /// `SK040-R04`: `Nested Loop` with many iterations over an unindexed inner child.
    R04NestedLoopUnindexedInner,
    /// `SK040-R05`: High `Rows Removed by Filter` on an `Index Scan`.
    R05IndexScanHighFilterDiscard,
    /// `SK040-R06`: `SQL` query anti-patterns (`SELECT *`, `LIKE '%x'`, function over column).
    R06SqlAntiPattern,
    /// `SK040-R07`: Plan exported without `ANALYZE` runtime statistics.
    R07MissingAnalyze,
}

impl RuleId {
    /// Stable string identifier for the rule.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::R01SeqScanHighFilterDiscard => "SK040-R01",
            Self::R02BadRowEstimate => "SK040-R02",
            Self::R03ExternalSort => "SK040-R03",
            Self::R04NestedLoopUnindexedInner => "SK040-R04",
            Self::R05IndexScanHighFilterDiscard => "SK040-R05",
            Self::R06SqlAntiPattern => "SK040-R06",
            Self::R07MissingAnalyze => "SK040-R07",
        }
    }
}

impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Severity of a diagnostic finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Warning finding that deserves attention.
    Warning,
    /// Error finding indicating a major performance bottleneck.
    Error,
}

impl Severity {
    /// Lowercase text representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// Supported output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Structured `JSON` output.
    Json,
    /// Human-readable Markdown report.
    Markdown,
}

impl OutputFormat {
    /// Parses a `--format` value (`json` or `md`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Usage`] if the format string is not `json` or `md`.
    pub fn parse(raw: &str) -> Result<Self, Error> {
        match raw.trim() {
            "json" => Ok(Self::Json),
            "md" | "markdown" => Ok(Self::Markdown),
            other => Err(Error::Usage(format!(
                "unsupported format '{}', expected 'json' or 'md'",
                truncate_safe(other)
            ))),
        }
    }
}

/// A normalized node in a Postgres execution plan.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanNode {
    /// Operator type, e.g. `Seq Scan`, `Index Scan`, `Nested Loop`, `Sort`.
    pub node_type: String,
    /// Target relation/table name if applicable.
    pub relation_name: Option<String>,
    /// Index name if applicable.
    pub index_name: Option<String>,
    /// 1-based line number in the input file.
    pub line: usize,
    /// Planner startup cost.
    pub startup_cost: f64,
    /// Planner total cost.
    pub total_cost: f64,
    /// Planner estimated rows per loop.
    pub plan_rows: f64,
    /// Actual rows emitted per loop (`None` if `ANALYZE` was not used).
    pub actual_rows: Option<f64>,
    /// Actual loops executed (`None` if `ANALYZE` was not used).
    pub actual_loops: Option<f64>,
    /// Actual total time in milliseconds per loop (`None` if `ANALYZE` was not used).
    pub actual_total_time_ms: Option<f64>,
    /// Computed inclusive time (`actual_total_time_ms * actual_loops`).
    pub inclusive_time_ms: f64,
    /// Computed exclusive self time (`inclusive_time_ms - sum(children.inclusive_time_ms)`).
    pub self_time_ms: f64,
    /// Filter expression if present.
    pub filter: Option<String>,
    /// Rows discarded by `Filter`.
    pub rows_removed_by_filter: Option<f64>,
    /// Sort method (e.g. `external merge`, `quicksort`).
    pub sort_method: Option<String>,
    /// Sort space type (e.g. `Disk`, `Memory`).
    pub sort_space_type: Option<String>,
    /// Child plan nodes.
    pub children: Vec<PlanNode>,
}

impl PlanNode {
    /// Human-readable label combining `node_type` and `relation_name` or `index_name`.
    #[must_use]
    pub fn display_label(&self) -> String {
        if let Some(rel) = &self.relation_name {
            format!("{} on {rel}", self.node_type)
        } else if let Some(idx) = &self.index_name {
            format!("{} using {idx}", self.node_type)
        } else {
            self.node_type.clone()
        }
    }
}

/// A single diagnostic finding produced by a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Rule identifier (`SK040-R01` .. `SK040-R07`).
    pub rule_id: RuleId,
    /// Severity level.
    pub severity: Severity,
    /// Source file path.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// Target plan node or `SQL Query`.
    pub node: String,
    /// Explanation of the detected issue.
    pub message: String,
    /// Actionable fix recommendation.
    pub recommendation: String,
}

/// Summary of the most expensive node by self time.
#[derive(Debug, Clone, PartialEq)]
pub struct BottleneckNode {
    /// Display label of the node.
    pub node: String,
    /// Exclusive self time in milliseconds.
    pub self_time_ms: f64,
    /// Inclusive time in milliseconds.
    pub inclusive_time_ms: f64,
}

/// Complete report for an `analyze` invocation.
#[derive(Debug, Clone, PartialEq)]
pub struct AnalysisReport {
    /// Analyzed plan path.
    pub plan_file: String,
    /// Optional `SQL` path.
    pub sql_file: Option<String>,
    /// Whether `ANALYZE` execution metrics were present.
    pub has_analyze: bool,
    /// Root plan node with computed self times.
    pub root: Option<PlanNode>,
    /// Node with the highest exclusive `self_time_ms`.
    pub bottleneck: Option<BottleneckNode>,
    /// Deterministic list of findings.
    pub findings: Vec<Finding>,
}

/// Comparison report between two plans (`diff <before> <after>`).
#[derive(Debug, Clone, PartialEq)]
pub struct DiffReport {
    /// Path to the baseline plan.
    pub before_file: String,
    /// Path to the updated plan.
    pub after_file: String,
    /// Total planner cost before.
    pub before_cost: f64,
    /// Total planner cost after.
    pub after_cost: f64,
    /// Total execution time in ms before (`None` if no `ANALYZE`).
    pub before_time_ms: Option<f64>,
    /// Total execution time in ms after (`None` if no `ANALYZE`).
    pub after_time_ms: Option<f64>,
    /// Findings count in baseline plan.
    pub before_findings_count: usize,
    /// Findings count in updated plan.
    pub after_findings_count: usize,
    /// Rule IDs resolved in the updated plan.
    pub resolved_rules: Vec<String>,
    /// Remaining findings in the updated plan.
    pub remaining_findings: Vec<Finding>,
}

/// Trims surrounding whitespace and lower-cases the text.
///
/// # Errors
///
/// Returns [`Error::Blank`] when nothing is left after trimming.
pub fn normalize(input: &str) -> Result<String, Error> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(Error::InputTooLarge {
            size: input.len(),
            limit: MAX_INPUT_BYTES,
        });
    }
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(Error::Blank);
    }
    Ok(trimmed.to_lowercase())
}

/// Analyzes raw plan text (or `SQL` text if `plan_name` ends with `.sql`) and optional `SQL` text.
///
/// # Errors
///
/// Returns [`Error`] if the input is blank, exceeds size or depth limits, or is not a valid
/// Postgres `EXPLAIN` plan or `SQL` query.
pub fn analyze_str(
    plan_content: &str,
    plan_name: &str,
    sql_content: Option<&str>,
    sql_name: Option<&str>,
) -> Result<AnalysisReport, Error> {
    if plan_content.len() > MAX_INPUT_BYTES {
        return Err(Error::InputTooLarge {
            size: plan_content.len(),
            limit: MAX_INPUT_BYTES,
        });
    }
    if plan_content.trim().is_empty() {
        return Err(Error::Blank);
    }

    let is_sql_only = Path::new(plan_name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"))
        && !plan_content.trim_start().starts_with('[')
        && !plan_content.trim_start().starts_with('{')
        && !plan_content.contains("(cost=");

    let mut findings = Vec::new();
    let mut root_node = None;
    let mut has_analyze = false;
    let mut bottleneck = None;

    if is_sql_only {
        findings.extend(evaluate_sql(plan_content, plan_name));
    } else {
        let parsed = parse_plan(plan_content)?;
        has_analyze = parsed.has_analyze;
        let (plan_findings, top_bottleneck) = evaluate_plan(&parsed.root, plan_name, has_analyze);
        findings.extend(plan_findings);
        if let Some(embedded_sql) = &parsed.query_text {
            findings.extend(evaluate_sql(embedded_sql, plan_name));
        }
        bottleneck = top_bottleneck;
        root_node = Some(parsed.root);
    }

    if let Some(sql_raw) = sql_content {
        if sql_raw.len() > MAX_INPUT_BYTES {
            return Err(Error::InputTooLarge {
                size: sql_raw.len(),
                limit: MAX_INPUT_BYTES,
            });
        }
        let target_name = sql_name.unwrap_or("query.sql");
        findings.extend(evaluate_sql(sql_raw, target_name));
    }

    findings.sort_by(|a, b| {
        a.rule_id
            .cmp(&b.rule_id)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.node.cmp(&b.node))
            .then_with(|| a.message.cmp(&b.message))
    });
    findings.dedup();

    Ok(AnalysisReport {
        plan_file: plan_name.to_string(),
        sql_file: sql_name.map(ToString::to_string),
        has_analyze,
        root: root_node,
        bottleneck,
        findings,
    })
}

/// Reads files from disk and runs [`analyze_str`].
///
/// # Errors
///
/// Returns [`Error::Io`] when a file cannot be read, or any [`Error`] from [`analyze_str`].
pub fn analyze_files(plan_path: &Path, sql_path: Option<&Path>) -> Result<AnalysisReport, Error> {
    let plan_name = plan_path.to_string_lossy().into_owned();
    let plan_content = read_bounded_file(plan_path)?;
    let (sql_content, sql_name) = if let Some(sp) = sql_path {
        let sc = read_bounded_file(sp)?;
        (Some(sc), Some(sp.to_string_lossy().into_owned()))
    } else {
        (None, None)
    };
    analyze_str(
        &plan_content,
        &plan_name,
        sql_content.as_deref(),
        sql_name.as_deref(),
    )
}

/// Compares two plans (`before` and `after`) and computes cost, time, and finding deltas.
///
/// # Errors
///
/// Returns [`Error`] if either plan cannot be parsed.
pub fn diff_str(
    before_content: &str,
    before_name: &str,
    after_content: &str,
    after_name: &str,
) -> Result<DiffReport, Error> {
    let before_report = analyze_str(before_content, before_name, None, None)?;
    let after_report = analyze_str(after_content, after_name, None, None)?;

    let before_root = before_report
        .root
        .as_ref()
        .ok_or_else(|| Error::InvalidPlan("before input is not an EXPLAIN plan".to_string()))?;
    let after_root = after_report
        .root
        .as_ref()
        .ok_or_else(|| Error::InvalidPlan("after input is not an EXPLAIN plan".to_string()))?;

    let mut resolved_rules: Vec<String> = before_report
        .findings
        .iter()
        .map(|f| f.rule_id.as_str().to_string())
        .filter(|r| {
            !after_report
                .findings
                .iter()
                .any(|af| af.rule_id.as_str() == r)
        })
        .collect();
    resolved_rules.sort();
    resolved_rules.dedup();

    Ok(DiffReport {
        before_file: before_name.to_string(),
        after_file: after_name.to_string(),
        before_cost: before_root.total_cost,
        after_cost: after_root.total_cost,
        before_time_ms: before_report
            .has_analyze
            .then_some(before_root.inclusive_time_ms),
        after_time_ms: after_report
            .has_analyze
            .then_some(after_root.inclusive_time_ms),
        before_findings_count: before_report.findings.len(),
        after_findings_count: after_report.findings.len(),
        resolved_rules,
        remaining_findings: after_report.findings,
    })
}

/// Compares two plan files on disk.
///
/// # Errors
///
/// Returns [`Error`] if either file is unreadable or invalid.
pub fn diff_files(before_path: &Path, after_path: &Path) -> Result<DiffReport, Error> {
    let before_name = before_path.to_string_lossy().into_owned();
    let after_name = after_path.to_string_lossy().into_owned();
    let before_content = read_bounded_file(before_path)?;
    let after_content = read_bounded_file(after_path)?;
    diff_str(&before_content, &before_name, &after_content, &after_name)
}

/// Executes the CLI command line arguments and returns `(exit_code, stdout, stderr)`.
#[must_use]
pub fn run_cli<I, S>(args: I) -> (i32, String, String)
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let collected: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    match run_cli_inner(&collected) {
        Ok((code, out)) => (code, out, String::new()),
        Err(err) => (2, String::new(), format!("error [{}]: {err}\n", err.code())),
    }
}

fn run_cli_inner(args: &[String]) -> Result<(i32, String), Error> {
    let rest = if args.first().is_some_and(|a| {
        let p = std::path::Path::new(a);
        let file_stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(a);
        file_stem.ends_with("postgres-explain-review")
            || file_stem.ends_with("trysac-postgres-explain-review")
            || a.ends_with("postgres-explain-review")
            || a.ends_with("postgres-explain-review.exe")
            || a.ends_with("trysac-postgres-explain-review")
            || a.ends_with("trysac-postgres-explain-review.exe")
    }) {
        &args[1..]
    } else {
        args
    };

    if rest.is_empty() {
        return Err(Error::Usage(
            "missing command; expected 'analyze <plan>' or 'diff <before> <after>'".to_string(),
        ));
    }

    match rest[0].as_str() {
        "-h" | "--help" | "help" => Ok((0, help_text())),
        "analyze" => run_analyze_cmd(&rest[1..]),
        "diff" => run_diff_cmd(&rest[1..]),
        other if !other.starts_with('-') => run_analyze_cmd(rest),
        other => Err(Error::Usage(format!(
            "unknown command or option '{}'",
            truncate_safe(other)
        ))),
    }
}

fn run_analyze_cmd(args: &[String]) -> Result<(i32, String), Error> {
    let mut plan_arg: Option<String> = None;
    let mut sql_arg: Option<String> = None;
    let mut format = OutputFormat::Markdown;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sql" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| Error::Usage("--sql requires a file path".to_string()))?;
                sql_arg = Some(val.clone());
            }
            "--format" | "-f" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| Error::Usage("--format requires 'json' or 'md'".to_string()))?;
                format = OutputFormat::parse(val)?;
            }
            flag if flag.starts_with("--format=") => {
                format = OutputFormat::parse(&flag["--format=".len()..])?;
            }
            flag if flag.starts_with("--sql=") => {
                sql_arg = Some(flag["--sql=".len()..].to_string());
            }
            flag if flag.starts_with('-') => {
                return Err(Error::Usage(format!(
                    "unknown flag '{}'",
                    truncate_safe(flag)
                )));
            }
            positional => {
                if plan_arg.is_some() {
                    return Err(Error::Usage(format!(
                        "unexpected extra argument '{}'",
                        truncate_safe(positional)
                    )));
                }
                plan_arg = Some(positional.to_string());
            }
        }
        i += 1;
    }

    let plan_path_str =
        plan_arg.ok_or_else(|| Error::Usage("missing <plan> file path for analyze".to_string()))?;
    let report = analyze_files(Path::new(&plan_path_str), sql_arg.as_deref().map(Path::new))?;
    let rendered = format_analysis(&report, format);
    let exit_code = i32::from(!report.findings.is_empty());
    Ok((exit_code, rendered))
}

fn run_diff_cmd(args: &[String]) -> Result<(i32, String), Error> {
    let mut positionals: Vec<String> = Vec::new();
    let mut format = OutputFormat::Markdown;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--format" | "-f" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| Error::Usage("--format requires 'json' or 'md'".to_string()))?;
                format = OutputFormat::parse(val)?;
            }
            flag if flag.starts_with("--format=") => {
                format = OutputFormat::parse(&flag["--format=".len()..])?;
            }
            flag if flag.starts_with('-') => {
                return Err(Error::Usage(format!(
                    "unknown flag '{}'",
                    truncate_safe(flag)
                )));
            }
            pos => positionals.push(pos.to_string()),
        }
        i += 1;
    }

    if positionals.len() != 2 {
        return Err(Error::Usage(
            "diff requires exactly two arguments: <before> <after>".to_string(),
        ));
    }

    let diff = diff_files(Path::new(&positionals[0]), Path::new(&positionals[1]))?;
    let rendered = format_diff(&diff, format);
    let exit_code = i32::from(!diff.remaining_findings.is_empty());
    Ok((exit_code, rendered))
}

fn read_bounded_file(path: &Path) -> Result<String, Error> {
    let meta = fs::metadata(path).map_err(|e| {
        Error::Io(format!(
            "cannot access '{}': {}",
            truncate_safe(&path.to_string_lossy()),
            e
        ))
    })?;
    let len = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    if len > MAX_INPUT_BYTES {
        return Err(Error::InputTooLarge {
            size: len,
            limit: MAX_INPUT_BYTES,
        });
    }
    fs::read_to_string(path).map_err(|e| {
        Error::Io(format!(
            "cannot read '{}': {}",
            truncate_safe(&path.to_string_lossy()),
            e
        ))
    })
}

pub(crate) fn truncate_safe(input: &str) -> String {
    const MAX_CHARS: usize = 120;
    let mut out = String::new();
    for (idx, ch) in input.chars().enumerate() {
        if idx >= MAX_CHARS {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

fn help_text() -> String {
    "postgres-explain-review\n\
Usage:\n  \
  postgres-explain-review analyze <plan> [--sql query.sql] [--format json|md]\n  \
  postgres-explain-review diff <before> <after> [--format json|md]\n"
        .to_string()
}

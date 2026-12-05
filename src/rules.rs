use crate::{BottleneckNode, Finding, PlanNode, RuleId, Severity};

/// Evaluates rules `SK040-R01` through `SK040-R05` and `SK040-R07` over a parsed plan tree,
/// and returns `(findings, bottleneck_node)`.
#[must_use]
pub fn evaluate_plan(
    root: &PlanNode,
    file: &str,
    has_analyze: bool,
) -> (Vec<Finding>, Option<BottleneckNode>) {
    let mut findings = Vec::new();
    let mut bottleneck: Option<BottleneckNode> = None;

    if !has_analyze {
        findings.push(Finding {
            rule_id: RuleId::R07MissingAnalyze,
            severity: Severity::Warning,
            file: file.to_string(),
            line: root.line,
            node: root.display_label(),
            message: "Plan was exported without ANALYZE; only planner estimates are available."
                .to_string(),
            recommendation:
                "Re-run EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) in a safe environment to capture actual row counts and timings."
                    .to_string(),
        });
    }

    visit_node(root, file, has_analyze, &mut findings, &mut bottleneck);
    (findings, bottleneck)
}

fn visit_node(
    node: &PlanNode,
    file: &str,
    has_analyze: bool,
    findings: &mut Vec<Finding>,
    bottleneck: &mut Option<BottleneckNode>,
) {
    if has_analyze {
        let replace = bottleneck
            .as_ref()
            .is_none_or(|b| node.self_time_ms > b.self_time_ms);
        if replace {
            *bottleneck = Some(BottleneckNode {
                node: node.display_label(),
                self_time_ms: node.self_time_ms,
                inclusive_time_ms: node.inclusive_time_ms,
            });
        }
    }

    check_r01_seq_scan(node, file, findings);
    check_r02_row_estimate(node, file, has_analyze, findings);
    check_r03_external_sort(node, file, findings);
    check_r04_nested_loop(node, file, findings);
    check_r05_index_scan_filter(node, file, findings);

    for child in &node.children {
        visit_node(child, file, has_analyze, findings, bottleneck);
    }
}

fn check_r01_seq_scan(node: &PlanNode, file: &str, findings: &mut Vec<Finding>) {
    if node.node_type != "Seq Scan" {
        return;
    }
    let removed = node.rows_removed_by_filter.unwrap_or(0.0);
    if removed <= 0.0 {
        return;
    }
    let kept = node.actual_rows.unwrap_or(node.plan_rows).max(0.0);
    let total = kept + removed;
    if total <= 0.0 {
        return;
    }
    let discard_ratio = removed / total;
    if discard_ratio > 0.90 {
        let pct = discard_ratio * 100.0;
        let filter_desc = node.filter.as_deref().unwrap_or("the filter predicate");
        findings.push(Finding {
            rule_id: RuleId::R01SeqScanHighFilterDiscard,
            severity: Severity::Error,
            file: file.to_string(),
            line: node.line,
            node: node.display_label(),
            message: format!(
                "Seq Scan filter discarded {pct:.1}% of rows ({removed:.0} removed, {kept:.0} kept)."
            ),
            recommendation: format!(
                "Add a B-tree or partial index matching Filter: {filter_desc}."
            ),
        });
    }
}

fn check_r02_row_estimate(
    node: &PlanNode,
    file: &str,
    has_analyze: bool,
    findings: &mut Vec<Finding>,
) {
    if !has_analyze {
        return;
    }
    let Some(actual) = node.actual_rows else {
        return;
    };
    let estimated = node.plan_rows.max(1.0);
    let actual_adj = actual.max(1.0);
    let ratio = actual_adj / estimated;
    if ratio > 10.0 || (actual > 0.0 && ratio < 0.1) || (actual == 0.0 && estimated > 10.0) {
        let disp_ratio = actual / estimated;
        findings.push(Finding {
            rule_id: RuleId::R02BadRowEstimate,
            severity: Severity::Warning,
            file: file.to_string(),
            line: node.line,
            node: node.display_label(),
            message: format!(
                "Row estimate mismatch: estimated {estimated:.0} rows vs actual {actual:.0} rows (ratio {disp_ratio:.2}x)."
            ),
            recommendation:
                "Run ANALYZE on the underlying table or create extended statistics (CREATE STATISTICS) for correlated columns."
                    .to_string(),
        });
    }
}

fn check_r03_external_sort(node: &PlanNode, file: &str, findings: &mut Vec<Finding>) {
    if node.node_type != "Sort" {
        return;
    }
    let method_external = node
        .sort_method
        .as_deref()
        .is_some_and(|m| m.to_ascii_lowercase().contains("external"));
    let space_disk = node
        .sort_space_type
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("disk"));

    if method_external || space_disk {
        let method = node.sort_method.as_deref().unwrap_or("external disk sort");
        findings.push(Finding {
            rule_id: RuleId::R03ExternalSort,
            severity: Severity::Error,
            file: file.to_string(),
            line: node.line,
            node: node.display_label(),
            message: format!("Sort operation spilled to disk (Sort Method: {method})."),
            recommendation:
                "Provide a composite index matching the ORDER BY clause or increase session work_mem for this query."
                    .to_string(),
        });
    }
}

fn check_r04_nested_loop(node: &PlanNode, file: &str, findings: &mut Vec<Finding>) {
    if node.node_type != "Nested Loop" || node.children.len() < 2 {
        return;
    }
    let inner = &node.children[1];
    let inner_loops = inner
        .actual_loops
        .or(node.children[0].actual_rows)
        .unwrap_or(node.children[0].plan_rows);
    if inner_loops >= 10.0 && contains_unindexed_scan(inner) {
        findings.push(Finding {
            rule_id: RuleId::R04NestedLoopUnindexedInner,
            severity: Severity::Error,
            file: file.to_string(),
            line: node.line,
            node: node.display_label(),
            message: format!(
                "Nested Loop executes {inner_loops:.0} iterations over an inner plan containing an unindexed Seq Scan ({}).",
                inner.display_label()
            ),
            recommendation:
                "Create an index on the inner join/filter columns so Postgres can use an Index Scan or Hash Join."
                    .to_string(),
        });
    }
}

fn contains_unindexed_scan(node: &PlanNode) -> bool {
    if node.node_type == "Seq Scan" {
        return true;
    }
    node.children.iter().any(contains_unindexed_scan)
}

fn check_r05_index_scan_filter(node: &PlanNode, file: &str, findings: &mut Vec<Finding>) {
    if !node.node_type.starts_with("Index Scan") && node.node_type != "Bitmap Heap Scan" {
        return;
    }
    let removed = node.rows_removed_by_filter.unwrap_or(0.0);
    let kept = node.actual_rows.unwrap_or(node.plan_rows).max(0.0);
    let total = removed + kept;
    if removed >= 100.0 && total > 0.0 && (removed / total) >= 0.50 {
        findings.push(Finding {
            rule_id: RuleId::R05IndexScanHighFilterDiscard,
            severity: Severity::Warning,
            file: file.to_string(),
            line: node.line,
            node: node.display_label(),
            message: format!(
                "{} removed {removed:.0} rows via post-index Filter ({kept:.0} rows kept).",
                node.node_type
            ),
            recommendation:
                "Extend the index with the filtered columns (composite or INCLUDE index) to eliminate heap rechecks."
                    .to_string(),
        });
    }
}

/// Evaluates rule `SK040-R06` over a `SQL` query string.
#[must_use]
pub fn evaluate_sql(sql: &str, file: &str) -> Vec<Finding> {
    let mut findings = Vec::new();

    for (idx, raw_line) in sql.lines().enumerate() {
        let line_no = idx + 1;
        let code_only = raw_line.split("--").next().unwrap_or("").trim();
        if code_only.is_empty() {
            continue;
        }
        let upper = code_only.to_ascii_uppercase();
        let mut reasons: Vec<&'static str> = Vec::new();

        if has_select_star(&upper) {
            reasons.push("SELECT *");
        }
        if has_leading_wildcard_like(&upper) {
            reasons.push("leading wildcard LIKE '%x'");
        }
        if has_function_on_column(&upper) {
            reasons.push("function on column in WHERE");
        }

        if !reasons.is_empty() {
            findings.push(Finding {
                rule_id: RuleId::R06SqlAntiPattern,
                severity: Severity::Warning,
                file: file.to_string(),
                line: line_no,
                node: "SQL Query".to_string(),
                message: format!("Query uses anti-pattern: {}.", reasons.join(", ")),
                recommendation:
                    "Project explicit columns, use trigram or prefix search, and keep indexed columns bare in predicates."
                        .to_string(),
            });
        }
    }

    findings
}

fn has_select_star(upper: &str) -> bool {
    let collapsed: Vec<&str> = upper.split_whitespace().collect();
    for window in collapsed.windows(2) {
        if window[0] == "SELECT" && (window[1] == "*" || window[1].starts_with("*,")) {
            return true;
        }
    }
    false
}

fn has_leading_wildcard_like(upper: &str) -> bool {
    for marker in ["LIKE '%", "ILIKE '%"] {
        if upper.contains(marker) {
            return true;
        }
    }
    false
}

fn has_function_on_column(upper: &str) -> bool {
    const FN_PATTERNS: [&str; 6] = [
        "LOWER(",
        "UPPER(",
        "DATE(",
        "DATE_TRUNC(",
        "COALESCE(",
        "CAST(",
    ];
    let search_slice = upper.find("WHERE").map_or(upper, |pos| &upper[pos..]);
    for pat in FN_PATTERNS {
        if let Some(pos) = search_slice.find(pat) {
            let after = &search_slice[pos + pat.len()..];
            if let Some(close) = after.find(')') {
                let rest = after[close + 1..].trim_start();
                if rest.starts_with('=')
                    || rest.starts_with('>')
                    || rest.starts_with('<')
                    || rest.starts_with("IN ")
                    || rest.starts_with("LIKE")
                {
                    return true;
                }
            }
        }
    }
    false
}

use std::fmt::Write;

use crate::{AnalysisReport, DiffReport, Finding, OutputFormat};

/// Formats an [`AnalysisReport`] into deterministic `JSON` or Markdown.
#[must_use]
pub fn format_analysis(report: &AnalysisReport, format: OutputFormat) -> String {
    match format {
        OutputFormat::Json => format_analysis_json(report),
        OutputFormat::Markdown => format_analysis_md(report),
    }
}

/// Formats a [`DiffReport`] into deterministic `JSON` or Markdown.
#[must_use]
pub fn format_diff(report: &DiffReport, format: OutputFormat) -> String {
    match format {
        OutputFormat::Json => format_diff_json(report),
        OutputFormat::Markdown => format_diff_md(report),
    }
}

fn format_analysis_md(report: &AnalysisReport) -> String {
    let mut out = String::new();
    out.push_str("# Postgres Explain Review Report\n\n");
    let _ = writeln!(out, "- Plan file: `{}`", report.plan_file);
    if let Some(sql) = &report.sql_file {
        let _ = writeln!(out, "- SQL file: `{sql}`");
    }
    if let Some(b) = &report.bottleneck {
        let _ = writeln!(
            out,
            "- Bottleneck node: `{}` (self time: {:.2} ms)",
            b.node, b.self_time_ms
        );
    }
    let _ = writeln!(out, "- Total findings: {}\n", report.findings.len());

    out.push_str("## Findings\n\n");
    if report.findings.is_empty() {
        out.push_str("No findings detected.\n");
    } else {
        for f in &report.findings {
            let _ = writeln!(
                out,
                "- **{}** [{}] `{}:{}` ({}): {} Recommendation: {}",
                f.rule_id,
                f.severity.as_str(),
                f.file,
                f.line,
                f.node,
                f.message,
                f.recommendation
            );
        }
    }
    out
}

fn format_analysis_json(report: &AnalysisReport) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    let _ = writeln!(
        out,
        "  \"plan_file\": \"{}\",",
        escape_json(&report.plan_file)
    );
    match &report.sql_file {
        Some(s) => {
            let _ = writeln!(out, "  \"sql_file\": \"{}\",", escape_json(s));
        }
        None => out.push_str("  \"sql_file\": null,\n"),
    }
    let _ = writeln!(out, "  \"has_analyze\": {},", report.has_analyze);
    match &report.bottleneck {
        Some(b) => {
            out.push_str("  \"bottleneck\": {\n");
            let _ = writeln!(out, "    \"node\": \"{}\",", escape_json(&b.node));
            let _ = writeln!(out, "    \"self_time_ms\": {:.3},", b.self_time_ms);
            let _ = writeln!(out, "    \"inclusive_time_ms\": {:.3}", b.inclusive_time_ms);
            out.push_str("  },\n");
        }
        None => out.push_str("  \"bottleneck\": null,\n"),
    }
    write_findings_json(&mut out, "findings", &report.findings);
    out.push_str("\n}\n");
    out
}

fn format_diff_md(report: &DiffReport) -> String {
    let mut out = String::new();
    out.push_str("# Postgres Explain Plan Diff\n\n");
    let _ = writeln!(out, "- Before: `{}`", report.before_file);
    let _ = writeln!(out, "- After: `{}`", report.after_file);
    let _ = writeln!(
        out,
        "- Planner total cost: {:.2} -> {:.2}",
        report.before_cost, report.after_cost
    );
    if let (Some(bt), Some(at)) = (report.before_time_ms, report.after_time_ms) {
        let _ = writeln!(out, "- Execution time: {bt:.2} ms -> {at:.2} ms");
    }
    let _ = writeln!(
        out,
        "- Findings count: {} -> {}\n",
        report.before_findings_count, report.after_findings_count
    );
    if !report.resolved_rules.is_empty() {
        let _ = writeln!(
            out,
            "Resolved rules: {}\n",
            report.resolved_rules.join(", ")
        );
    }
    out.push_str("## Remaining Findings\n\n");
    if report.remaining_findings.is_empty() {
        out.push_str("No remaining findings.\n");
    } else {
        for f in &report.remaining_findings {
            let _ = writeln!(
                out,
                "- **{}** [{}] `{}:{}` ({}): {}",
                f.rule_id,
                f.severity.as_str(),
                f.file,
                f.line,
                f.node,
                f.message
            );
        }
    }
    out
}

fn format_diff_json(report: &DiffReport) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    let _ = writeln!(
        out,
        "  \"before_file\": \"{}\",",
        escape_json(&report.before_file)
    );
    let _ = writeln!(
        out,
        "  \"after_file\": \"{}\",",
        escape_json(&report.after_file)
    );
    let _ = writeln!(out, "  \"before_cost\": {:.2},", report.before_cost);
    let _ = writeln!(out, "  \"after_cost\": {:.2},", report.after_cost);
    match report.before_time_ms {
        Some(t) => {
            let _ = writeln!(out, "  \"before_time_ms\": {t:.3},");
        }
        None => out.push_str("  \"before_time_ms\": null,\n"),
    }
    match report.after_time_ms {
        Some(t) => {
            let _ = writeln!(out, "  \"after_time_ms\": {t:.3},");
        }
        None => out.push_str("  \"after_time_ms\": null,\n"),
    }
    let _ = writeln!(
        out,
        "  \"before_findings_count\": {},",
        report.before_findings_count
    );
    let _ = writeln!(
        out,
        "  \"after_findings_count\": {},",
        report.after_findings_count
    );
    let resolved: Vec<String> = report
        .resolved_rules
        .iter()
        .map(|r| format!("\"{}\"", escape_json(r)))
        .collect();
    let _ = writeln!(out, "  \"resolved_rules\": [{}],", resolved.join(", "));
    write_findings_json(&mut out, "remaining_findings", &report.remaining_findings);
    out.push_str("\n}\n");
    out
}

fn write_findings_json(out: &mut String, field: &str, findings: &[Finding]) {
    if findings.is_empty() {
        let _ = write!(out, "  \"{field}\": []");
        return;
    }
    let _ = writeln!(out, "  \"{field}\": [");
    for (idx, f) in findings.iter().enumerate() {
        out.push_str("    {\n");
        let _ = writeln!(out, "      \"rule_id\": \"{}\",", f.rule_id.as_str());
        let _ = writeln!(out, "      \"severity\": \"{}\",", f.severity.as_str());
        let _ = writeln!(out, "      \"file\": \"{}\",", escape_json(&f.file));
        let _ = writeln!(out, "      \"line\": {},", f.line);
        let _ = writeln!(out, "      \"node\": \"{}\",", escape_json(&f.node));
        let _ = writeln!(out, "      \"message\": \"{}\",", escape_json(&f.message));
        let _ = writeln!(
            out,
            "      \"recommendation\": \"{}\"",
            escape_json(&f.recommendation)
        );
        if idx + 1 < findings.len() {
            out.push_str("    },\n");
        } else {
            out.push_str("    }\n");
        }
    }
    out.push_str("  ]");
}

fn escape_json(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

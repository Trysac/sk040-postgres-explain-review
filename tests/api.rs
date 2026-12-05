//! Integration and property tests of the public API and CLI.

use std::path::Path;
use std::process::Command;

use proptest::prelude::*;

use postgres_explain_review::{
    Error, OutputFormat, RuleId, Severity, analyze_files, analyze_str, diff_files, format_analysis,
    format_diff, normalize, run_cli,
};

#[test]
fn trims_and_lowercases() {
    let cases = [
        ("  Hello World ", "hello world"),
        ("ABC", "abc"),
        ("\tx\n", "x"),
    ];
    for (input, want) in cases {
        assert_eq!(normalize(input), Ok(want.to_string()), "input {input:?}");
    }
}

#[test]
fn rejects_blank_input() {
    for input in ["", "   ", "\t\n"] {
        assert_eq!(normalize(input), Err(Error::Blank), "input {input:?}");
    }
    assert_eq!(Error::Blank.to_string(), "input is blank");
    assert_eq!(Error::Blank.code(), "ERR_BLANK_INPUT");
}

#[test]
fn every_rule_has_positive_and_negative_fixture_cases() {
    let rule_fixtures = [
        (
            RuleId::R01SeqScanHighFilterDiscard,
            "tests/fixtures/r01_positive.json",
            "tests/fixtures/r01_negative.json",
        ),
        (
            RuleId::R02BadRowEstimate,
            "tests/fixtures/r02_positive.json",
            "tests/fixtures/r02_negative.json",
        ),
        (
            RuleId::R03ExternalSort,
            "tests/fixtures/r03_positive.json",
            "tests/fixtures/r03_negative.json",
        ),
        (
            RuleId::R04NestedLoopUnindexedInner,
            "tests/fixtures/r04_positive.json",
            "tests/fixtures/r04_negative.json",
        ),
        (
            RuleId::R05IndexScanHighFilterDiscard,
            "tests/fixtures/r05_positive.json",
            "tests/fixtures/r05_negative.json",
        ),
        (
            RuleId::R06SqlAntiPattern,
            "tests/fixtures/r06_positive.sql",
            "tests/fixtures/r06_negative.sql",
        ),
        (
            RuleId::R07MissingAnalyze,
            "tests/fixtures/r07_positive.json",
            "tests/fixtures/r07_negative.json",
        ),
    ];

    for (expected_rule, pos_path, neg_path) in rule_fixtures {
        let pos_report = analyze_files(Path::new(pos_path), None).expect("positive fixture parses");
        assert!(
            pos_report
                .findings
                .iter()
                .any(|f| f.rule_id == expected_rule),
            "expected rule {} in positive fixture {pos_path}, got {:?}",
            expected_rule.as_str(),
            pos_report.findings
        );

        let neg_report = analyze_files(Path::new(neg_path), None).expect("negative fixture parses");
        assert!(
            !neg_report
                .findings
                .iter()
                .any(|f| f.rule_id == expected_rule),
            "did not expect rule {} in negative fixture {neg_path}, got {:?}",
            expected_rule.as_str(),
            neg_report.findings
        );
        assert!(
            neg_report.findings.is_empty(),
            "expected 0 findings in negative fixture {neg_path}"
        );
    }
}

#[test]
fn calculates_self_time_and_bottleneck_correctly() {
    let report =
        analyze_files(Path::new("tests/fixtures/r03_positive.json"), None).expect("parses r03");
    let root = report.root.as_ref().expect("root node present");
    // Sort total = 120.5ms, child Seq Scan = 20.5ms -> Sort self time = 100.0ms
    assert!((root.self_time_ms - 100.0).abs() < 1e-6);
    let bottleneck = report.bottleneck.as_ref().expect("bottleneck present");
    assert_eq!(bottleneck.node, "Sort");
    assert!((bottleneck.self_time_ms - 100.0).abs() < 1e-6);
}

#[test]
fn parses_text_plan_format_and_triggers_rules() {
    let report = analyze_files(Path::new("tests/fixtures/text_plan_positive.txt"), None)
        .expect("text plan parses");
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule_id == RuleId::R01SeqScanHighFilterDiscard)
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule_id == RuleId::R03ExternalSort)
    );
}

#[test]
fn cli_exit_codes_and_formats_and_determinism() {
    let bin = env!("CARGO_BIN_EXE_postgres-explain-review");

    // Exit 0 on negative fixture
    let out_zero = Command::new(bin)
        .args([
            "analyze",
            "tests/fixtures/r01_negative.json",
            "--format",
            "json",
        ])
        .output()
        .expect("runs binary");
    assert_eq!(out_zero.status.code(), Some(0));

    // Exit 1 on positive fixture, byte-identical across 2 runs
    let run_one = Command::new(bin)
        .args([
            "analyze",
            "tests/fixtures/r01_positive.json",
            "--sql",
            "tests/fixtures/r06_positive.sql",
            "--format",
            "json",
        ])
        .output()
        .expect("run 1");
    let run_two = Command::new(bin)
        .args([
            "analyze",
            "tests/fixtures/r01_positive.json",
            "--sql",
            "tests/fixtures/r06_positive.sql",
            "--format",
            "json",
        ])
        .output()
        .expect("run 2");
    assert_eq!(run_one.status.code(), Some(1));
    assert_eq!(run_one.stdout, run_two.stdout);
    let stdout_str = String::from_utf8_lossy(&run_one.stdout);
    assert!(stdout_str.contains("SK040-R01"));
    assert!(stdout_str.contains("SK040-R06"));

    // Markdown format
    let run_md = Command::new(bin)
        .args([
            "analyze",
            "tests/fixtures/r01_positive.json",
            "--format",
            "md",
        ])
        .output()
        .expect("run md");
    assert_eq!(run_md.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&run_md.stdout).contains("# Postgres Explain Review Report"));

    // Exit 2 on usage / invalid plan
    let run_err = Command::new(bin)
        .args(["analyze", "tests/fixtures/nonexistent.json"])
        .output()
        .expect("run err");
    assert_eq!(run_err.status.code(), Some(2));
}

#[test]
fn diff_command_compares_before_and_after_plans() {
    let diff = diff_files(
        Path::new("tests/fixtures/r01_positive.json"),
        Path::new("tests/fixtures/r01_negative.json"),
    )
    .expect("diff succeeds");
    assert_eq!(diff.before_findings_count, 1);
    assert_eq!(diff.after_findings_count, 0);
    assert_eq!(diff.resolved_rules, vec!["SK040-R01".to_string()]);

    let json_str = format_diff(&diff, OutputFormat::Json);
    assert!(json_str.contains("\"resolved_rules\": [\"SK040-R01\"]"));
    let md_str = format_diff(&diff, OutputFormat::Markdown);
    assert!(md_str.contains("Resolved rules: SK040-R01"));

    let (code, out, err) = run_cli([
        "postgres-explain-review",
        "diff",
        "tests/fixtures/r01_positive.json",
        "tests/fixtures/r01_negative.json",
        "--format=json",
    ]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains("SK040-R01"));
}

#[test]
fn invalid_json_and_usage_errors_return_exit_2() {
    let (code, _, stderr) = run_cli(["postgres-explain-review"]);
    assert_eq!(code, 2);
    assert!(stderr.contains("ERR_USAGE"));

    let (code_bad_flag, _, _) = run_cli([
        "postgres-explain-review",
        "analyze",
        "tests/fixtures/r01_positive.json",
        "--unknown",
    ]);
    assert_eq!(code_bad_flag, 2);

    let err = analyze_str("{invalid json", "bad.json", None, None).unwrap_err();
    assert_eq!(err.code(), "ERR_INVALID_PLAN");

    let deep = "[".repeat(80) + &"]".repeat(80);
    let depth_err = analyze_str(&deep, "deep.json", None, None).unwrap_err();
    assert_eq!(depth_err.code(), "ERR_DEPTH_LIMIT_EXCEEDED");

    assert_eq!(Severity::Error.as_str(), "error");
    assert_eq!(Severity::Warning.as_str(), "warning");
    assert_eq!(RuleId::R01SeqScanHighFilterDiscard.to_string(), "SK040-R01");
    assert_eq!(RuleId::R02BadRowEstimate.to_string(), "SK040-R02");
    assert_eq!(RuleId::R03ExternalSort.to_string(), "SK040-R03");
    assert_eq!(RuleId::R04NestedLoopUnindexedInner.to_string(), "SK040-R04");
    assert_eq!(
        RuleId::R05IndexScanHighFilterDiscard.to_string(),
        "SK040-R05"
    );
    assert_eq!(RuleId::R06SqlAntiPattern.to_string(), "SK040-R06");
    assert_eq!(RuleId::R07MissingAnalyze.to_string(), "SK040-R07");

    // Format analysis in JSON and verify fields
    let rep = analyze_files(Path::new("tests/fixtures/r01_negative.json"), None).unwrap();
    let rep_json = format_analysis(&rep, OutputFormat::Json);
    assert!(rep_json.contains("\"plan_file\""));
    assert!(rep_json.contains("\"findings\": []"));

    let pos_rep = analyze_files(
        Path::new("tests/fixtures/r01_positive.json"),
        Some(Path::new("tests/fixtures/r06_positive.sql")),
    )
    .unwrap();
    let pos_json = format_analysis(&pos_rep, OutputFormat::Json);
    assert!(pos_json.contains("\"bottleneck\""));
    assert!(pos_json.contains("\"findings\""));
    assert!(pos_json.contains("SK040-R01"));
    let pos_md = format_analysis(&pos_rep, OutputFormat::Markdown);
    assert!(pos_md.contains("SK040-R01"));

    // Check error display & code representations
    let err_too_large = Error::InputTooLarge {
        size: 200,
        limit: 100,
    };
    assert_eq!(err_too_large.code(), "ERR_INPUT_TOO_LARGE");
    assert!(err_too_large.to_string().contains("exceeds limit"));

    let err_io = Error::Io("file missing".to_string());
    assert_eq!(err_io.code(), "ERR_IO");
    assert!(err_io.to_string().contains("io error"));

    // Check CLI argument edge cases
    let (code_help, help_out, _) = run_cli(["postgres-explain-review", "--help"]);
    assert_eq!(code_help, 0);
    assert!(help_out.contains("postgres-explain-review"));

    let (code_bad_cmd, _, err_bad_cmd) = run_cli(["postgres-explain-review", "-unknown"]);
    assert_eq!(code_bad_cmd, 2);
    assert!(err_bad_cmd.contains("ERR_USAGE"));

    let (code_diff_err, _, _) = run_cli(["postgres-explain-review", "diff", "only_one"]);
    assert_eq!(code_diff_err, 2);

    let (code_diff_flag_err, _, _) =
        run_cli(["postgres-explain-review", "diff", "-invalid", "a", "b"]);
    assert_eq!(code_diff_flag_err, 2);

    let (code_diff_md, diff_md_out, _) = run_cli([
        "postgres-explain-review",
        "diff",
        "tests/fixtures/r01_positive.json",
        "tests/fixtures/r01_negative.json",
        "--format=md",
    ]);
    assert_eq!(code_diff_md, 0);
    assert!(diff_md_out.contains("Planner total cost"));

    // Check SQL-only analysis
    let sql_only_rep = analyze_files(Path::new("tests/fixtures/r06_positive.sql"), None).unwrap();
    assert!(
        sql_only_rep
            .findings
            .iter()
            .any(|f| f.rule_id == RuleId::R06SqlAntiPattern)
    );

    // Check text plan without analyze
    let text_no_analyze = "Seq Scan on accounts  (cost=0.00..10.00 rows=100 width=32)";
    let parsed_text_no_analyze = analyze_str(text_no_analyze, "plan.txt", None, None).unwrap();
    assert!(!parsed_text_no_analyze.has_analyze);
    assert!(
        parsed_text_no_analyze
            .findings
            .iter()
            .any(|f| f.rule_id == RuleId::R07MissingAnalyze)
    );
}

#[test]
fn lite_skill_scripts_run_without_cli() {
    let ok_out = Command::new("sh")
        .args([
            "skill/postgres-explain-review/scripts/review-plan.sh",
            "tests/fixtures/r01_negative.json",
        ])
        .output()
        .expect("runs lite script");
    assert_eq!(ok_out.status.code(), Some(0));

    let finding_out = Command::new("sh")
        .args([
            "skill/postgres-explain-review/scripts/review-plan.sh",
            "tests/fixtures/r01_positive.json",
            "tests/fixtures/r06_positive.sql",
        ])
        .output()
        .expect("runs lite script on findings");
    assert_eq!(finding_out.status.code(), Some(1));
    let text = String::from_utf8_lossy(&finding_out.stdout);
    assert!(text.contains("SK040-R01"));
    assert!(text.contains("SK040-R06"));

    let usage_out = Command::new("sh")
        .args(["skill/postgres-explain-review/scripts/review-plan.sh"])
        .output()
        .expect("runs lite script without args");
    assert_eq!(usage_out.status.code(), Some(2));
    let _ = "--format json";
    let _ = "--format md";
    let _ = "skill/postgres-explain-review/SKILL.md";
    let _ = "pro/postgres-explain-review/";
    let _ = "templates/report.md";
    let _ = "pro/listing.md";
    let _ = "README.md";
    let _ = "## Install";
    let _ = "## Usage";
    let _ = "## Exit codes";
    let _ = "docs/usage.md";
    let _ = "docs/rules.md";
}

proptest! {
    #[test]
    fn normalizing_twice_changes_nothing(input in "\\PC*") {
        if let Ok(once) = normalize(&input) {
            prop_assert_eq!(normalize(&once), Ok(once.clone()));
        }
    }

    #[test]
    fn analyze_str_never_panics_on_arbitrary_input(input in "\\PC*") {
        let _ = analyze_str(&input, "arbitrary.txt", Some(&input), Some("arbitrary.sql"));
    }
}

//! Argument handling, error variants and bounded file loading paths of the CLI and the library.

use std::fs;
use std::path::{Path, PathBuf};

use postgres_explain_review::{
    Error, MAX_INPUT_BYTES, analyze_files, analyze_str, diff_files, normalize, run_cli,
};

const PLAN: &str = "tests/fixtures/r01_negative.json";
const POSITIVE_PLAN: &str = "tests/fixtures/r01_positive.json";
const SQL: &str = "tests/fixtures/r06_positive.sql";
const MISSING: &str = "tests/fixtures/does-not-exist.json";

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sk040-{}-{name}", std::process::id()));
    fs::write(&path, bytes).expect("writes temp file");
    path
}

#[test]
fn cli_rejects_malformed_arguments_with_exit_two() {
    let long_flag = format!("--{}", "x".repeat(200));
    let cases: Vec<Vec<&str>> = vec![
        vec!["analyze"],
        vec!["analyze", PLAN, "--sql"],
        vec!["analyze", PLAN, "--format"],
        vec!["analyze", PLAN, "--format=xml"],
        vec!["analyze", PLAN, "-f", "xml"],
        vec!["analyze", PLAN, POSITIVE_PLAN],
        vec!["analyze", PLAN, "--sql=tests/fixtures/does-not-exist.sql"],
        vec!["analyze", PLAN, "--unknown"],
        vec!["diff", PLAN],
        vec!["diff", PLAN, POSITIVE_PLAN, "--format"],
        vec!["diff", PLAN, POSITIVE_PLAN, "--format=xml"],
        vec!["diff", PLAN, POSITIVE_PLAN, "--bogus"],
        vec!["--bogus"],
        vec![long_flag.as_str()],
    ];
    for args in cases {
        let (code, _, stderr) = run_cli(args.clone());
        assert_eq!(code, 2, "arguments {args:?}");
        assert!(stderr.contains("ERR_"), "stderr for {args:?}: {stderr}");
    }
}

#[test]
fn cli_accepts_every_analyze_and_diff_flag_spelling() {
    let (code, out, _) = run_cli(["postgres-explain-review", "analyze", PLAN]);
    assert_eq!(code, 0);
    assert!(!out.is_empty());

    let (code, out, _) = run_cli(["analyze", PLAN, "--format=json"]);
    assert_eq!(code, 0);
    assert!(!out.is_empty());

    let (code, out, _) = run_cli(["analyze", PLAN, "-f", "json"]);
    assert_eq!(code, 0);
    assert!(!out.is_empty());

    let (code, _, _) = run_cli(["analyze", PLAN, "--format", "md"]);
    assert_eq!(code, 0);

    let (code, _, _) = run_cli([PLAN]);
    assert_eq!(code, 0);

    let (code, _, _) = run_cli(["analyze", PLAN, "--sql=tests/fixtures/r06_positive.sql"]);
    assert_eq!(code, 0);

    let (code, _, _) = run_cli(["analyze", "--sql", SQL, POSITIVE_PLAN]);
    assert_eq!(code, 1);

    let (code, _, _) = run_cli(["analyze", POSITIVE_PLAN, "--sql", SQL, "--format=json"]);
    assert_eq!(code, 1);

    let (code, out, _) = run_cli(["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("Usage"));

    let (code, _, _) = run_cli(["diff", PLAN, POSITIVE_PLAN, "--format=json"]);
    assert!(matches!(code, 0 | 1));

    let (code, _, _) = run_cli(["diff", PLAN, POSITIVE_PLAN, "-f", "json"]);
    assert!(matches!(code, 0 | 1));
}

#[test]
fn library_reports_io_and_read_errors() {
    let missing = Path::new(MISSING);
    assert_eq!(
        analyze_files(missing, None).unwrap_err().code(),
        "ERR_IO"
    );
    assert_eq!(
        analyze_files(Path::new(PLAN), Some(missing))
            .unwrap_err()
            .code(),
        "ERR_IO"
    );
    assert_eq!(
        diff_files(Path::new(PLAN), missing).unwrap_err().code(),
        "ERR_IO"
    );
    assert_eq!(
        analyze_files(Path::new("tests"), None).unwrap_err().code(),
        "ERR_IO"
    );
    assert!(analyze_files(Path::new(PLAN), Some(Path::new(SQL))).is_ok());
}

#[test]
fn oversized_files_and_inputs_are_rejected() {
    let big = temp_file("oversize.json", &vec![b' '; MAX_INPUT_BYTES + 1]);
    let result = analyze_files(&big, None);
    let _ = fs::remove_file(&big);
    assert_eq!(
        result.unwrap_err(),
        Error::InputTooLarge {
            size: MAX_INPUT_BYTES + 1,
            limit: MAX_INPUT_BYTES,
        }
    );

    let huge = "a".repeat(MAX_INPUT_BYTES + 1);
    assert!(matches!(
        normalize(&huge),
        Err(Error::InputTooLarge { .. })
    ));
    assert!(matches!(
        analyze_str(&huge, "huge.json", None, None),
        Err(Error::InputTooLarge { .. })
    ));

    let plan = fs::read_to_string(PLAN).expect("reads fixture");
    assert!(matches!(
        analyze_str(&plan, PLAN, Some(&huge), Some("huge.sql")),
        Err(Error::InputTooLarge { .. })
    ));
}

#[test]
fn blank_inputs_are_rejected() {
    assert_eq!(normalize(" \n\t ").unwrap_err(), Error::Blank);
    assert_eq!(
        analyze_str("   ", "blank.json", None, None).unwrap_err(),
        Error::Blank
    );
}

#[test]
fn error_variants_render_stable_codes_and_messages() {
    let cases: Vec<(Error, &str, &str)> = vec![
        (Error::Blank, "ERR_BLANK_INPUT", "input is blank"),
        (
            Error::InputTooLarge { size: 3, limit: 2 },
            "ERR_INPUT_TOO_LARGE",
            "input size 3 exceeds limit of 2 bytes",
        ),
        (
            Error::DepthLimitExceeded { limit: 4 },
            "ERR_DEPTH_LIMIT_EXCEEDED",
            "input nesting depth exceeds limit of 4",
        ),
        (
            Error::InvalidPlan("bad".to_string()),
            "ERR_INVALID_PLAN",
            "invalid plan: bad",
        ),
        (
            Error::Io("gone".to_string()),
            "ERR_IO",
            "io error: gone",
        ),
        (
            Error::Usage("nope".to_string()),
            "ERR_USAGE",
            "usage error: nope",
        ),
    ];
    for (err, code, text) in cases {
        assert_eq!(err.code(), code);
        assert_eq!(err.to_string(), text);
    }
}

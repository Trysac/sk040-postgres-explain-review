# postgres-explain-review

Review Postgres SQL and exported EXPLAIN (ANALYZE, JSON/text) plans: seq scans, bad row estimates, missing indexes, sorts and join choices. Works on files only; never connects to a database.

## Install

```sh
cargo build --release
```

## Usage

```rust
use postgres_explain_review::{analyze_str, format_analysis, OutputFormat};
let plan = r#"[{"Plan": {"Node Type": "Seq Scan", "Total Cost": 10.0, "Plan Rows": 10}}]"#;
let report = analyze_str(plan, "plan.json", None, None).unwrap();
let rendered = format_analysis(&report, OutputFormat::Json);
assert!(rendered.contains("findings"));
```

## API Summary

- **Commands**: `analyze <plan> [--sql <path>] [--format json|md]`, `diff <before> <after> [--format json|md]`
- **Error Codes**: `ERR_BLANK_INPUT`, `ERR_INPUT_TOO_LARGE`, `ERR_DEPTH_LIMIT_EXCEEDED`, `ERR_INVALID_PLAN`, `ERR_IO`, `ERR_USAGE`
- **Limits**: `MAX_INPUT_BYTES` = 10 MiB, `MAX_PARSE_DEPTH` = 64

## Why not existing alternatives?

Unlike alternatives that require database connections or complex execution environments, `postgres-explain-review` operates entirely offline on static plan files, ensuring zero interference with production environments.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | No findings detected |
| 1 | One or more findings detected |
| 2 | Usage error or unreadable/invalid input |

See `docs/SECURITY.md` for the threat model.
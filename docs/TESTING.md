# Testing Strategy

## Tests

- `src/parser.rs`: Contains tests validating `parse_json_plan` and `parse_text_plan` against raw strings.
- `src/rules.rs`: Unit tests for each rule (SK040-R01 to SK040-R07) using fixtures.
- `tests/api.rs`: Integration tests for the CLI binary covering `analyze` and `diff` subcommands and verifying exit codes 0, 1, and 2.
- `src/lib.rs`: Property tests using `proptest` to ensure `analyze_str` and `normalize` do not panic on arbitrary UTF-8 inputs.
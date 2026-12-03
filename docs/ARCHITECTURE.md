# Architecture

`postgres-explain-review` is a zero-dependency Rust crate that performs static analysis on Postgres plans.

## Components

- `src/parser.rs`: Implements a bounded recursive-descent parser for PostgreSQL 14-17 `EXPLAIN (FORMAT JSON)` and a state-machine parser for text-based plans. Enforces `MAX_INPUT_BYTES` (10 MiB) and `MAX_PARSE_DEPTH` (64).
- `src/rules.rs`: Contains the evaluation logic for rules SK040-R01 through SK040-R07. It traverses the plan tree, calculating exclusive self-time for each node and identifying bottlenecks.
- `src/format.rs`: Provides deterministic serialization for `AnalysisReport` and `DiffReport` into JSON or Markdown.
- `src/bin/postgres-explain-review.rs`: A thin CLI wrapper that parses arguments and executes the logic defined in `lib.rs`.

# Zero-Dependency Recursive-Descent Plan Parser and Deterministic Rule Engine

Status: accepted (generated, pending human review)

## Context

postgres-explain-review must parse PostgreSQL 14-17 EXPLAIN plans in both JSON and text formats, evaluate SQL anti-patterns, compute per-node exclusive self time, compare before/after plans, and ship a zero-build POSIX Lite skill without external crates, network access, or environment reads.

## Decision

Implement a bounded recursive-descent JSON parser and indentation-aware text plan parser in standard Rust enforcing a 10 MiB input limit and 64-level depth limit, paired with a deterministic rule engine for SK040-R01 through SK040-R07 and POSIX awk/sh scripts for the Lite and Pro skill packages.

## Consequences

The library and CLI compile with zero external runtime dependencies, guarantee byte-identical JSON and Markdown output across runs, prevent stack or memory exhaustion on untrusted inputs, and support both compiled CLI execution and zero-build shell execution.

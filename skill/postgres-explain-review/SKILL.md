---
name: postgres-explain-review
description: "Review Postgres SQL and exported EXPLAIN (ANALYZE, JSON/text) plans: seq scans, bad row estimates, missing indexes, sorts and join choices. Works on files only; never connects to a database."
metadata:
  version: "1.0.0"
---

# Postgres EXPLAIN & SQL Review (Lite)

Offline review skill for PostgreSQL 14-17 `EXPLAIN` plans (`JSON` or text) and `.sql` query files. Works strictly on local files and never connects to a database.

## When to Use

Activate this skill when the user:
- Asks why a PostgreSQL query is slow and shares an `EXPLAIN` plan or `.sql` file.
- Mentions `Seq Scan`, `Rows Removed by Filter`, `Nested Loop`, or `Sort Method: external`.
- Requests index recommendations for a slow query.

## When NOT to use

- MySQL or MariaDB plans: use mysql-explain-tuning.
- Migrations that lock tables: use zero-downtime-migrations.
- Designing indexes and keys before queries exist: use schema-index-design-review.
- Live diagnosis on a database: the skill reads exported plans and SQL files only; run EXPLAIN (ANALYZE) yourself and export the result.
- N+1 query patterns in ORM code: use spring-boot3-review or dotnet-modern, which look at the calling code.

## Agent Workflow

1. Obtain the exported `EXPLAIN` plan file (`JSON` or text) and optional `.sql` query from the user.
2. Run `sh skill/postgres-explain-review/scripts/review-plan.sh <plan-file> [query.sql]`.
3. Compare estimated rows (`Plan Rows` / `rows=`) against actual rows (`Actual Rows`) per node.
4. Identify the most expensive node by exclusive self time.
5. Propose a targeted index or query rewrite and explain why it addresses the bottleneck.
6. Ask the user to re-run `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` after the change and compare results.
7. Summarize trade-offs: write amplification, index storage footprint, and maintenance overhead.

## Running the Lite Script (No Build Required)

```sh
sh skill/postgres-explain-review/scripts/review-plan.sh path/to/explain.json path/to/query.sql
```

Output format:

```text
file:line: RULE message
```

Exit codes:
- `0`: No findings.
- `1`: One or more findings detected.
- `2`: Usage error or unreadable file.

See `references/checklist.md` for manual plan reading guidelines.

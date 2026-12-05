# Project Record

## Objective

Review Postgres SQL and exported EXPLAIN (ANALYZE, JSON/text) plans: seq scans, bad row estimates, missing indexes, sorts and join choices. Works on files only; never connects to a database.

## Scope

- `analyze` CLI command.
- `diff` CLI command.
- Rules SK040-R01 to SK040-R07.
- JSON and Markdown output formats.
- Integration and unit tests for rule validation.

## Out of Scope

- Direct database connection.
- Server-side parameter tuning.
- Support for database engines other than PostgreSQL.

## Effort Metrics

| Metric | Value |
|---|---|
| Tokens (input / output) | 4902889 / 91490 |
| Hours (human) | pending measurement |
| Cost (USD) | 2.8603 |

## Factory run sk040 (measured from API usage)

| Date (UTC) | Phase | Model | Batch | Input | Output | Cache write | Cache read | Cost (USD) |
|---|---|---|---|---|---|---|---|---|
| 2026-12-03 | generation | google/gemini-4-argon | yes | 7080 | 25634 | 0 | 0 | 0.5410 |
| 2026-12-03 | fix-1 | google/gemini-3.8-flash | no | 375102 | 2469 | 0 | 487358 | 0.3271 |
| 2026-12-03 | fix-2 | google/gemini-3.8-flash | no | 415659 | 1369 | 0 | 263309 | 0.3366 |
| 2026-12-03 | fix-3 | google/gemini-3.8-flash | no | 207101 | 19453 | 0 | 1132034 | 0.3132 |
| 2026-12-03 | fix-4 | google/gemini-3.8-flash | no | 198984 | 1885 | 0 | 789001 | 0.2155 |
| 2026-12-03 | generation | google/gemini-4-argon | yes | 7080 | 37996 | 0 | 0 | 0.7882 |
| 2026-12-03 | fix-1 | google/gemini-3.8-flash | no | 111728 | 485 | 0 | 270976 | 0.1059 |
| 2026-12-03 | audit | google/gemini-3.8-flash | no | 260402 | 591 | 0 | 351657 | 0.2239 |
| 2026-12-03 | docs | google/gemini-3.1-flash-lite | no | 25418 | 1608 | 0 | 0 | 0.0088 |

Total: $2.8603. Prices: vertex line, as measured by its adapter. Providers serve the current version of each model id, so the date tells which version answered; versions, launch stages and price sources per line are in the factory's model register (docs/MODELS.md).

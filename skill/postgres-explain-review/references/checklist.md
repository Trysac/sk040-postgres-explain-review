# Postgres EXPLAIN Review Checklist (Lite)

## Quick Rules Checked

- **SK040-R01**: `Seq Scan` with a `Filter` discarding more than 90% of rows.
- **SK040-R02**: Estimated rows vs actual rows off by more than 10x or less than 0.1x.
- **SK040-R03**: `Sort` spilling to disk (`Sort Method: external` or `Sort Space Type: Disk`).
- **SK040-R04**: `Nested Loop` with repeated iterations over an unindexed inner `Seq Scan`.
- **SK040-R05**: `Index Scan` with high `Rows Removed by Filter`.
- **SK040-R06**: `SQL` anti-patterns (`SELECT *`, `LIKE '%x'`, function on column in `WHERE`).
- **SK040-R07**: Plan exported without `ANALYZE` runtime counters.

## How to Calculate Node Self Time

1. Multiply `Actual Total Time` by `Actual Loops` for each node to get its inclusive time.
2. Subtract the sum of direct child inclusive times from the parent's inclusive time.
3. Rank nodes by exclusive self time to find the true execution bottleneck.

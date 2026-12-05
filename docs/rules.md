# Rule Reference

Each rule has a stable identifier (`SK040-R01` through `SK040-R07`).

## SK040-R01 — Seq Scan with High Filter Discard

- **What**: Detects a `Seq Scan` node where `Rows Removed by Filter` exceeds 90% of total scanned rows (`removed / (kept + removed) > 0.90`).
- **Why**: Scanning an entire heap only to discard over 90% of tuples wastes shared buffers and I/O bandwidth.
- **Fix**: Create a B-tree index or partial index covering the columns in the `Filter` predicate.
- **Heuristic caveat**: Very small tables (fewer than a few pages) may legitimately use a `Seq Scan` even with a selective filter.

## SK040-R02 — Bad Row Estimate

- **What**: Detects plan nodes where `actual_rows / plan_rows > 10.0` or `< 0.1` in an `EXPLAIN (ANALYZE)` plan.
- **Why**: Severe cardinality misestimates cause the planner to pick `Nested Loop` instead of `Hash Join` or under-provision hash buckets.
- **Fix**: Run `ANALYZE` on the target table, increase `ALTER TABLE ... ALTER COLUMN ... SET STATISTICS`, or define multivariate statistics with `CREATE STATISTICS`.
- **Heuristic caveat**: Skewed parameters inside prepared statements or subplans with `Actual Loops` can amplify small per-loop differences.

## SK040-R03 — External Disk Sort

- **What**: Detects a `Sort` node with `Sort Method: external` or `Sort Space Type: Disk`.
- **Why**: Spilling sort runs to temporary disk files is orders of magnitude slower than an in-memory `quicksort` or `top-N heapsort`.
- **Fix**: Add an index matching the `ORDER BY` key order, add a `LIMIT`, or raise `work_mem` for the session.
- **Heuristic caveat**: Batch reporting queries may intentionally spill to disk if memory is constrained.

## SK040-R04 — Nested Loop with Unindexed Inner Scan

- **What**: Detects a `Nested Loop` join where the inner child executes `>= 10` iterations and contains an unindexed `Seq Scan`.
- **Why**: Re-scanning a table sequentially for each outer row produces quadratic $O(N \times M)$ latency.
- **Fix**: Add an index on the inner join key or rewrite the predicate so the planner can choose a `Hash Join` or `Merge Join`.
- **Heuristic caveat**: If the inner table is tiny (e.g., a 5-row lookup table), repeated sequential scans in L1 cache may still be fast.

## SK040-R05 — High Rows Removed by Filter in Index Scan

- **What**: Detects an `Index Scan` or `Bitmap Heap Scan` that removes `>= 100` rows and `>= 50%` of fetched tuples via a post-index `Filter`.
- **Why**: Fetching heap pages only to reject rows via `Filter` indicates the index is not selective enough for the full `WHERE` clause.
- **Fix**: Extend the index into a composite index or add `INCLUDE` columns so filtering happens on the index tuple before visiting the heap.
- **Heuristic caveat**: When an additional predicate is rarely selective, enlarging the index may increase write amplification.

## SK040-R06 — SQL Query Anti-Patterns

- **What**: Detects `SELECT *`, leading-wildcard `LIKE '%x'` / `ILIKE '%x'`, and non-sargable function wrapping in `WHERE` (such as `LOWER(col) =`, `UPPER(col) =`, `DATE(col) =`, `CAST(col AS ...)`).
- **Why**: `SELECT *` prevents `Index Only Scan` and bloats network/sort buffers; leading wildcards and function calls over bare columns prevent standard B-tree index usage.
- **Fix**: List required columns explicitly, use `pg_trgm` GIN indexes for substring search, and use expression indexes or bare column comparisons.
- **Heuristic caveat**: An expression index on `LOWER(col)` makes `LOWER(col) = 'x'` indexable if the index already exists.

## SK040-R07 — Plan Without ANALYZE

- **What**: Detects an `EXPLAIN` plan that lacks `ANALYZE` execution metrics (`Actual Total Time`, `Actual Rows`).
- **Why**: Planner costs and row counts are estimates; without runtime counters, actual bottlenecks and misestimates cannot be verified.
- **Fix**: Export the plan with `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` (wrapped in `BEGIN; ... ROLLBACK;` for mutating statements).
- **Heuristic caveat**: When a query times out in production, a plain `EXPLAIN` is still useful as a first-pass static check.

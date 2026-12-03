# Usage Guide

`postgres-explain-review` analyzes exported PostgreSQL 14–17 `EXPLAIN` plans (`JSON` or text format) and `SQL` query files completely offline.

## Commands

### `analyze`

```sh
postgres-explain-review analyze <plan> [--sql <query.sql>] [--format json|md]
```

Arguments and flags:
- `<plan>`: Path to a PostgreSQL `EXPLAIN` output file (`.json` or `.txt`) or a `.sql` file.
- `--sql <query.sql>`: Optional path to the `SQL` query file associated with the plan.
- `--format json|md` (or `-f json|md`): Output format. Defaults to `md`.

### `diff`

```sh
postgres-explain-review diff <before> <after> [--format json|md]
```

Arguments and flags:
- `<before>`: Path to the baseline `EXPLAIN` plan before index or query changes.
- `<after>`: Path to the updated `EXPLAIN` plan after applying the optimization.
- `--format json|md`: Output format (`json` or `md`).

## Exit Codes

| Exit Code | Condition |
|---|---|
| `0` | Analysis completed with zero findings (or `diff` after-plan has zero remaining findings). |
| `1` | One or more findings (`SK040-R01` .. `SK040-R07`) were reported. |
| `2` | Usage error, missing file, input exceeds size/depth limits, or unreadable plan format. |

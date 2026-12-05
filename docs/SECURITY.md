# Security & Threat Model

## Threat Model

`postgres-explain-review` processes untrusted `SQL` files and `EXPLAIN` plans supplied by users. It is designed to operate without privileged access or network connectivity.

## Limits

- **Input Size**: `MAX_INPUT_BYTES` = 10,485,760 bytes (10 MiB).
- **Recursion Depth**: `MAX_PARSE_DEPTH` = 64 levels.
- **Networking**: No network socket operations, no API calls, no environment variable reads.
- **Memory**: Memory consumption is bounded by the input size and maximum depth.

## Not Defended

- Maliciously crafted inputs designed to deceive users regarding query performance.
- Logic flaws in performance recommendations that require human oversight.
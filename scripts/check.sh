#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
'cargo' 'fetch' '--locked'
'cargo' 'run' '--quiet' '--locked' '--manifest-path' 'scripts/check/Cargo.toml'

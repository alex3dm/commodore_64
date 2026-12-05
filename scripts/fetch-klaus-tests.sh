#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
URL="https://raw.githubusercontent.com/Klaus2m5/6502_65C02_functional_tests/master/bin_files/6502_functional_test.bin"
OUT="$ROOT/tests/data/6502_functional_test.bin"
mkdir -p "$ROOT/tests/data"
curl -fL "$URL" -o "$OUT"
echo "fa12bfc761e6f9057e4cc01a665a7b800ff01ae91f598af1e39a1201d01953fd  $OUT" | shasum -a 256 -c -
echo "OK: $OUT"

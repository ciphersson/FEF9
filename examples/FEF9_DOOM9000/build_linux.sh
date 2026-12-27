#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
FEF9C="${FEF9C:-fef9c}"
CLANG="${CLANG:-clang}"

mkdir -p "$ROOT/build"

echo "[1/4] Type/effect/borrow checking src/main.fef9..."
"$FEF9C" check "$ROOT/src/main.fef9"

echo "[2/4] Strict linting src/main.fef9..."
"$FEF9C" lint "$ROOT/src/main.fef9" --strict

echo "[3/4] Emitting Linux x86_64 LLVM 20 IR..."
"$FEF9C" emit-ir "$ROOT/src/main.fef9" --target=x86_64-unknown-linux-gnu -o "$ROOT/build/fef9_doom9000_linux.ll"

echo "[4/4] Compiling & linking single-file all-in-one Linux binary..."
(cd "$ROOT" && "$CLANG" -O3 -DNDEBUG -ffunction-sections -fdata-sections \
    "$ROOT/build/fef9_doom9000_linux.ll" "$ROOT/hal/platform_gl.c" "$ROOT/hal/embedded_assets_linux.S" \
    -Wl,--gc-sections -s -lGL -lX11 -lm -lpthread \
    -o "$ROOT/build/fef9_doom9000")

cp -f "$ROOT/build/fef9_doom9000" "$ROOT/FEF9_DOOM9000_ALL_IN_ONE"
echo "SUCCESS: $(ls -lh "$ROOT/FEF9_DOOM9000_ALL_IN_ONE")"

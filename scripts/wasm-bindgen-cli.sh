#!/usr/bin/env bash
# Prints the path of a wasm-bindgen CLI whose version is the wasm-bindgen
# crate's in Cargo.lock (the CLI refuses wasm made with another version).
# The one on PATH when it matches; else a copy installed once under
# target/tools/wasm-bindgen-<version>, so the one on PATH stays as it is
# (other projects may need it).
#
#   WASM_BINDGEN="$(scripts/wasm-bindgen-cli.sh)"
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
want="$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = |"/, ""); print; exit }' "$ROOT/Cargo.lock")"
[[ -n "$want" ]] || { echo "wasm-bindgen-cli.sh: no wasm-bindgen in Cargo.lock" >&2; exit 1; }
if command -v wasm-bindgen >/dev/null 2>&1 \
    && [[ "$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')" == "$want" ]]; then
    command -v wasm-bindgen
    exit 0
fi
dir="$ROOT/target/tools/wasm-bindgen-$want"
if [[ ! -x "$dir/bin/wasm-bindgen" ]]; then
    echo "Installing wasm-bindgen-cli $want into $dir (the version of Cargo.lock)…" >&2
    # (from the home folder: the repository's .cargo/config.toml is for its
    # own crates, not for a tool)
    (cd "$HOME" && cargo install wasm-bindgen-cli --version "$want" --locked \
        --root "$dir" --target-dir "$ROOT/target/tools/build") >&2
fi
echo "$dir/bin/wasm-bindgen"

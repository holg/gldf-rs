#!/usr/bin/env bash
# The shared screens of gldf-rs for the Apple apps: Rust (gldf-rs-app-ffi)
# → Swift bindings + one xcframework → the GldfAppKit Swift package
# (GldfApp/GldfAppKit). The way eulumdat-rs builds CandelabraKit.
#
#   scripts/build-apple.sh --dev       macOS arm64 only, debug (fast)
#   scripts/build-apple.sh --mac       macOS arm64 only, release
#   scripts/build-apple.sh --device    iOS devices + macOS, release
#   scripts/build-apple.sh --release   iOS, iOS simulator, macOS universal; release
#
# Then: (cd GldfApp/GldfAppKit && swift run GldfAppMac [file.gldf | file.l3d])
set -euo pipefail

MODE="${1:---dev}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET_DIR="$(cd "$ROOT" && cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
KIT="$ROOT/GldfApp/GldfAppKit"
GEN="$KIT/Sources/GldfAppKit"
XCF="$KIT/GldfAppFFI.xcframework"
CRATE="gldf-rs-app-ffi"
LIB="libgldf_app"

case "$MODE" in
  --dev) PROFILE="debug"; CARGO_PROFILE=(); TARGETS=(aarch64-apple-darwin) ;;
  --mac) PROFILE="release"; CARGO_PROFILE=(--release); TARGETS=(aarch64-apple-darwin) ;;
  --device) PROFILE="release"; CARGO_PROFILE=(--release); TARGETS=(aarch64-apple-ios aarch64-apple-darwin) ;;
  --release) PROFILE="release"; CARGO_PROFILE=(--release); TARGETS=(aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin x86_64-apple-darwin) ;;
  *) echo "usage: $0 --dev | --mac | --device | --release"; exit 2 ;;
esac

cd "$ROOT"
for t in "${TARGETS[@]}"; do
  echo "▸ cargo build $CRATE ($t, $PROFILE)"
  cargo build -q ${CARGO_PROFILE[@]+"${CARGO_PROFILE[@]}"} -p "$CRATE" --target "$t"
done

echo "▸ bindings"
DYLIB="$TARGET_DIR/aarch64-apple-darwin/$PROFILE/$LIB.dylib"
OUT="$TARGET_DIR/gldf-app-bindings"
rm -rf "$OUT" && mkdir -p "$OUT" "$GEN"
cargo run -q -p "$CRATE" --features bindgen --bin gldf-app-bindgen -- \
  generate --library "$DYLIB" --language swift --out-dir "$OUT" 2>/dev/null

# the Swift file's `#if canImport(<x>FFI)` guard becomes a plain import of
# the C module the xcframework carries
for swift in "$OUT"/*.swift; do
  python3 - "$swift" <<'PY'
import re, sys
p = sys.argv[1]
s = open(p).read()
s2 = re.sub(r"#if canImport\((\w+)\)\n(\s*import \1\n)#endif\n", r"\2", s)
if "#if canImport(" in s2:
    sys.exit(f"{p}: an unexpected canImport guard is left")
open(p, "w").write(s2)
PY
  cp "$swift" "$GEN/"
done

HDR="$TARGET_DIR/gldf-app-headers"
rm -rf "$HDR" && mkdir -p "$HDR"
cp "$OUT"/*.h "$HDR/"
: > "$HDR/module.modulemap"
for mm in "$OUT"/*.modulemap; do
  cat "$mm" >> "$HDR/module.modulemap"
  echo >> "$HDR/module.modulemap"
done

echo "▸ xcframework"
rm -rf "$XCF"
ARGS=()
if [[ " ${TARGETS[*]} " == *" x86_64-apple-darwin "* ]]; then
  UNIVERSAL="$TARGET_DIR/universal-apple-darwin/$PROFILE"
  mkdir -p "$UNIVERSAL"
  lipo -create "$TARGET_DIR/aarch64-apple-darwin/$PROFILE/$LIB.a" "$TARGET_DIR/x86_64-apple-darwin/$PROFILE/$LIB.a" \
    -output "$UNIVERSAL/$LIB.a"
  ARGS+=(-library "$UNIVERSAL/$LIB.a" -headers "$HDR")
fi
for t in "${TARGETS[@]}"; do
  case "$t" in
    *-apple-darwin) [[ " ${TARGETS[*]} " == *" x86_64-apple-darwin "* ]] && continue ;;
  esac
  ARGS+=(-library "$TARGET_DIR/$t/$PROFILE/$LIB.a" -headers "$HDR")
done
xcodebuild -create-xcframework "${ARGS[@]}" -output "$XCF" >/dev/null
echo "✓ $XCF ($(du -sh "$XCF" | cut -f1)); Swift in $GEN"

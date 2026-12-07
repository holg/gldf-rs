#!/bin/bash
# Build GLDF WASM viewer (gldf-rs-wasm)
#
# Usage:
#   ./scripts/build_wasm.sh              # Build (debug mode, faster)
#   ./scripts/build_wasm.sh local        # Build and serve locally on port 8052
#   ./scripts/build_wasm.sh deploy       # Build for production (release mode)
#   ./scripts/build_wasm.sh --release    # Force release build
#
# Note: do not use 'trunk serve'; serve dist/ (port 8052).
#       Use this script with 'local' argument instead.
set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
WASM_DIR="$PROJECT_DIR/crates/gldf-rs-wasm"
DIST_DIR="$WASM_DIR/dist"

MODE="build"
RELEASE=false

# Parse arguments
for arg in "$@"; do
    case $arg in
        local)
            MODE="local"
            ;;
        deploy)
            MODE="deploy"
            RELEASE=true
            ;;
        --release)
            RELEASE=true
            ;;
    esac
done

echo "=== GLDF WASM Build ==="
echo "Mode: $MODE"
echo "Release: $RELEASE"
echo ""

cd "$PROJECT_DIR"

# Step 1: Build main WASM app with trunk
echo "[1/2] Building gldf-rs-wasm with trunk..."
cd "$WASM_DIR"

if [ "$RELEASE" = true ]; then
    # For release builds, temporarily disable wasm-opt (it fails with certain WASM features)
    # by hiding it from PATH during trunk build
    WASM_OPT_PATH=$(which wasm-opt 2>/dev/null || true)
    if [ -n "$WASM_OPT_PATH" ] && [ -f "$WASM_OPT_PATH" ]; then
        echo "Temporarily disabling wasm-opt for trunk build..."
        mv "$WASM_OPT_PATH" "${WASM_OPT_PATH}.bak"
        trap "mv '${WASM_OPT_PATH}.bak' '$WASM_OPT_PATH' 2>/dev/null || true" EXIT
    fi
    trunk build --release
else
    trunk build
fi

# Step 2: Copy static files (including test GLDFs)
echo ""
echo "[2/2] Copying static files..."
cp -f "$WASM_DIR/src/static/"*.gldf "$DIST_DIR/" 2>/dev/null || true
cp -f "$WASM_DIR/src/static/"*.js "$DIST_DIR/" 2>/dev/null || true

echo ""
echo "=== Build Complete ==="
echo "Output: $DIST_DIR"
du -sh "$DIST_DIR"
echo ""

# List key files
echo "Key files:"
ls -lh "$DIST_DIR"/*.wasm 2>/dev/null | awk '{print "  " $9 ": " $5}'
ls -lh "$DIST_DIR"/*.gldf 2>/dev/null | awk '{print "  " $9 ": " $5}'

# Handle modes
if [ "$MODE" = "local" ]; then
    echo ""
    echo "=== Starting local server ==="
    echo "URL: http://localhost:8052"
    echo "Press Ctrl+C to stop"
    echo ""
    python3 -m http.server 8052 --directory "$DIST_DIR"
elif [ "$MODE" = "deploy" ]; then
    echo ""
    echo "=== Ready for deployment ==="
    echo "Upload contents of: $DIST_DIR"
fi

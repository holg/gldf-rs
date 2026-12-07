#!/bin/bash
# Build plugin WASMs and package them into GLDF files
#
# This script builds plugin WASMs that get bundled inside GLDF files.
# These are loaded via the plugin system at runtime, NOT deployed directly.
#
# For building the main viewer app, use: ./scripts/build_all.sh
set -e

echo "=== Building Plugin WASMs ==="
echo ""
echo "Note: These WASMs are bundled inside GLDF files, not deployed directly."
echo ""

# 1. Build gldf-starsky-wasm plugin
echo "📦 Building gldf-starsky-wasm..."
cd crates/gldf-starsky-wasm
wasm-pack build --target web --release
cd ../..
echo "✅ gldf-starsky-wasm built -> crates/gldf-starsky-wasm/pkg/"

echo ""
echo "=== Plugin Builds Complete ==="
echo ""
echo "Output locations:"
echo "  - gldf-starsky-wasm: crates/gldf-starsky-wasm/pkg/"
echo ""
echo "These GLDF files can be opened in the main viewer app."
echo "To build the viewer: ./scripts/build_all.sh local"

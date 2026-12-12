#!/bin/sh
# Build ush512-wasm into pkg/ (web, node, bundler) and make pkg/ an npm package
#
#   ./build.sh
#   cd pkg && npm publish     # after checking pkg/package.json
#
# Requirements:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-pack          (recommended; also shrinks the .wasm with wasm-opt)
#   or: cargo install wasm-bindgen-cli --version <wasm-bindgen version in Cargo.lock>
set -eu
cd "$(dirname "$0")"

if command -v wasm-pack >/dev/null 2>&1; then
    for target in web nodejs bundler; do
        out=$target
        [ "$target" = nodejs ] && out=node
        wasm-pack build --release --target "$target" --out-dir "pkg/$out"
    done
else
    if ! command -v wasm-bindgen >/dev/null 2>&1; then
        echo "Neither wasm-pack nor wasm-bindgen was found. Install one of them:" >&2
        echo "  cargo install wasm-pack" >&2
        exit 1
    fi
    # The wasm-bindgen CLI must match the wasm-bindgen crate version exactly
    want=$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/version = |"/, ""); print; exit}' Cargo.lock)
    have=$(wasm-bindgen --version | awk '{print $2}')
    if [ "$want" != "$have" ]; then
        echo "wasm-bindgen CLI version mismatch (need $want, have $have)" >&2
        echo "  cargo install wasm-bindgen-cli --version $want" >&2
        exit 1
    fi
    cargo build --release --target wasm32-unknown-unknown
    wasm=target/wasm32-unknown-unknown/release/ush512_wasm.wasm
    for target in web nodejs bundler; do
        out=$target
        [ "$target" = nodejs ] && out=node
        rm -rf "pkg/$out"
        wasm-bindgen "$wasm" --target "$target" --out-dir "pkg/$out"
    done
fi

node scripts/npm-package.mjs

echo "Built: pkg/ (web, node, bundler) + pkg/package.json"
echo "Test:  node test/node-test.mjs"

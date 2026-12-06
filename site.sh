#!/bin/sh
# サーバなしで動く版を site/ に作る
set -eu
cd "$(dirname "$0")"
mkdir -p site
cargo rustc --release --lib --crate-type cdylib --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/yacht.wasm site/
cargo run --release --bin export -- site

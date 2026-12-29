#!/usr/bin/env bash
# Compila el núcleo para Apple Silicon y lo empaqueta con sus bindings de Swift.
set -euo pipefail

cd "$(dirname "$0")/.."

library="core/target/release/libtenamaztli.a"
headers="build/headers"
framework="app/Frameworks/TenamaztliFFI.xcframework"

bindgen() {
    (cd core && cargo run --quiet --locked --package uniffi-bindgen -- "$@")
}

export MACOSX_DEPLOYMENT_TARGET=14.0
(cd core && cargo build --release --locked --package tenamaztli)

rm -rf "$headers" "$framework" app/Generated
mkdir -p "$headers" app/Generated
bindgen --swift-sources "../$library" ../app/Generated
bindgen --headers "../$library" "../$headers"
bindgen --modulemap --module-name TenamaztliFFI --modulemap-filename module.modulemap \
    "../$library" "../$headers"

xcodebuild -create-xcframework -library "$library" -headers "$headers" -output "$framework"

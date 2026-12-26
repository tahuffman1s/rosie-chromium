#!/bin/sh
# Builds the app for the device in rosie-apps' shared workflow (app.yml), in place of cargo:
# leaves target/$TARGET/release/chromium and chromium.files/. $TC is the toolchain.
set -eu
# The engine is not built here: build.sh fetches the published one (upstream.env).
RUST_TARGET="$TARGET" ./build.sh

#!/bin/sh
# The next package of the same Chromium (rosie-sdk's tools/follow.py runs this).
set -eu
cd "$(dirname "$0")"
. ./upstream.env
sed -i "s/^PACKAGE_BUILD=.*/PACKAGE_BUILD=$((PACKAGE_BUILD + 1))/" upstream.env
./build.sh manifest

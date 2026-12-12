#!/usr/bin/env bash
set -e

# Generate the LNReader JS runtime bundle.
bash ./scripts/build-js-assets.sh

# The Android plugin holds no native code: the backend comes with the Bridge.
bash ./scripts/build-plugin.sh "none" "rakuyomi.koplugin" "android"

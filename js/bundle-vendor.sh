#!/bin/bash
set -e
cd "$(dirname "$0")/.."

pnpm install

npx esbuild js/bridge-src.js \
  --bundle --minify --format=esm --outfile=js/bridge.bundle.js

echo "Done: js/bridge.bundle.js"

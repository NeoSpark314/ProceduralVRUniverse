#!/usr/bin/env sh
# Copies web/ to a folder for publishing and adds a version to every file the page loads, so that
# a returning visitor never mixes a cached old file with a new one. Usage: stamp-web.sh <folder> <version>
set -e
cd "$(dirname "$0")/.."
mkdir -p "$1"
cp -R web/. "$1"
stamp() { # file, name of the file it loads
  grep -q "$2['\"]" "$1" || { echo "$1 does not load $2" >&2; exit 1; }
  sed -i "s/$2\(['\"]\)/$2?v=$version\1/g" "$1"
}
version=$2
stamp "$1/index.html" main.js
stamp "$1/main.js" pvu_web.js
stamp "$1/pkg/pvu_web.js" pvu_web_bg.wasm

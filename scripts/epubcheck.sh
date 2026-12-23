#!/usr/bin/env bash
# Checks exported sample books with EPUBCheck. Needs Java.
# Usage: scripts/epubcheck.sh [BOOK.epub ...]   without books, the samples are built and checked
set -euo pipefail
cd "$(dirname "$0")/.."
version=5.4.0
sum=33350c61038e71dfb3d45a76aed04bf5481e6d5500cb780f6e98db8bbd15a28c
jar=target/epubcheck-$version/epubcheck.jar
if [ ! -f "$jar" ]; then
  mkdir -p target
  curl -fsSL -o target/epubcheck.zip "https://github.com/w3c/epubcheck/releases/download/v$version/epubcheck-$version.zip"
  echo "$sum  target/epubcheck.zip" | sha256sum -c -
  unzip -q target/epubcheck.zip -d target
fi
if [ $# -eq 0 ]; then
  rm -rf target/samples
  cargo run -q -p iveq-ingest --example samples -- target/samples
  set -- target/samples/*.epub
fi
# Books are independent, so several are checked at once.
printf '%s\0' "$@" | xargs -0 -P 4 -I{} sh -c 'out=$(java -jar "$0" --failonwarnings -q "$1" 2>&1) && echo "ok   $1" || { echo "FAIL $1"; echo "$out"; exit 1; }' "$jar" {}

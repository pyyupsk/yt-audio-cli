#!/usr/bin/env bash
# Packs each CI binary with LICENSE into yt-audio-cli-<target>.tar.gz (.zip on Windows),
# and writes SHA256SUMS. Usage: archive.sh <folder with yt-audio-cli-<target> files> <out folder>
set -euo pipefail

binaries=$1
mkdir -p "$2"
out=$(cd "$2" && pwd)
targets=(
  x86_64-unknown-linux-musl
  aarch64-unknown-linux-musl
  x86_64-apple-darwin
  aarch64-apple-darwin
  x86_64-pc-windows-msvc
)

for target in "${targets[@]}"; do
  stage=$(mktemp -d)
  cp LICENSE "$stage/"
  if [[ $target == *windows* ]]; then
    cp "$binaries/yt-audio-cli-$target.exe" "$stage/yt-audio-cli.exe"
    (cd "$stage" && zip -q -X "$out/yt-audio-cli-$target.zip" yt-audio-cli.exe LICENSE)
  else
    cp "$binaries/yt-audio-cli-$target" "$stage/yt-audio-cli"
    chmod 755 "$stage/yt-audio-cli"
    tar -C "$stage" -czf "$out/yt-audio-cli-$target.tar.gz" yt-audio-cli LICENSE
  fi
  rm -rf "$stage"
done

(cd "$out" && sha256sum yt-audio-cli-* > SHA256SUMS)

#!/usr/bin/env bash
# Runs a command until it prints the version, because new releases take minutes to reach
# registry mirrors. Usage: expect-version.sh <version> <command...>
set -uo pipefail

version=$1
shift
for attempt in $(seq 1 20); do
  if out=$("$@" 2>&1) && grep -qF "$version" <<<"$out"; then
    echo "$out"
    exit 0
  fi
  echo "attempt $attempt: ${out##*$'\n'}"
  sleep 30
done
exit 1

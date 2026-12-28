#!/usr/bin/env bash
# Builds cclean as users get it and runs it once, in a temporary home. A release needs exit 0.
# This file belongs to the repo.
set -euo pipefail
cd "$(dirname "$0")/.."

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
home_unix="$work/home"
mkdir -p "$home_unix/AppData/Local/Temp" "$home_unix/AppData/Local/npm-cache" "$home_unix/AppData/Roaming" "$home_unix/projects/app/target"
dd if=/dev/zero of="$home_unix/AppData/Local/Temp/a.bin" bs=1024 count=1 2>/dev/null
dd if=/dev/zero of="$home_unix/AppData/Local/npm-cache/b.bin" bs=1024 count=2 2>/dev/null
dd if=/dev/zero of="$home_unix/projects/app/target/out.bin" bs=1024 count=3 2>/dev/null
# A Windows program does not understand the paths of git-bash.
home="$home_unix"
if command -v cygpath >/dev/null 2>&1; then home="$(cygpath -m "$home_unix")"; fi
export CCLEAN_HOME="$home"
export LOCALAPPDATA="$home/AppData/Local"
export USERPROFILE="$home"
export APPDATA="$home/AppData/Roaming"

(cd "." && cargo build --release --locked)
target="${CARGO_TARGET_DIR:-./target}"
tool() { "$target/release/cclean" "$@"; }

# expect <exit code> <arguments>: runs the tool; its stdout is in $out afterwards.
expect() {
  local want=$1 got=0
  shift
  out="$(tool "$@" 2>"$work/stderr")" || got=$?
  [ "$got" -eq "$want" ] && return
  echo "FAIL  cclean $*: exit $got, expected $want" >&2
  printf '%s\n' "$out" >&2
  cat "$work/stderr" >&2
  exit 1
}

# has <pattern> <what>: the last stdout must match.
has() {
  if printf '%s' "$out" | grep -Eq "$1"; then
    echo "pass  $2"
    return
  fi
  echo "FAIL  $2: stdout was: $out" >&2
  exit 1
}

expect 0 --version
has '[0-9]+\.[0-9]+' "version"

usage_error='^\{.*"error": *\{.*"code": *"usage"'
expect 2 --json --no-such-flag
has "$usage_error" "usage error, --json first"
expect 2 --no-such-flag --json
has "$usage_error" "usage error, --json last"

expect 0 --json scan
has '"categories"' "scan JSON categories"
has '"total_bytes"' "scan JSON total"
has '"bytes":1024' "scan finds temp file"
has '"bytes":2048' "scan finds npm-cache file"

expect 0 --json big
has '"files"' "big JSON files"
has '"total_matches":0' "big default threshold skips small files"

expect 0 --json big --min-size 1K --limit 5
has '"total_matches":3' "big min-size 1K finds the three files"
has '"files"' "big min-size JSON files"

mkdir -p "$home_unix/AppData/Local/Temp/claude" "$home_unix/vault"
dd if=/dev/zero of="$home_unix/AppData/Local/Temp/claude/keep.bin" bs=1024 count=1 2>/dev/null
dd if=/dev/zero of="$home_unix/vault/keep.bin" bs=1024 count=1 2>/dev/null

expect 0 --json clean
has '"applied":false' "clean dry run is not applied"
has '"freed_bytes":0' "clean dry run frees nothing"
has '"total_bytes":3072' "clean dry run measures safe categories"
[ -f "$home_unix/AppData/Local/Temp/a.bin" ] && [ -f "$home_unix/AppData/Local/npm-cache/b.bin" ] || { echo "FAIL  clean dry run deleted files" >&2; exit 1; }
echo "pass  clean dry run keeps files"

expect 0 --json clean --apply
has '"applied":true' "clean apply is applied"
has '"freed_bytes":3072' "clean apply frees safe categories"
[ ! -e "$home_unix/AppData/Local/Temp/a.bin" ] && [ ! -e "$home_unix/AppData/Local/npm-cache/b.bin" ] || { echo "FAIL  clean apply kept target files" >&2; exit 1; }
echo "pass  clean apply deletes target files"
[ -f "$home_unix/AppData/Local/Temp/claude/keep.bin" ] && [ -f "$home_unix/vault/keep.bin" ] || { echo "FAIL  clean apply deleted protected or claude file" >&2; exit 1; }
echo "pass  clean apply keeps Temp/claude and vault files"

#!/usr/bin/env bash
# Builds cclean as users get it and runs it once, in a temporary home. A release needs exit 0.
# This file belongs to the repo.
set -euo pipefail
cd "$(dirname "$0")/.."

work="$(mktemp -d)"
holder=""
cleanup() {
  : >"$work/release"
  [ -z "$holder" ] || wait "$holder" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

h="$work/home"
# A Windows program does not understand the paths of git-bash.
windows_path() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s\n' "$1"; fi
}

(cd "." && cargo build --release --locked)
target="${CARGO_TARGET_DIR:-./target}"

mkdir -p "$h/AppData/Local/Temp/claude" "$h/AppData/Local/npm-cache" "$h/AppData/Roaming" \
  "$h/projects/old/target" "$h/projects/fresh/target" "$h/vault" "$h/ai/models"
: >"$h/projects/old/Cargo.toml"
: >"$h/projects/fresh/Cargo.toml"

# file <path> <bytes>
file() { head -c "$2" /dev/zero >"$1"; }
file "$h/AppData/Local/Temp/a.bin" 1024
file "$h/AppData/Local/Temp/claude/keep.bin" 1024
file "$h/AppData/Local/npm-cache/b.bin" 2048
file "$h/projects/old/target/out.bin" 3072
file "$h/projects/fresh/target/out.bin" 4096
file "$h/vault/keep.bin" 1024
file "$h/ai/models/drop.gguf" 512
touch -d '10 days ago' "$h/projects/old/target/out.bin"

# All three, or a run would clean the folders of the real PC: CCLEAN_HOME only moves cclean's own state.
home="$(windows_path "$h")"
export CCLEAN_HOME="$home"
export LOCALAPPDATA="$home/AppData/Local"
export USERPROFILE="$home"
export APPDATA="$home/AppData/Roaming"

tool() { "$target/release/cclean" "$@" </dev/null; }

fail() {
  echo "FAIL  $1" >&2
  exit 1
}

# expect <exit code> <arguments>: runs the tool; its stdout is in $out afterwards.
expect() {
  local want=$1 got=0
  shift
  out="$(tool "$@" 2>"$work/stderr")" || got=$?
  [ "$got" -eq "$want" ] && return
  printf '%s\n' "$out" >&2
  cat "$work/stderr" >&2
  fail "cclean $*: exit $got, expected $want"
}

# has <text> <what>: the last stdout must contain the literal text.
has() {
  if printf '%s' "$out" | grep -Fq -- "$1"; then
    echo "pass  $2"
    return
  fi
  fail "$2: stdout was: $out"
}

# there <what> <paths>, gone <what> <paths>: all of them, relative to the home.
there() {
  local what=$1 path
  shift
  for path in "$@"; do [ -e "$h/$path" ] || fail "$what: $path is gone"; done
  echo "pass  $what"
}
gone() {
  local what=$1 path
  shift
  for path in "$@"; do [ ! -e "$h/$path" ] || fail "$what: $path is still there"; done
  echo "pass  $what"
}

free_files=(AppData/Local/Temp/a.bin AppData/Local/npm-cache/b.bin projects/old/target/out.bin)
kept_files=(projects/fresh/target/out.bin AppData/Local/Temp/claude/keep.bin vault/keep.bin ai/models/drop.gguf)

expect 0 --version
has 'cclean ' "version"
expect 2 --json --no-such-flag
has '"code":"usage"' "usage error, --json first"
expect 2 --no-such-flag --json
has '"code":"usage"' "usage error, --json last"

expect 0 check --json
has '"total_bytes":10752' "check measures every target"
has '"free_bytes":6144' "check says what is free"
has '"approval":"ask"' "check marks the fresh build folder and the model"

expect 0 big --min-size 1K --limit 2 --json
has '"total_matches":6' "big finds the files of 1 KB and more"

expect 0 plan run --json
has '"plan":"p1"' "plan run saves plan p1"
there "a plan changes nothing" "${free_files[@]}" "${kept_files[@]}"

expect 0 apply p1 --json
has '"state":"done"' "apply p1 is done"
has '"freed_bytes":6144' "apply p1 frees the free items"
gone "apply deletes the free files" "${free_files[@]}"
there "apply keeps fresh build output, Temp/claude, vault and the model" "${kept_files[@]}"

expect 2 apply p1 --json
has 'already used by run r1' "a plan works once"

file "$h/AppData/Local/Temp/held.bin" 1024
file "$h/AppData/Local/Temp/loose.bin" 1024
HELD="$home/AppData/Local/Temp/held.bin" READY="$(windows_path "$work")/ready" RELEASE="$(windows_path "$work")/release" \
  powershell.exe -NoProfile -NonInteractive -Command '
    $file = [IO.File]::Open($env:HELD, "Open", "Read", "None")
    New-Item -ItemType File $env:READY | Out-Null
    for ($i = 0; $i -lt 1200 -and -not (Test-Path $env:RELEASE); $i++) { Start-Sleep -Milliseconds 100 }
    $file.Close()
  ' >"$work/holder.log" 2>&1 &
holder=$!
for _ in $(seq 300); do
  [ -e "$work/ready" ] && break
  kill -0 "$holder" 2>/dev/null || break
  sleep 0.1
done
[ -e "$work/ready" ] || fail "could not hold a file open: $(cat "$work/holder.log")"

expect 0 run --json
has '"state":"done"' "run with a file in use is done"
has '"result":"skipped"' "run skips the file in use"
has 'os error 32' "run says why it was skipped"
there "the file in use is left" AppData/Local/Temp/held.bin
gone "run deletes the other file" AppData/Local/Temp/loose.bin

expect 3 clean cargo-target --json
has '"code":"needs-yes"' "clean refuses an ask item"
expect 0 plan clean cargo-target --json
has '"plan":"p3"' "plan takes an ask item"
expect 3 apply p3 --json
has '"code":"needs-yes"' "apply refuses an ask item"
expect 3 clean ai-models --item "$home/ai/models/drop.gguf" --json
has '"code":"needs-yes"' "clean refuses a model"
there "nothing was changed by the refused calls" "${kept_files[@]}"

expect 0 history --json
has '"run":"r2"' "history lists the second run"
has '"run":"r1"' "history lists the first run"
if printf '%s' "$out" | grep -Fq '"run":"r3"'; then fail "a refused call left a run"; fi
expect 0 history r1 --json
has '"plan":"p1"' "history shows one run"

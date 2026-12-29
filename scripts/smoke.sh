#!/usr/bin/env bash
# Builds cclean as users get it and runs it once, in a temporary home. A release needs exit 0.
# This file belongs to the repo.
set -euo pipefail
cd "$(dirname "$0")/.."

work="$(mktemp -d)"
holder=""
# The registry key of this test home, set below. Nothing else in the registry is written.
apps_key=""
cleanup() {
  [ -z "$apps_key" ] || MSYS_NO_PATHCONV=1 reg.exe delete "$apps_key" /f >/dev/null 2>&1 || true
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

# One thing for each other kind of target. All under 1 KB, so explore --files finds what it found before.
chrome="AppData/Local/Google/Chrome/User Data/Default"
installers="Downloads"
mkdir -p "$h/$chrome/Cache" "$h/$chrome/Network" "$h/AppData/Roaming/Code/CachedData" \
  "$h/AppData/Local/pip/cache" "$h/AppData/Local/uv/cache" "$h/.cargo/registry/cache" \
  "$h/projects/web/.next" "$h/projects/py/.venv" "$h/projects/app/dist" "$h/projects/src/build" \
  "$h/$installers" "$h/RecycleBin" "$h/Windows/SoftwareDistribution/Download"
for made in "$chrome/Cache/c.bin" "$chrome/Network/Cookies" AppData/Roaming/Code/CachedData/e.bin \
  AppData/Local/pip/cache/p.bin AppData/Local/uv/cache/u.bin .cargo/registry/cache/r.crate \
  projects/web/.next/n.bin projects/py/.venv/pyvenv.cfg projects/app/dist/out.js \
  "$installers/old-setup.exe" RecycleBin/gone.txt Windows/SoftwareDistribution/Download/u.cab; do
  file "$h/$made" 512
done
: >"$h/projects/web/package.json"
: >"$h/projects/py/requirements.txt"
: >"$h/$installers/new-setup.msi"
touch -d '10 days ago' "$h/projects/web/.next/n.bin"
touch -d '1 day ago' "$h/RecycleBin/gone.txt"
# An installer is old only when also its time of creation is, which touch cannot set.
OLD="$(windows_path "$h/$installers/old-setup.exe")" powershell.exe -NoProfile -NonInteractive -Command '
  $file = Get-Item $env:OLD
  $file.CreationTime = $file.LastWriteTime = (Get-Date).AddDays(-40)
'
# app: an ignored dist. src: a build folder that git tracks, ignored all the same.
# A git hook that runs this sets variables which point to the repository of cclean.
unset $(git rev-parse --local-env-vars)
for repo in app src; do
  git init -q --template= "$h/projects/$repo"
  printf '{"scripts":{"build":"make"}}\n' >"$h/projects/$repo/package.json"
done
printf 'dist/\n' >"$h/projects/app/.gitignore"
printf 'build/\n' >"$h/projects/src/.gitignore"
printf 'int main;\n' >"$h/projects/src/build/main.c"
git -C "$h/projects/src" -c core.autocrlf=false add -f build/main.c

# For the example automation at the end. uv keeps its Pythons and its cache below the real profile.
aautomation="$(command -v aautomation || true)"
[ -n "$aautomation" ] || [ ! -x "$HOME/.cargo/bin/aautomation.exe" ] || aautomation="$HOME/.cargo/bin/aautomation.exe"
real_profile="${USERPROFILE:-}"
real_local="${LOCALAPPDATA:-}"
real_appdata="${APPDATA:-}"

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

free_files=(AppData/Local/Temp/a.bin AppData/Local/npm-cache/b.bin projects/old/target/out.bin
  "$chrome/Cache/c.bin" AppData/Roaming/Code/CachedData/e.bin AppData/Local/pip/cache/p.bin
  AppData/Local/uv/cache/u.bin .cargo/registry/cache/r.crate projects/web/.next)
ask_files=(projects/py/.venv projects/app/dist "$installers/old-setup.exe" RecycleBin/gone.txt)
never_files=(projects/src/build/main.c "$chrome/Network/Cookies" "$installers/new-setup.msi")
kept_files=(projects/fresh/target/out.bin AppData/Local/Temp/claude/keep.bin vault/keep.bin ai/models/drop.gguf
  "${ask_files[@]}" "${never_files[@]}")

expect 0 --version
has 'cclean ' "version"
# Without a terminal there is no app.
expect 2
[ -z "$out" ] || fail "cclean without a command: stdout was: $out"
grep -Fq 'Usage:' "$work/stderr" || fail "cclean without a command: no help on stderr: $(cat "$work/stderr")"
! grep -q $'\e' "$work/stderr" || fail "cclean without a command: escape characters on stderr"
echo "pass  without a command and a terminal: help, exit 2"
expect 2 --json
has '"code":"usage"' "--json without a command is a usage error"
! printf '%s' "$out" | grep -q $'\e' || fail "cclean --json: escape characters on stdout"
! grep -q $'\e' "$work/stderr" || fail "cclean --json: escape characters on stderr"
expect 2 --json --no-such-flag
has '"code":"usage"' "usage error, --json first"
expect 2 --no-such-flag --json
has '"code":"usage"' "usage error, --json last"

expect 0 check --json
has '"total_bytes":16384' "check measures every target"
has '"free_bytes":9216' "check says what is free"
for id in browser-cache editor-cache pip-cache uv-cache cargo-registry next-build python-venv \
  build-output old-installers recycle-bin windows-update-cache; do
  has "\"target\":\"$id\"" "check finds $id"
done
has '"approval":"ask"' "check marks the fresh build folder and the model"

expect 0 explore --files --min-size 1K --limit 2 --json
has '"total_matches":6' "explore --files finds the files of 1 KB and more"

expect 0 plan run --json
has '"plan":"p1"' "plan run saves plan p1"
there "a plan changes nothing" "${free_files[@]}" "${kept_files[@]}"

expect 0 apply p1 --json
has '"state":"done"' "apply p1 is done"
has '"freed_bytes":9216' "apply p1 frees the free items"
gone "apply deletes the free files" "${free_files[@]}"
there "apply keeps what asks, fresh build output, Temp/claude, vault and the model" "${kept_files[@]}"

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

# Questions. In this home the answer comes from stand-ins/answer.txt, and no window opens.
: >"$work/release"
wait "$holder"
holder=""
file "$h/AppData/Local/Temp/c.bin" 1024

# warned <text> <what>: the last stderr must contain the literal text.
warned() {
  grep -Fq -- "$1" "$work/stderr" || fail "$2: stderr was: $(cat "$work/stderr")"
  echo "pass  $2"
}
answer() {
  mkdir -p "$h/stand-ins"
  printf '%s\n' "$1" >"$h/stand-ins/answer.txt"
}

expect 3 clean temp cargo-target --json
has '"run":"r3"' "free items are done in the call that asks"
has '"asked":{"plan":"p4","state":"waiting"' "the ask item waits in a plan of its own"
has '"window":"none"' "no window opens in a test home"
warned 'no window: this is a test home' "stderr says why"
gone "the free file is deleted" AppData/Local/Temp/c.bin AppData/Local/Temp/held.bin
there "the ask item is kept" projects/fresh/target/out.bin

expect 0 history p4 --json
has '"state":"waiting"' "history shows the waiting question"
expect 0 history --json
has '"waiting":[{"plan":"p4"' "history lists what waits"

answer no
expect 3 answer p4 --json
expect 0 history p4 --json
has '"state":"no"' "no is recorded"
expect 2 apply p4 --json
has 'said no to plan p4' "a declined plan is refused"
expect 2 answer p4 --json
there "no changes nothing" projects/fresh/target/out.bin

answer yes
expect 3 clean ai-models --item "$home/ai/models/drop.gguf" --json
has '"asked":{"plan":"p5"' "a model waits for a yes"
expect 0 history p5 --json
has '"state":"yes"' "yes is recorded"
has '"run":"r4"' "yes names its run"
gone "yes deletes the model" ai/models/drop.gguf

printf 'done\n' >"$h/stand-ins/admin-test.txt"
expect 3 clean admin-test --json
has '"asked":{"plan":"p6"' "an admin item waits for a yes"
expect 0 history r5 --json
has '"state":"done"' "admin-test runs through the copy"
has '"target":"admin-test"' "the run names admin-test"

# One yes for all the other items that ask. The admin job answers from its stand-in.
printf 'done\n' >"$h/stand-ins/windows-update-cache.txt"
expect 3 clean python-venv build-output old-installers recycle-bin windows-update-cache --json
has '"asked":{"plan":"p7"' "the other ask items wait in one plan"
expect 0 history p7 --json
has '"state":"yes"' "one yes is recorded"
has '"run":"r6"' "it names its run"
expect 0 history r6 --json
has '"state":"done"' "the run of the ask items is done"
has '"target":"windows-update-cache"' "the update cache runs through the copy"
gone "yes deletes what asked" "${ask_files[@]}"
there "tracked build output, cookies and the new installer are kept" "${never_files[@]}"

# A profile outside CCLEAN_HOME: no test home, so the answer file must not count.
o="$work/other"
mkdir -p "$o/AppData/Local" "$o/AppData/Roaming" "$o/.cache/torch"
file "$o/.cache/torch/w.pt" 512
other="$(windows_path "$o")"
USERPROFILE="$other" LOCALAPPDATA="$other/AppData/Local" APPDATA="$other/AppData/Roaming" \
  expect 3 clean torch --json
has '"window":"none"' "no window with a moved state folder"
warned 'CCLEAN_HOME is set' "stderr names CCLEAN_HOME"
[ -e "$o/.cache/torch/w.pt" ] || fail "a profile outside CCLEAN_HOME was cleaned"
expect 0 history p8 --json
has '"state":"waiting"' "the stand-in does not answer for a profile outside"
there "vault and Temp/claude are kept" vault/keep.bin AppData/Local/Temp/claude/keep.bin

expect 0 history --json
has '"run":"r2"' "history lists the second run"
has '"run":"r1"' "history lists the first run"
expect 0 history r1 --json
has '"plan":"p1"' "history shows one run"

# Installed apps. They are entries in the test key of this home, which cclean names by a hash of
# the real path of the home. No uninstaller starts: stand-ins/uninstall.txt says what one does.
# reg <arguments>: reg.exe must get /v and its like as they are.
reg() { MSYS_NO_PATHCONV=1 reg.exe "$@"; }
real="$(cygpath -wl "$h" | tr '[:upper:]' '[:lower:]')"
apps_key="HKCU\\Software\\cclean-test\\$(printf '%s' "\\\\?\\$real" | sha256sum | cut -c1-32)"
# value <key below the test key> <name> <text>
value() { reg add "$apps_key\\$1" /v "$2" /d "$3" /f >/dev/null; }
# app <key> <name> <folder of its uninstaller, below the home>; the program has to be there.
app() {
  value "user\\$1" DisplayName "$2"
  mkdir -p "$h/$3"
  : >"$h/$3/uninstall.exe"
  value "user\\$1" UninstallString "$(cygpath -wl "$h/$3/uninstall.exe")"
}
programs="AppData/Local/Programs"
tool_folder="$(cygpath -wl "$h")\\AppData\\Local\\Programs\\Smoke Tool"
app SmokeTool "Smoke Tool" "$programs/Smoke Tool"
value 'user\SmokeTool' InstallLocation "$tool_folder"
app SmokeStays "Smoke Stays" Apps/Stays
app SmokeGame "Smoke Game" Apps/Game
value Run SmokeTool "\"$tool_folder\\tool.exe\""
mkdir -p "$h/AppData/Roaming/Smoke Tool" "$h/AppData/Roaming/Smoke Stays"
leftovers=("$programs/Smoke Tool" "AppData/Roaming/Smoke Tool")
file "$h/$programs/Smoke Tool/log.txt" 512
file "$h/AppData/Roaming/Smoke Tool/settings.ini" 512
file "$h/AppData/Roaming/Smoke Stays/keep.ini" 512
printf '%s\n' 'user/SmokeTool=done' 'user/SmokeStays=stays' >"$h/stand-ins/uninstall.txt"

# hasnt <text> <what>: the last stdout must not contain the literal text.
hasnt() {
  if printf '%s' "$out" | grep -Fq -- "$1"; then
    fail "$2: stdout was: $out"
  fi
  echo "pass  $2"
}

expect 0 apps --json
has '"name":"Smoke Tool"' "apps lists an installed app"
has '"entertainment":1' "apps counts what it leaves out"
hasnt 'Smoke Game' "apps does not name an entertainment app"

expect 3 apps remove "Smoke Tool" "Smoke Stays" --json
has '"asked":{"plan":"p9"' "removing apps waits for a yes"
expect 0 history p9 --json
has '"run":"r7"' "yes to the apps names its run"
# One app stays, so the run is partial.
expect 0 history r7 --json
has '"state":"partial"' "an app that stays makes the run partial"
has 'the app is still there' "the run says why it stays"
expect 0 apps --json
hasnt '"name":"Smoke Tool"' "the removed app is gone"
has '"name":"Smoke Stays"' "the other app is still installed"

expect 0 check leftovers --json
has 'Run: SmokeTool' "check finds the Run value of the removed app"
has 'Programs\\Smoke Tool' "check finds its program folder"
has 'Roaming\\Smoke Tool' "check finds its settings folder"
hasnt 'Smoke Stays' "the folder of an installed app is no leftover"
expect 2 clean leftovers --json
there "leftovers go only by name" "${leftovers[@]}"

expect 3 clean leftovers --item "$home/$programs/Smoke Tool" --item "$home/AppData/Roaming/Smoke Tool" \
  --item "Run: SmokeTool" --json
has '"asked":{"plan":"p10"' "the leftovers wait for a yes"
expect 0 history p10 --json
has '"run":"r8"' "yes to the leftovers names its run"
expect 0 history r8 --json
has '"state":"done"' "the leftovers are removed"
gone "yes deletes the leftover folders" "${leftovers[@]}"
! reg query "$apps_key\\Run" /v SmokeTool >/dev/null 2>&1 || fail "the Run value is still there"
echo "pass  yes deletes the Run value"
there "the folder of another app is kept" AppData/Roaming/Smoke\ Stays/keep.ini

# Debloat and undo. The settings are values below the test key, the Store apps a stand-in file. The
# copy that stands in for the elevated one writes the admin value.
advertising="$apps_key\\HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\AdvertisingInfo"
collection="$apps_key\\HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection"
reg add "$advertising" /v Enabled /t REG_DWORD /d 1 /f >/dev/null
reg add "$collection" /v AllowTelemetry /t REG_DWORD /d 3 /f >/dev/null
printf '%s\n' Microsoft.YourPhone_1.0.0.0_x64__8wekyb3d8bbwe >"$h/stand-ins/store-apps.txt"
settings() { reg query "$apps_key\\HKCU" /s && reg query "$apps_key\\HKLM" /s; }
# number <key> <name> <value as reg.exe shows it> <what>
number() {
  reg query "$1" /v "$2" | tr -d '\r' | grep -Eq "REG_DWORD +$3\$" || fail "$4"
  echo "pass  $4"
}
start="$(settings)"

expect 0 list --json
has '"id":"phone-link","group":"debloat"' "list names the debloat items"
expect 0 debloat --json
has '"id":"advertising-id","kind":"setting"' "debloat lists the settings"
has '"id":"phone-link","kind":"store_app"' "debloat lists the Store apps"
[ "$(settings)" = "$start" ] || fail "the list changed a setting"

expect 3 debloat advertising-id diagnostic-data phone-link --json
has '"asked":{"plan":"p11"' "debloat waits for a yes"
expect 0 history p11 --json
has '"run":"r9"' "yes to debloat names its run"
expect 0 history r9 --json
has '"state":"done"' "debloat is done"
number "$advertising" Enabled 0x0 "the user setting is off"
number "$collection" AllowTelemetry 0x1 "the admin setting is off"
! grep -Fq YourPhone "$h/stand-ins/store-apps.txt" || fail "the Store app is still there"
echo "pass  the Store app is removed"

expect 3 undo r9 --json
has '"undo_of":"r9"' "undo waits for a yes"
expect 0 history p12 --json
has '"run":"r10"' "yes to the undo names its run"
expect 0 history r10 --json
has '"state":"done"' "the undo is done"
[ "$(settings)" = "$start" ] || fail "undo did not put the settings back: $(settings)"
echo "pass  undo puts the settings back as they were"
grep -Fq Microsoft.YourPhone_ "$h/stand-ins/store-apps.txt" || fail "the Store app is not back"
echo "pass  undo installs the Store app again"
expect 2 undo r9 --json
has 'nothing left to put back' "a second undo has nothing to do"

# Startup, optimise, memory and status. The entries are a value below the test key and a task in a
# stand-in file, the processes a list: nothing of the PC is switched, repaired or closed.
asked() { # <arguments>: a call that waits for a yes, which the stand-in gives; the run is in $out
  local plan run
  expect 3 "$@" --json
  plan="$(printf '%s' "$out" | grep -o '"plan":"p[0-9]*"' | tail -n 1 | cut -d'"' -f4)"
  expect 0 history "$plan" --json
  run="$(printf '%s' "$out" | grep -o '"run":"r[0-9]*"' | cut -d'"' -f4)"
  [ -n "$run" ] || fail "cclean $*: the yes gave no run: $out"
  expect 0 history "$run" --json
}

value Run Mine 'C:\Apps\mine.exe'
cat >"$h/stand-ins/tasks.xml" <<'TASKS'
<Tasks>

<!-- \Smoke Task -->
<?xml version="1.0" encoding="UTF-16"?>
<Task>
  <Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>someone</UserId></Principal></Principals>
  <Settings><Enabled>true</Enabled></Settings>
  <Actions Context="Author"><Exec><Command>C:\Apps\task.exe</Command></Exec></Actions>
</Task>

</Tasks>
TASKS
expect 0 startup --json
has '"id":"user/Mine","name":"Mine","source":"user","program":"C:\\Apps\\mine.exe","state":"on"' "startup lists the user entry"
has '"source":"task","program":"C:\\Apps\\task.exe","state":"on","admin":true' "startup lists the task"
before="$out"

asked startup off Mine '\Smoke Task'
has '"state":"done"' "a yes switches the entry and the task off"
run_off="$(printf '%s' "$out" | grep -o '"run":"r[0-9]*"' | cut -d'"' -f4)"
expect 0 startup --json
has '"program":"C:\\Apps\\mine.exe","state":"off"' "the user entry is off"
has '"program":"C:\\Apps\\task.exe","state":"off"' "the task is off"
asked undo "$run_off"
has '"state":"done"' "the undo of startup is done"
expect 0 startup --json
[ "$out" = "$before" ] || fail "undo did not put startup back: $out"
echo "pass  undo puts startup back as it was"

mkdir -p "$h/AppData/Local/Microsoft/Windows/Explorer"
file "$h/AppData/Local/Microsoft/Windows/Explorer/thumbcache_256.db" 512
expect 0 optimise --json
has '"target":"flush-dns","path":"flush-dns","result":"done"' "bare optimise flushes the DNS cache"
gone "bare optimise deletes the thumbnail cache" AppData/Local/Microsoft/Windows/Explorer/thumbcache_256.db
echo done >"$h/stand-ins/trim.txt"
asked optimise trim
has '"target":"trim","path":"\\\\?\\C:\\","result":"done"' "a yes runs one repair through its stand-in"

printf '%s\n' '10|0|cclean|1000' '20|0|C:\Apps\chrome.exe|800000000' >"$h/stand-ins/processes.txt"
asked memory close chrome
has '"freed_memory_bytes":800000000' "a yes closes one program"
grep -Fq 'taskkill.exe /PID 20' "$h/stand-ins/started.txt" || fail "the program was not asked to close"

printf '%s\n' '{"drives":[{"path":"C:\\","total_bytes":1000,"available_bytes":50}]}' >"$h/stand-ins/status.json"
expect 0 status --json
has '"id":"drive-space"' "status finds the full drive"

# Explore: lists, a refusal, and a delete that the stand-in says yes to. The bin is a folder here.
mkdir -p "$h/old-videos"
file "$h/old-videos/party.mp4" 4096
expect 0 explore --json
has 'old-videos","kind":"folder","bytes":4096' "explore lists a folder with its size"
expect 0 explore "$home/old-videos" --files --min-size 1K --json
has '"total_matches":1' "explore --files lists the file in it"
expect 2 explore delete "$home/vault" --json
has 'cclean never touches' "a protected path is refused"
there "the refused folder is kept" vault/keep.bin
expect 2 big --json
answer yes
asked explore delete "$home/old-videos"
has '"state":"done"' "the delete of explore is done"
has '"recycled_bytes":4096' "the run says what went to the bin"
gone "the folder is no longer there" old-videos
there "it is in the Recycle Bin" RecycleBin/old-videos/party.mp4

# The example automation: its plan passes the check of aautomation, and its two scripts take the
# report of a real run. aautomation never saves or runs it here.
example=examples/nightly-clean
if [ -z "$aautomation" ]; then
  echo "skip  aautomation not found: the plan of the example is not checked"
else
  out="$(AAUTOMATION_HOME="$home/aautomation" "$aautomation" check "$example" --json)" ||
    fail "aautomation check of the example: $out"
  has '"ok":true' "aautomation accepts the example"
  has '"warnings":[]' "aautomation has no warning about the example"
fi

# script <name> <run report>: runs a script of the example as aautomation does; its answer is in $out.
script() {
  out="$(printf '{"inputs":{},"steps":{"clean":%s},"memory":{},"files":""}' "$2" |
    USERPROFILE="$real_profile" LOCALAPPDATA="$real_local" APPDATA="$real_appdata" \
      uv run "$example/$1" 2>"$work/stderr")" || fail "$1: $(cat "$work/stderr")"
}

if ! command -v uv >/dev/null 2>&1; then
  echo "skip  uv not found: the scripts of the example are not run"
else
  mkdir -p "$h/projects/old/target" "$h/projects/web/node_modules/pkg"
  for made in projects/old/target/out.bin projects/web/node_modules/pkg/index.js; do
    file "$h/$made" 512
    touch -d '10 days ago' "$h/$made"
  done
  expect 0 run --json
  report="$out"
  gone "the run frees build folders" projects/old/target projects/web/node_modules/pkg/index.js
  script report.py "$report"
  has '"text": "Freed ' "report.py says what was freed"
  script check.py "$report"
  has '{"ok": true}' "check.py agrees with the run"
  # The fresh build folder is still there, with a file from before this run.
  started="$(printf '%s' "$report" | grep -o '"started_at_ms":[0-9]*')"
  script check.py "{$started,\"items\":[{\"target\":\"cargo-target\",\"path\":\"$home/projects/fresh/target\",\"result\":\"done\"}]}"
  has '"ok": false' "check.py sees a file that should be gone"
  script report.py '{"freed_bytes":0,"items":[]}'
  has '{"stop": "Nothing to clean."}' "report.py stops when nothing was freed"
fi

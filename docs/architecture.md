# Architecture

## Overview
`cclean` is a Rust command-line tool that finds and clears what fills a Windows drive. `check` finds the items of a fixed set of clean targets, `list` names the targets, `run` and `clean` delete them, `plan` and `apply` do that in two steps, `history` shows past runs, and `big` lists files at or above a size threshold. Local AI model files are the target `ai-models`, deleted one by one with guarded launcher repoint. All use a multithreaded directory walk without admin rights: `check`, `run`, `clean` and `plan` their own, `big` and `ai-models` the one of jwalk. The library core takes roots as a `Roots` struct and does not read environment variables, so it can be reused on other operating systems later; `ProtectedPaths` takes explicit paths plus system paths resolved from environment in the CLI.

## Parts
- `src/main.rs`: process entry; reads raw args to detect `--json`, parses the CLI with clap `try_parse_from`, dispatches, and turns errors into exit codes.
- `src/cli/mod.rs`: clap definitions (`Cli`, `Command`), global `--json`, dispatch, JSON/text error documents, exit codes `0`/`1`/`2`/`3` (`needs-yes`).
- `src/cli/check.rs`: `check [target...]`; every target or the named ones with their items (listed in text when named), a model inside a checked cache counted once, `total_bytes`, `free_bytes` (what `run` would clean), the size of the drive of the user profile and `skipped_dirs`. Changes nothing.
- `src/cli/list.rs`: `list`; the targets, without looking for files.
- `src/cli/action.rs`: `run` and `clean [target...] [--item <path>] [--repoint-to <model>]`. In a terminal they show the plan and ask. With `--json` or without a terminal they apply free items at once, and do nothing when an item needs a yes.
- `src/cli/plan.rs`: `plan run` and `plan clean`; saves a plan and changes nothing.
- `src/cli/apply.rs`: `apply <plan>`, and the step that runs a plan for `run` and `clean`; exit 1 with the report on stdout when an item failed.
- `src/cli/history.rs`: `history` and `history <run>`.
- `src/cli/selection.rs`: the items an action is about: without a target the free items of the clean group, with targets all their items. `ai-models` takes only the `--item` paths, or the ones a person picks, and is validated here. An unknown name is a usage error that names the closest target.
- `src/cli/session.rs`: roots, protected paths and state folder from the environment.
- `src/cli/prompt.rs`: whether a person can be asked (stdin and stderr are terminals, no `--json`) and the `[y/N]` question on stderr. Only that answer gives `Consent::Person`.
- `src/cli/output.rs`: JSON and text writing, error documents and byte sizes.
- `src/cli/report.rs`: text of what was found, plans and runs; `layout.rs` aligns it, `style.rs` colours it.
- `src/cli/progress.rs`: the line on stderr while scanning and cleaning, only in a terminal without `--json`.
- `src/cli/big.rs`: `big` command; CLI arguments (`PATH...`, `--min-size`, `--limit`), default roots from `USERPROFILE`, one line per file or `BigReport` JSON.
- `src/cli/choose.rs`: the numbered choice of models that nothing uses, when a person named none.
- `src/apply_models.rs`: applies the `ai-models` items of a plan in one step before the folders, against a fresh catalog, and previews launcher changes.
- `src/models/mod.rs`: report types (`ModelsReport`, `ModelFile`, `ModelCleanReport`, `ModelClean`, `ModelFailure`, `LauncherUpdate`) and `ModelError`.
- `src/models/discover.rs`: walks the five model roots from `USERPROFILE` (`ai`, `.ollama\models`, `.cache\basalt`, `.cache\huggingface`, `.cache\torch`), filters by model extensions and Ollama/HuggingFace blob rules, excludes `.exe`/`.dll`, links and `.venv`/`.git`/`node_modules`, counts unreadable dirs in `skipped_dirs`, attaches launchers and active state, sorts by bytes descending then path.
- `src/models/launcher.rs`: discovers `.bat`/`.cmd`/`.ps1` launchers under `%USERPROFILE%\ai` and matches launchers containing a model's file name (case-insensitive on Windows).
- `src/models/active.rs`: reads running process command lines and cwds with `sysinfo`, parses `--model`/`-m` arguments, normalizes paths against the process cwd, matches case-insensitively on Windows; never infers active state from names or docs.
- `src/models/delete.rs`: matches selected paths to the catalog and validates `--repoint-to`, chooses the kept model (the flag or the unique remaining model), refuses active models, protected paths, links, directories, engine files and non-UTF-8 launchers, writes `<launcher>.bak` and repoints launcher tokens before deleting, deletes per file, re-measures freed bytes and collects `failed`.
- `src/clean/mod.rs`: the parts `apply` uses to check and delete.
- `src/clean/protect.rs`: `ProtectedPaths` (`vault`, `.ssh`, `Pictures`, `Documents`, `Desktop` under the user profile plus `SystemRoot`, `Windows.old`, `ProgramFiles`, `ProgramFiles(x86)` from the environment); normalizes paths and refuses candidates equal to or inside a protected path.
- `src/clean/inspect.rs`: `inspect_unused` looks through a build folder before its first delete: nothing in it is newer than the plan, held by a program or protected. It opens each file with the rights a delete needs and reads the times from the file itself.
- `src/clean/delete.rs`: per-rule deletion, collected in a `Deletion`. Files that changed after the plan are reported and stay, and what was created later stays unreported. It deletes top-level children of root categories (keeping the root, refusing a root that is a link or not a directory), skips `Temp\claude` and `Temp\opencode` case-insensitively on Windows, deletes nested `target`/`node_modules` dirs only when under `projects`/`worktrees` search roots with exact names and not links, never follows symlinks or junctions, deletes files one by one and dirs bottom-up, and records each failure in `failed` while siblings continue.
- `src/state.rs`: the state folder (`CCLEAN_HOME`, else `%LOCALAPPDATA%\cclean`), its numbered JSON records with a format version, replacement in one step, removal of the oldest, and the lock that allows one change at a time.
- `src/plan.rs`: `save_plan` and `read_plan`; a plan is valid for 24 hours and works once.
- `src/apply.rs`: `apply` runs a saved plan. It scans the targets of the plan again, acts only on planned paths that still qualify, refuses the files of active models when it cleans `huggingface` or `torch`, refuses ask items without a person (`check_usable` tells this before anyone is asked), and saves the run before the first change, after each item and at the end.
- `src/history.rs`: the run report (`Run`, `RunItem`, the launcher changes with their backups), `history` and `read_run`. A run without an end is `interrupted` when nobody holds the change lock.
- `src/roots.rs`: `Roots::from_env` from `LOCALAPPDATA` and `USERPROFILE`.
- `src/target/mod.rs`: the words of the target list (`Target`, `Item`, `Group`, `Effect`, `ApprovalRule`) and `targets()`, the one list of everything cclean knows. A target need not be a folder.
- `src/target/clean.rs`: the eleven clean targets, the mapping from each to its root path or nested directory search, and the proof that Cargo made a `target` dir.
- `src/target/approval.rs`: `approval`, which says `free` or `ask` with a reason for one item from its target, the time of its newest file and the current time. It reads no clock and no disk.
- `src/scan/mod.rs`: `find_items` finds the items of the chosen targets with size, newest file time and approval, and reports each finished target through a callback on the calling thread. Every root folder is one search; all nested targets share one search, so the project folders are read once. Totals are summed by the caller.
- `src/scan/walk.rs`: the parallel walk. Each folder is one job on the rayon pool that `jwalk` brings. Size and time come from the directory listing, links are never entered, nested finds belong to the outermost folder, and folders that cannot be read are counted.
- `src/scan/links.rs`: tells links and junctions apart from real files and folders; `big` and model discovery use it too.
- `src/disk.rs`: total and available bytes of the drive a path is on, via `sysinfo`.
- `src/big.rs`: walks roots, collects files at or above a threshold, parses sizes (`parse_size`), sorts largest first by path, applies the limit and builds `BigReport`.
- `docs/contract.md`: what callers can rely on: targets, approval, JSON documents, exit codes and the limits of a plan. `skills/cclean/SKILL.md` is the short form for agents; `scripts/install.sh` installs it.
- `scripts/smoke.sh`: the release build run through check, plan, apply, run and history in a temporary home.
- `tests/`: library tests (`target.rs`, `cargo_target.rs`, `scan.rs`, `clean.rs`, `plan_apply.rs`, `models.rs`, `models_delete.rs`, `models_apply.rs`) and CLI integration tests (`cli_check.rs`, `cli_clean.rs`, `cli_plan.rs`, `cli_history.rs`, `cli_usage.rs`, `cli_big.rs`, `cli_models.rs`; shared home in `common/`) that run the binary against temporary roots and a temporary `CCLEAN_HOME`.

## Data and files
- Inputs: environment variables `LOCALAPPDATA` and `USERPROFILE` (resolved in `src/roots.rs`; `big` also reads `USERPROFILE` when no path is given), and `SystemRoot`, `SystemDrive`, `ProgramFiles`, `ProgramFiles(x86)` for protected system paths. `ai-models` additionally reads launcher files under `%USERPROFILE%\ai` and running process command lines and cwds via `sysinfo` for active detection. `CCLEAN_HOME` moves only cclean's own state (not the folders that get cleaned, see `docs/contract.md`); the library writes `state\plans\p<N>.json`, `state\runs\r<N>.json` and `state\change.lock` there. `plan`, `apply`, `run`, `clean` and `history` use them.
- `check` and `big` read only file metadata (size, type, attributes) under the target roots or the paths given to `big`. Listing models reads metadata and launcher text. `apply`, `run` and `clean` delete the files of a saved plan (permanently, no Recycle Bin). For a model, apply re-measures the file and writes `<launcher>.bak` plus the edited launcher before removing a referenced model. Protected paths are refused, links are never followed, and it makes no network calls.
- Output: one JSON document on stdout with `--json` (including errors, except a run report with failures which stays on stdout with exit 1); plain text on stdout and `error: <message>` (or the confirmation prompt) on stderr otherwise.

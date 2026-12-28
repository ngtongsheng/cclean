# Architecture

## Overview
`cclean` is a Rust command-line tool that finds and clears what fills a Windows drive. `scan` measures a fixed set of cleanup categories, `big` lists files at or above a size threshold, and `cclean clean` plans deletions or deletes them with `--apply`. All use a multithreaded directory walk (jwalk) without admin rights. The library core takes roots as a `Roots` struct and does not read environment variables, so it can be reused on other operating systems later; `ProtectedPaths` takes explicit paths plus system paths resolved from environment in the CLI.

## Parts
- `src/main.rs`: process entry; reads raw args to detect `--json`, parses the CLI with clap `try_parse_from`, dispatches, and turns errors into exit codes.
- `src/cli/mod.rs`: clap definitions (`Cli`, `Command`), global `--json`, dispatch, JSON/text error documents, exit codes `0`/`1`/`2`.
- `src/cli/scan.rs`: `scan` command; sorts categories by kind then bytes descending, renders the text tables with section headings, path list and total, or serializes `ScanReport` as JSON.
- `src/cli/big.rs`: `big` command; CLI arguments (`PATH...`, `--min-size`, `--limit`), default roots from `USERPROFILE`, text table or `BigReport` JSON.
- `src/cli/clean.rs`: `clean` command; category selection (default: safe categories only), dry-run vs `--apply`, interactive confirmation when stdin is a terminal and neither `--json` nor `--yes` is set, report ordering, text table or `CleanReport` JSON, exit 1 with report on stdout when deletions failed.
- `src/clean/mod.rs`: `clean` engine; scans selected categories before deletion, returns a `CleanReport` with `applied`, `total_bytes`, `freed_bytes`, `failed` and per-category `bytes`/`freed_bytes`/`paths`, and after `--apply` re-scans the selected categories so `freed_bytes` is measured from what actually disappeared.
- `src/clean/protect.rs`: `ProtectedPaths` (`vault`, `.ssh`, `Pictures`, `Documents`, `Desktop` under the user profile plus `SystemRoot`, `Windows.old`, `ProgramFiles`, `ProgramFiles(x86)` from the environment); normalizes paths and refuses candidates equal to or inside a protected path.
- `src/clean/delete.rs`: per-rule deletion; deletes top-level children of root categories (keeping the root), skips `Temp\claude` and `Temp\opencode`, deletes nested `target`/`node_modules` dirs only when under `projects`/`worktrees` search roots with exact names and not links, never follows symlinks or junctions, deletes files one by one and dirs bottom-up, and records each failure in `failed` while siblings continue.
- `src/categories.rs`: category list (id, title, kind), `Roots::from_env` from `LOCALAPPDATA` and `USERPROFILE`, and the mapping from each category to its root path or nested directory search.
- `src/scan.rs`: measures categories with jwalk; skips `Temp\claude` and `Temp\opencode`, symlinks and junctions; counts unreadable directories in `skipped_dirs`; exposes link helpers for `big`.
- `src/big.rs`: walks roots, collects files at or above a threshold, parses sizes (`parse_size`), sorts largest first by path, applies the limit and builds `BigReport`.
- `tests/`: library tests (`scan.rs`, `clean.rs`) and CLI integration tests (`cli_scan.rs`, `cli_big.rs`, `cli_clean.rs`) that run the binary against temporary roots.

## Data and files
- Inputs: environment variables `LOCALAPPDATA` and `USERPROFILE` (resolved in `src/categories.rs`; `big` also reads `USERPROFILE` when no path is given), and `SystemRoot`, `SystemDrive`, `ProgramFiles`, `ProgramFiles(x86)` for protected system paths. `CCLEAN_HOME` moves settings, state and logs under one folder per `docs/cli-rules.md`; this version writes none of them.
- `scan` and `big` read only file metadata (size, type, attributes) under the category roots or the paths given to `big`. `clean` deletes files only with `--apply` (permanently, no Recycle Bin); without it nothing changes. After `--apply` it re-scans the selected categories to measure `freed_bytes`. Protected paths are refused, links are never followed, and it makes no network calls.
- Output: one JSON document on stdout with `--json` (including errors, except a clean report with failures which stays on stdout with exit 1); plain text on stdout and `error: <message>` (or the confirmation prompt) on stderr otherwise.

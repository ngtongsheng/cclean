# Architecture

## Overview
`cclean` is a Rust command-line tool that finds what fills a Windows drive. This version is read-only: `scan` measures a fixed set of cleanup categories and `big` lists files at or above a size threshold. Both use a multithreaded directory walk (jwalk) without admin rights. The library core takes roots as a `Roots` struct and does not read environment variables, so it can be reused on other operating systems later.

## Parts
- `src/main.rs`: process entry; reads raw args to detect `--json`, parses the CLI with clap `try_parse_from`, dispatches, and turns errors into exit codes.
- `src/cli/mod.rs`: clap definitions (`Cli`, `Command`), global `--json`, dispatch, JSON/text error documents, exit codes `0`/`1`/`2`.
- `src/cli/scan.rs`: `scan` command; sorts categories by kind then bytes descending, renders the text tables with section headings, path list and total, or serializes `ScanReport` as JSON.
- `src/cli/big.rs`: `big` command; CLI arguments (`PATH...`, `--min-size`, `--limit`), default roots from `USERPROFILE`, text table or `BigReport` JSON.
- `src/categories.rs`: category list (id, title, kind), `Roots::from_env` from `LOCALAPPDATA` and `USERPROFILE`, and the mapping from each category to its root path or nested directory search.
- `src/scan.rs`: measures categories with jwalk; skips `Temp\claude` and `Temp\opencode`, symlinks and junctions; counts unreadable directories in `skipped_dirs`; exposes link helpers for `big`.
- `src/big.rs`: walks roots, collects files at or above a threshold, parses sizes (`parse_size`), sorts largest first by path, applies the limit and builds `BigReport`.
- `tests/`: library tests (`scan.rs`) and CLI integration tests (`cli_scan.rs`, `cli_big.rs`) that run the binary against temporary roots.

## Data and files
- Inputs: environment variables `LOCALAPPDATA` and `USERPROFILE` (resolved in `src/categories.rs`; `big` also reads `USERPROFILE` when no path is given). `CCLEAN_HOME` moves settings, state and logs under one folder per `docs/cli-rules.md`; this version writes none of them.
- Reads only file metadata (size, type, attributes) under the category roots or the paths given to `big`. It never writes, moves or deletes user files and makes no network calls.
- Output: one JSON document on stdout with `--json` (including errors); plain text on stdout and `error: <message>` on stderr otherwise.

# cclean

Finds and clears the files that fill a Windows drive, such as caches, build output and big files.

## Install
`bash scripts/install.sh`

Builds `cclean`, installs it for the current user (`cargo install --path . --locked`) and copies the agent skill to `~/.claude/skills/cclean` and `~/.agents/skills/cclean` when those folders exist.

## Development
- `cargo run -- scan` builds and runs the scan
- `bash scripts/check.sh` runs format, lint and tests
- `bash scripts/smoke.sh` builds the release binary and exercises it in a temporary home
- `bash scripts/audit.sh` checks dependencies for known security problems (needs network)

## Commands
| Command | What it does |
|---|---|
| `cclean scan [--json]` | Measures every cleanup category without deleting anything |
| `cclean big [PATH...] [--min-size SIZE] [--limit N] [--json]` | Lists files at or above a size threshold, largest first |
| `cclean --version` | Prints the version |
| `cclean --help` | Prints help |

`--json` works before or after the subcommand and prints one JSON document. `big` defaults to `%USERPROFILE%`, `--min-size 100M` and `--limit 50` (`--limit 0` means no limit). `SIZE` is bytes or an integer with `K`, `M` or `G` (for example `1G`).

Exit codes: `0` success, `1` failed, `2` wrong usage.

## Categories
`cclean scan` measures these roots from `LOCALAPPDATA` and `USERPROFILE`:

| Id | Kind | Path |
|---|---|---|
| `temp` | safe | `%LOCALAPPDATA%\Temp` (skips `Temp\claude` and `Temp\opencode`) |
| `crashdumps` | safe | `%LOCALAPPDATA%\CrashDumps` |
| `dxcache` | safe | `%LOCALAPPDATA%\NVIDIA\DXCache` |
| `npm-cache` | safe | `%LOCALAPPDATA%\npm-cache` |
| `agent-browser` | safe | `%USERPROFILE%\.agent-browser` |
| `huggingface` | ask | `%USERPROFILE%\.cache\huggingface` |
| `torch` | ask | `%USERPROFILE%\.cache\torch` |
| `cargo-target` | dev | every `target` dir under `%USERPROFILE%\projects` and `%USERPROFILE%\worktrees` |
| `node-modules` | dev | every `node_modules` dir under `%USERPROFILE%\projects` and `%USERPROFILE%\worktrees` |
| `pnpm-store` | dev | `%LOCALAPPDATA%\pnpm\store` |

`big` skips symlinks and junctions. `scan` counts them as 0 bytes and does not follow them. Missing roots count 0 bytes; unreadable folders are skipped and counted in `skipped_dirs`.

## Safety rules
- Never delete `~/vault`, `~/.ssh`, source files inside project folders, `~/Pictures`, `~/Documents`, `~/Desktop` content, the active local model and engine, or Windows system paths.
- `scan` and `big` are read-only: they never delete or change files and never need admin rights.
- Dry-run is the default for cleaning; later versions require `--apply` to delete.

## Status
This version has `scan` and `big` only. Cleaning (`clean`), model and app cleanup (`models`, `apps`) and the wizard follow in later loops.

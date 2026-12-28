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
| `cclean clean [CATEGORY...] [--apply] [--yes] [--json]` | Plans cleanup by default; deletes permanently only with `--apply` |
| `cclean --version` | Prints the version |
| `cclean --help` | Prints help |

`--json` works before or after the subcommand and prints one JSON document. `big` defaults to `%USERPROFILE%`, `--min-size 100M` and `--limit 50` (`--limit 0` means no limit). `SIZE` is bytes or an integer with `K`, `M` or `G` (for example `1G`).

`clean` with no category ids selects the five `safe` categories. Named ids may be any of the ten category ids, deduplicated and ordered by kind, bytes descending, then id. Unknown ids are a usage error. Dry-run is the default: without `--apply` nothing is deleted and no prompt is shown. With `--apply`, an interactive terminal asks `Delete these N categories (X)? [y/N] ` on stderr, default No; `--yes` skips the prompt, and `--json` or a non-interactive stdin never prompts. `--json` prints `applied`, `total_bytes`, `freed_bytes`, `failed` (`path`, `error`) and `categories` (`id`, `title`, `kind`, `bytes`, `freed_bytes`, `paths`); `freed_bytes` is `0` when not applied and re-measured after `--apply`.

Exit codes: `0` success (also dry-run and a declined prompt), `1` failed (missing environment or any deletion failure; `clean` still prints its report on stdout, including the `failed` list), `2` wrong usage.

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
- Never delete `~/vault`, `~/.ssh`, source files inside project folders, `~/Pictures`, `~/Documents`, `~/Desktop` content, the active local model and engine, or Windows system paths. Protected paths are refused in code and reported in `failed`, never traversed.
- `scan` and `big` are read-only: they never delete or change files. `clean` is a dry-run unless `--apply` is passed.
- `clean` deletes permanently (no Recycle Bin), never follows symlinks or junctions, and deletes per file so one blocked file is reported in `failed` and not counted as freed.
- `clean` keeps `Temp\claude` and `Temp\opencode`, keeps root folders (only their top-level children are deleted), and deletes nested `target`/`node_modules` dirs only under `projects`/`worktrees` roots.
- No command needs admin rights.

## Status
This version has `scan`, `big` and `clean`. Model and app cleanup (`models`, `apps`) and the wizard follow in later loops.

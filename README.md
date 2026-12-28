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
| `cclean models [--json]` | Lists model files with size, active state and launchers; never deletes |
| `cclean models delete [PATH...] [--apply] [--yes] [--repoint-to MODEL] [--json]` | Plans model deletion by default; deletes only with `--apply` |
| `cclean --version` | Prints the version |
| `cclean --help` | Prints help |

`--json` works before or after the subcommand and prints one JSON document. `big` defaults to `%USERPROFILE%`, `--min-size 100M` and `--limit 50` (`--limit 0` means no limit). `SIZE` is bytes or an integer with `K`, `M` or `G` (for example `1G`).

`clean` with no category ids selects the five `safe` categories. Named ids may be any of the ten category ids, deduplicated and ordered by kind, bytes descending, then id. Unknown ids are a usage error. Dry-run is the default: without `--apply` nothing is deleted and no prompt is shown. With `--apply`, an interactive terminal asks `Delete these N categories (X)? [y/N] ` on stderr, default No; `--yes` skips the prompt, and `--json` or a non-interactive stdin never prompts. `--json` prints `applied`, `total_bytes`, `freed_bytes`, `failed` (`path`, `error`) and `categories` (`id`, `title`, `kind`, `bytes`, `freed_bytes`, `paths`); `freed_bytes` is `0` when not applied and re-measured after `--apply`.

Exit codes: `0` success (also dry-run and a declined prompt), `1` failed (missing environment, any deletion failure or refusal; `clean` and `models delete` still print their report on stdout, including the `failed` list), `2` wrong usage.

## Models
`cclean models` lists model files under these roots from `USERPROFILE`: `ai`, `.ollama\models`, `.cache\basalt`, `.cache\huggingface` and `.cache\torch`. Model files are regular files ending (case-insensitive) in `.gguf`, `.ggml`, `.basalt`, `.safetensors`, `.bin`, `.pt`, `.pth`, `.ckpt`, `.onnx` or `.h5`, plus weight blobs directly under `.ollama\models\blobs\` (not `.partial`) and files under `.cache\huggingface\hub\blobs\` (not `.refs`, `.metadata` or `.lock`). `.exe` and `.dll` files are excluded. Launchers are regular `.bat`, `.cmd` and `.ps1` files under `%USERPROFILE%\ai` whose text contains a model's file name (case-insensitive on Windows). A model is `active` only when a running process command line has `--model PATH`, `--model=PATH`, `-m PATH` or `-m=PATH` that resolves to that model path (relative paths are resolved against the process cwd, matching is case-insensitive on Windows); names, docs, task scheduler and launcher files are never used. Missing roots contribute nothing, links are never followed, `.venv`, `.git` and `node_modules` are skipped, and unreadable folders are counted in `skipped_dirs`. Models sort by size descending, then path. The text table has columns Model, Size, Active and Launchers (`-` when none), plus a total footer. `models --json` prints `{"total_bytes":N,"skipped_dirs":N,"models":[{"path":"...","bytes":N,"active":bool,"launchers":["..."]}]}`.

`cclean models delete` is a dry-run unless `--apply` is passed. Explicit paths must match files from `cclean models`; an unknown path, directory or `.exe`/`.dll` file is a usage error (exit 2). With no paths on an interactive terminal and without `--json`, it lists the non-active models numbered and reads a comma- or space-separated selection; an empty selection cancels with `Nothing was deleted.` and exit 0, a bad number is a usage error. With no paths anywhere else it is a usage error. With `--apply`, an interactive terminal without `--yes` or `--json` prompts `Delete N models (X)? [y/N] ` on stderr (default No); a decline prints `Nothing was deleted.` and exits 0. `--yes` skips the prompt and is only for an explicit non-interactive request.

Active models are refused and never deleted. Directories, `.exe`/`.dll` files, engine files, links, protected paths and files outside the catalog are refused. When a deleted model is referenced by a launcher, the launcher is repointed to a kept model: `--repoint-to MODEL` names it (must be a discovered model that is not selected, else usage error exit 2); without it the single remaining discovered model is used, and with zero or several kept models each affected model fails with a message naming the launcher and suggesting `--repoint-to`, and is not deleted. Before editing, the exact original launcher bytes are saved once per launcher to `<launcher>.bak` (overwriting an older `.bak`); each quoted or whitespace-delimited token containing the deleted file name is repointed to the kept model's absolute path, preserving quoting, non-path prefix such as `--model=` or `MODEL=`, encoding and line endings byte for byte. Single quotes are treated as quotes only in `.ps1` launchers. A non-UTF-8 launcher or a failed backup/write skips that model's deletion and is reported in `failed`. `--apply` deletes per file, re-measures each target, counts only bytes that disappeared and lets sibling models continue. `models delete --json` prints `{"applied":bool,"total_bytes":N,"freed_bytes":N,"failed":[{"path":"...","error":"..."}],"models":[{"path":"...","bytes":N,"freed_bytes":N}],"launcher_updates":[{"launcher":"...","backup":"<launcher>.bak","from":"<deleted path>","to":"<kept path>"}]}`; `launcher_updates` are planned in dry-run and completed in apply, and `applied` is true only when `--apply` ran. Refusals and failures appear in `failed` and exit 1 with the report still on stdout.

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
| `cargo-target` | dev | every Cargo `target` dir under `%USERPROFILE%\projects` and `%USERPROFILE%\worktrees`: it sits next to a `Cargo.toml` or holds `CACHEDIR.TAG` or `.rustc_info.json` |
| `node-modules` | dev | every `node_modules` dir under `%USERPROFILE%\projects` and `%USERPROFILE%\worktrees` |
| `pnpm-store` | dev | `%LOCALAPPDATA%\pnpm\store` |

`big` skips symlinks and junctions. `scan` counts them as 0 bytes and does not follow them. Missing roots count 0 bytes; unreadable folders are skipped and counted in `skipped_dirs`.

## Safety rules
- Never delete `~/vault`, `~/.ssh`, source files inside project folders, `~/Pictures`, `~/Documents`, `~/Desktop` content, the active local model and engine, or Windows system paths. Protected paths are refused in code and reported in `failed`, never traversed.
- `scan`, `big` and `models` are read-only: they never delete or change files. `clean` and `models delete` are dry-runs unless `--apply` is passed.
- `clean` and `models delete --apply` delete permanently (no Recycle Bin), never follow symlinks or junctions, and delete per file so one blocked file is reported in `failed` and not counted as freed.
- `clean` keeps `Temp\claude` and `Temp\opencode`, keeps root folders (only their top-level children are deleted), and deletes nested `target`/`node_modules` dirs only under `projects`/`worktrees` roots.
- `models delete` refuses the active local model, engine folders, `.exe`/`.dll` files, directories, links and protected paths in code and reports them in `failed`. Repointing a launcher saves the original bytes to `<launcher>.bak` before editing; a launcher that cannot be backed up, read or written skips that model's deletion.
- No command needs admin rights.

## Status
This version has `scan`, `big`, `clean` and `models`. App cleanup (`apps`) and the wizard follow in later loops.

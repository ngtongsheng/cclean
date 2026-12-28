# Decisions
Newest last: `## YYYY-MM-DD · Title`, what was decided, `Why:`, and if useful `Rejected:` or `Replaced by:`.

## 2026-12-28 · Directory walk instead of NTFS MFT scan
Scanning uses a multithreaded directory walk with `jwalk`, not an NTFS master file table scan, and never elevates. `scan` measures category roots; `big` walks the given roots or `%USERPROFILE%`.

Why: works without admin rights, keeps the core OS-neutral and reuses one walk path for both commands.
Rejected: NTFS MFT scan (needs admin, Windows-only, more code).

## 2026-12-28 · Fixed category set with stable ids
`scan` measures ten categories with stable lowercase ids: `temp`, `crashdumps`, `dxcache`, `npm-cache`, `agent-browser` (kind `safe`); `huggingface`, `torch` (kind `ask`); `cargo-target`, `node-modules`, `pnpm-store` (kind `dev`). Paths resolve from `LOCALAPPDATA` and `USERPROFILE` through a `Roots` struct; `temp` skips its `claude` and `opencode` child dirs; dev categories find `target` and `node_modules` under `%USERPROFILE%\projects` and `%USERPROFILE%\worktrees`.

Why: stable contract for later clean, wizard and skill work; tests redirect roots by setting environment variables on a child process.
Rejected: renaming ids per command; reading known-folder APIs directly.

## 2026-12-28 · JSON contract and read-only scan semantics
With `--json` (accepted before, after or last) every command prints exactly one JSON document, including errors (`{"error":{"code":"...","message":"..."}}`). Exit codes: `0` success, `1` `failed`, `2` `usage`. `scan --json` returns `total_bytes`, `skipped_dirs` and `categories` (`id`, `title`, `kind`, `bytes`, `paths`); `big --json` returns `roots`, `min_bytes`, `total_matches` and `files` (`path`, `bytes`). Missing roots count 0 bytes and are listed with empty paths; unreadable directories are skipped and counted in `skipped_dirs`; symlinks and junctions count 0 bytes and are never followed. Both commands are read-only and never delete or elevate.

Why: agents parse JSON; one error shape and exit code set across all commands; a locked folder must not fail a whole scan.
Rejected: failing on unreadable folders; different fields per command; following links.

## 2026-12-28 · Clean CLI contract and confirmation
`cclean clean [CATEGORY...] [--apply] [--yes] [--json]`. No ids selects the five `safe` categories; named ids may be any of the ten stable ids, duplicates deduplicated and output ordered by kind, bytes descending, id. Unknown id is a usage error (exit 2) naming the id and valid ids. Dry-run is the default: without `--apply` no deletion and no prompt. With `--apply` an interactive terminal prompts on stderr `Delete these N categories (X)? [y/N] ` (default No, only `y`/`yes` proceeds; anything else exits 0 with `Nothing was deleted.`). `--yes` skips the prompt; non-TTY stdin and `--json` never prompt. No new dependency for prompting yet.

Why: safe default for a cleaner; ask-first and dev groups only when named; scripts stay non-interactive per `docs/cli-rules.md`.
Rejected: cleaning all categories by default; `--force` instead of `--apply`; prompting in dry-run or with `--json`; a prompt crate now.

## 2026-12-28 · Clean deletion rules and protected paths
Deletion is permanent (no Recycle Bin). For root categories `clean` deletes top-level children individually and keeps the root folder; `temp` never deletes or descends into `claude` and `opencode`. For nested categories it deletes only discovered `target`/`node_modules` dirs after confirming each is under a `projects`/`worktrees` search root, has the exact dir name and is not a link. Links and junctions are skipped, never followed. Deletion is per file, one failure is recorded and siblings continue, dirs are removed bottom-up, and after `--apply` the selected categories are re-scanned so a blocked delete is never counted as freed. `ProtectedPaths` is enforced in the library: `vault`, `.ssh`, `Pictures`, `Documents`, `Desktop` under the user profile, and `SystemRoot`, `%SystemDrive%\Windows.old`, `ProgramFiles`, `ProgramFiles(x86)` from the environment; any candidate equal to or inside a protected path is refused and reported in `failed`, never traversed.

Why: the hard safety rules are enforced in code and testable with temporary roots; locked files on Windows must not turn into silent success or a single blanket delete.
Rejected: docs-only safety rules; `remove_dir_all` on whole roots; deleting links or their targets; Recycle Bin.

## 2026-12-28 · Clean JSON and exit code contract
`clean --json` returns `applied`, `total_bytes`, `freed_bytes`, `failed` (`path`, `error`) and `categories` (`id`, `title`, `kind`, `bytes`, `freed_bytes`, `paths`). `bytes` is measured before cleaning; `freed_bytes` is `0` when not applied and actual re-measured freed bytes after `--apply`; `applied` is true only when `--apply` ran, even with some failed paths; `paths` are the targeted roots or dirs. Exit 0 for success, dry-run or a declined prompt; exit 1 for missing environment or any deletion failure (the report is still printed on stdout, with its `failed` list); exit 2 for usage errors with the standard error document.

Why: stable contract for the skill and wizard; failures stay visible without losing the freed report.
Rejected: exit 0 on partial failure; an error-only document that hides freed bytes.

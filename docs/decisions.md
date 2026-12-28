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

# Decisions
Newest last: `## YYYY-MM-DD · Title`, what was decided, `Why:`, and if useful `Rejected:` or `Replaced by:`.

## 2026-12-28 · Directory walk instead of NTFS MFT scan
Scanning uses a multithreaded directory walk with `jwalk`, not an NTFS master file table scan, and never elevates. `scan` measures category roots; `big` walks the given roots or `%USERPROFILE%`.

Why: works without admin rights, keeps the core OS-neutral and reuses one walk path for both commands.
Rejected: NTFS MFT scan (needs admin, Windows-only, more code).
Replaced by: 2026-12-29 · Scan reads sizes and times from the directory listing (for `check`; `big` keeps `jwalk`, and no scan elevates).
Replaced by: 2026-12-29 · `explore` lists folders and files, and `big` is gone (all about `big`).

## 2026-12-28 · Fixed category set with stable ids
`scan` measures ten categories with stable lowercase ids: `temp`, `crashdumps`, `dxcache`, `npm-cache`, `agent-browser` (kind `safe`); `huggingface`, `torch` (kind `ask`); `cargo-target`, `node-modules`, `pnpm-store` (kind `dev`). Paths resolve from `LOCALAPPDATA` and `USERPROFILE` through a `Roots` struct; `temp` skips its `claude` and `opencode` child dirs; dev categories find `target` and `node_modules` under `%USERPROFILE%\projects` and `%USERPROFILE%\worktrees`.

Why: stable contract for later clean, wizard and skill work; tests redirect roots by setting environment variables on a child process.
Rejected: renaming ids per command; reading known-folder APIs directly.
Replaced by: 2026-12-29 · One target list, approval per item.

## 2026-12-28 · JSON contract and read-only scan semantics
With `--json` (accepted before, after or last) every command prints exactly one JSON document, including errors (`{"error":{"code":"...","message":"..."}}`). Exit codes: `0` success, `1` `failed`, `2` `usage`. `scan --json` returns `total_bytes`, `skipped_dirs` and `categories` (`id`, `title`, `kind`, `bytes`, `paths`); `big --json` returns `roots`, `min_bytes`, `total_matches` and `files` (`path`, `bytes`). Missing roots count 0 bytes and are listed with empty paths; unreadable directories are skipped and counted in `skipped_dirs`; symlinks and junctions count 0 bytes and are never followed. Both commands are read-only and never delete or elevate.

Why: agents parse JSON; one error shape and exit code set across all commands; a locked folder must not fail a whole scan.
Rejected: failing on unreadable folders; different fields per command; following links.
Replaced by: 2026-12-29 · An action, then a target (commands and documents; the error document and exit codes `0` to `2` stand).

## 2026-12-28 · Clean CLI contract and confirmation
`cclean clean [CATEGORY...] [--apply] [--yes] [--json]`. No ids selects the five `safe` categories; named ids may be any of the ten stable ids, duplicates deduplicated and output ordered by kind, bytes descending, id. Unknown id is a usage error (exit 2) naming the id and valid ids. Dry-run is the default: without `--apply` no deletion and no prompt. With `--apply` an interactive terminal prompts on stderr `Delete these N categories (X)? [y/N] ` (default No, only `y`/`yes` proceeds; anything else exits 0 with `Nothing was deleted.`). `--yes` skips the prompt; non-TTY stdin and `--json` never prompt. No new dependency for prompting yet.

Why: safe default for a cleaner; ask-first and dev groups only when named; scripts stay non-interactive per `docs/cli-rules.md`.
Rejected: cleaning all categories by default; `--force` instead of `--apply`; prompting in dry-run or with `--json`; a prompt crate now.
Replaced by: 2026-12-29 · An action, then a target.

## 2026-12-28 · Clean deletion rules and protected paths
Deletion is permanent (no Recycle Bin). For root categories `clean` deletes top-level children individually and keeps the root folder; `temp` never deletes or descends into `claude` and `opencode`. For nested categories it deletes only discovered `target`/`node_modules` dirs after confirming each is under a `projects`/`worktrees` search root, has the exact dir name and is not a link. Links and junctions are skipped, never followed. Deletion is per file, one failure is recorded and siblings continue, dirs are removed bottom-up, and after `--apply` the selected categories are re-scanned so a blocked delete is never counted as freed. `ProtectedPaths` is enforced in the library: `vault`, `.ssh`, `Pictures`, `Documents`, `Desktop` under the user profile, and `SystemRoot`, `%SystemDrive%\Windows.old`, `ProgramFiles`, `ProgramFiles(x86)` from the environment; any candidate equal to or inside a protected path is refused and reported in `failed`, never traversed.

Why: the hard safety rules are enforced in code and testable with temporary roots; locked files on Windows must not turn into silent success or a single blanket delete.
Rejected: docs-only safety rules; `remove_dir_all` on whole roots; deleting links or their targets; Recycle Bin.
Replaced by: 2026-12-29 · A saved plan is what gets deleted (what is deleted and when; the protected paths stand).

## 2026-12-28 · Clean JSON and exit code contract
`clean --json` returns `applied`, `total_bytes`, `freed_bytes`, `failed` (`path`, `error`) and `categories` (`id`, `title`, `kind`, `bytes`, `freed_bytes`, `paths`). `bytes` is measured before cleaning; `freed_bytes` is `0` when not applied and actual re-measured freed bytes after `--apply`; `applied` is true only when `--apply` ran, even with some failed paths; `paths` are the targeted roots or dirs. Exit 0 for success, dry-run or a declined prompt; exit 1 for missing environment or any deletion failure (the report is still printed on stdout, with its `failed` list); exit 2 for usage errors with the standard error document.

Why: stable contract for the skill and wizard; failures stay visible without losing the freed report.
Rejected: exit 0 on partial failure; an error-only document that hides freed bytes.
Replaced by: 2026-12-29 · An action, then a target.

## 2026-12-28 · Model inventory, launchers and active detection
`cclean models` walks five roots from `USERPROFILE`: `ai`, `.ollama\models`, `.cache\basalt`, `.cache\huggingface` and `.cache\torch`. Model files are regular files ending (case-insensitive) in `.gguf`, `.ggml`, `.basalt`, `.safetensors`, `.bin`, `.pt`, `.pth`, `.ckpt`, `.onnx` or `.h5`, plus weight blobs directly under `.ollama\models\blobs\` (not `.partial`) and files under `.cache\huggingface\hub\blobs\` (not `.refs`, `.metadata` or `.lock`); `.exe`/`.dll`, links and `.venv`/`.git`/`node_modules` are excluded, unreadable dirs are counted in `skipped_dirs`, and models sort by bytes descending then path. Launchers are `.bat`, `.cmd` and `.ps1` files under `%USERPROFILE%\ai` whose text contains a model file name (case-insensitive on Windows). Active detection reads running process command lines and cwds with `sysinfo`, parses `--model PATH`, `--model=PATH`, `-m PATH` and `-m=PATH`, normalizes relative paths against the process cwd, and matches case-insensitively on Windows; names, docs, task scheduler and launcher files are never used. `models --json` returns `total_bytes`, `skipped_dirs` and `models` (`path`, `bytes`, `active`, `launchers`).

Why: local AI model folders hold most of the space this tool targets; tests redirect `USERPROFILE` to a temporary home; active means loaded in a live server.
Rejected: inferring the active model from names or docs; scanning the whole profile for launchers; following links; treating every cache file as a model.
Replaced by: 2026-12-29 · Models are a clean target (the command; roots, launchers and active detection stand).

## 2026-12-28 · Guarded model delete and launcher repoint
`cclean models delete [PATH...] [--apply] [--yes] [--repoint-to MODEL] [--json]` plans deletion by default and deletes only with `--apply`. Paths must match discovered model files; an unknown path, directory or `.exe`/`.dll` file is a usage error (exit 2). With no paths on a TTY without `--json`, numbered non-active models are shown and a comma- or space-separated selection is read (empty cancels with `Nothing was deleted.` and exit 0; bad number is usage error); otherwise missing paths is a usage error. `--apply` prompts `Delete N models (X)? [y/N] ` on stderr only when stdin is a TTY and neither `--json` nor `--yes` is set; a decline prints `Nothing was deleted.` and exits 0. Active models, protected paths, links, non-files and engine files are refused in `failed`, never deleted. A model referenced by a launcher is repointed to `--repoint-to` (must be a discovered non-selected model, else exit 2) or to the unique remaining discovered model; zero or several kept models fail that model with a message naming the launcher and suggesting `--repoint-to`, and it is not deleted. The exact pre-edit launcher bytes are written once per launcher per delete call to `<launcher>.bak` (overwriting an older backup), then each quoted or whitespace-delimited token containing the deleted file name is repointed to the kept model's absolute path, preserving quoting (single quotes only in `.ps1`), non-path prefix such as `--model=` or `MODEL=`, encoding and line endings; non-UTF-8 launchers or backup/write failures skip that model's deletion. Active state is refreshed immediately before apply so a model that became active while waiting for input is refused. Deletion is per file with `remove_file`, re-measures each target, counts only bytes that disappeared, and reports failures without stopping siblings. Delete JSON returns `applied`, `total_bytes`, `freed_bytes`, `failed` (`path`, `error`), `models` (`path`, `bytes`, `freed_bytes`) and `launcher_updates` (`launcher`, `backup`, `from`, `to`); `launcher_updates` are planned in dry-run and completed in apply, and `applied` is true only when `--apply` ran. Any refusal or failure keeps the report on stdout and exits 1; missing environment exits 1; success 0.

Why: mirrors the `clean` contract and the hard safety rules in code; launchers must stay working after a model is removed; `.bat` CRLF content and old backups stay recoverable.
Rejected: deleting all models by default; guessing an active model or a kept model; overwriting launchers without backup; replacing only the file name; whole-directory removal.
Replaced by: 2026-12-29 · Models are a clean target (the command; the guards and the launcher repoint stand).

## 2026-12-29 · A target dir needs proof that Cargo made it
`cargo-target` takes a `target` dir only when its parent has a `Cargo.toml` or the dir holds `CACHEDIR.TAG` or `.rustc_info.json`. Other `target` dirs are walked like any folder.

Why: the name alone matched Python source (`cdp_use/cdp/target`), which `--apply` would have deleted.
Rejected: skipping only `.venv` and `site-packages`; requiring `CACHEDIR.TAG`, which many real build dirs here lack.

## 2026-12-29 · One target list, approval per item
Everything cclean knows is a target in one list, with `id`, `group`, `title`, `why`, `effect`, `undo` and `admin`. Each item found for a target is `free` or `ask`. Caches are free. `huggingface` and `torch` always ask. `cargo-target` and `node-modules` are free when their newest file is 7 or more days old; an unknown age or a date in the future asks.

Why: one old and one fresh build folder of the same target need different answers.
Rejected: approval per target.

## 2026-12-29 · Scan reads sizes and times from the directory listing
The scan has its own walk (`src/scan/walk.rs`) that takes size and modification time from the directory listing and reads the project folders once for all nested targets. An item with a folder that could not be read, or without any file, has an unknown age and needs the owner's yes.

Why: a full scan on the owner's PC went from 11.7 s to 0.8 s with the same bytes for every target. `jwalk` drops the metadata of the listing, so it needs one more call per file. Windows updates the listing of a file that is still open for writing only later, so its time can be too old there; anything that deletes by age has to expect that.

Rejected: `jwalk` with a metadata call per file; a direct `rayon` dependency, because `jwalk` already exports it.
Replaced by: 2026-12-29 · Models are found with the walk of cclean, jwalk is gone (only the rejection of `rayon`).

## 2026-12-29 · A saved plan is what gets deleted
`apply` runs a saved plan once, within 24 hours. It scans again and acts only on planned paths that still qualify. In a cache folder it decides per file: a file created after the plan stays without a word, one changed after it is `skipped`, the rest goes. A build folder goes as a whole or not at all: a newer file, a changed folder or a file in use leaves all of it. `freed_bytes` adds up the files that are gone after their delete. A run is saved before the first change and after each item. A lock file held by the process tells a running run from an interrupted one.

Why: what the owner agreed to is what is deleted. All of Temp is one item and changes all the time, so an answer per item would never clean it. Half a build folder is of no use.
Rejected: trusting the paths and approvals in the plan file; a process id as sign of life, because Windows gives numbers out again; a second scan for `freed_bytes`, which counts new files against the clean.

## 2026-12-29 · Models are a clean target
`ai-models` replaces `cclean models`. Every item is `ask` and is named with `--item`, or picked by a person in a terminal. A plan keeps `--repoint-to`. Apply looks up what is active right before it deletes, also for the files of `huggingface` and `torch`. A model inside those caches counts in their size, not twice.

Why: one way to delete, with one confirmation and one run record.
Rejected: keeping the command beside the target.

## 2026-12-29 · An action, then a target
The commands are `check`, `list`, `run`, `clean [target...]`, `plan`, `apply`, `history` and `big`. The old scan and models commands and the flags that applied or confirmed a clean are gone, with no aliases. Exit 3, code `needs-yes`, means a person has to say yes and nothing was changed. The JSON documents are in `docs/contract.md`.

Why: one grammar for agents and people, and later actions fit it.
Rejected: keeping the old names; a flag that makes each command delete.
Replaced by: 2026-12-29 · A question is a plan that waits (only exit 3; the grammar stands, with `answer` added).
Replaced by: 2026-12-29 · `explore` lists folders and files, and `big` is gone (`big`).

## 2026-12-29 · Without a person only free items are done
With `--json` or without a terminal, `run`, `clean` and `apply` do free items at once, and do nothing at all when one item needs a yes. A plan can hold ask items. In a terminal one `[y/N]` covers both kinds. A yes window comes later. This guards against mistakes, not against a hostile program of the same user.

Why: unattended automations must work, and risky changes stay closed.
Rejected: letting agents through until there is a window; a dry run by default for every caller.
Replaced by: 2026-12-29 · An ask item waits instead of refusing the call.

## 2026-12-29 · A file in use in a free item is not a failure
In a free item a file that Windows will not let go (errors 5 and 32) is `skipped` and the run is `done`, exit 0. Any `failed` item gives exit 1 with the run report on stdout.

Why: Temp always holds open files, and a nightly clean must not fail on them.
Rejected: exit 1 for every locked file.

## 2026-12-29 · Unknown use of a model refuses the delete
When the list of running processes cannot be read, `active` is null and no model, `huggingface` or `torch` is deleted. A single process whose command line cannot be read refuses nothing. A launcher names a model by its whole file name, and a failed delete gives the launchers their old bytes again.

Why: a delete cannot be undone, and system processes always hide their command lines.
Rejected: treating an unread list as no model in use; refusing all deletes for one unread process.

## 2026-12-29 · A question is a plan that waits
A question has no record or number of its own: `answer p3` and `history p3` are about plan `p3`. Its state (`waiting`, `yes`, `no`, `expired`) is worked out from the plan.

Why: no second record can then disagree with the plan.
Rejected: numbered questions beside plans.

## 2026-12-29 · A yes is for the exact plan that was shown
`plan_hash` is the SHA-256 of a plan without the fields that change later (`used_by`, `declined`). `apply` refuses a plan with another hash than the yes was for.

Why: a plan file can be changed between the question and the answer.
Rejected: trusting the plan id.

## 2026-12-29 · The yes window is cclean in a console of its own
The hidden command `ask <plan>` shows the plan, takes the whole word `yes` or `no`, drops what is typed in the first second, applies after a yes, shows the result and closes. Closing is no answer. One window at a time. It guards against mistakes, not against a hostile program of the same user.

Why: cclean has no background program that could apply later.
Rejected: a background program; many windows.

## 2026-12-29 · The window needs a one-time ticket
16 random bytes, given to the window in `CCLEAN_TICKET`, never on a command line or in a log. Only its SHA-256 is saved, in `state/tickets/p<N>.json`.

Why: an agent that runs `ask` by mistake must not be able to answer, and a write to the plan file by the asker could undo `used_by`.
Rejected: the ticket in the plan file.

## 2026-12-29 · Windows are started through PowerShell Start-Process
The window and the elevated copy are started by Windows PowerShell from System32, with values passed in environment variables, never pasted into the script.

Why: a child that Rust starts inherits the output pipe of the caller, so an agent would hang until the window closes; `unsafe` is forbidden, so no direct Windows call.
Rejected: `Command::spawn` with a new console; FFI.

## 2026-12-29 · An ask item waits instead of refusing the call
With `--json` or without a terminal, `clean <target...>` does its free items at once and puts the ask items in a plan that waits; `run`, and `clean` without a target, take only free items and never ask. `apply` of a plan with an ask item waits as a whole. Exit 3 when something waits, but 1 when an item that ran failed.

Why: unattended automations must work, and half of a saved plan must not run.
Rejected: doing the free half of a saved plan.

## 2026-12-29 · `asked` is an answer, not an error
`{"plan","state":"waiting","items","window"}`, where `window` is `opened`, `busy` or `none`. The `needs-yes` error document is gone.

Why: an agent must know what to tell the owner.
Rejected: an error document for a normal case.

## 2026-12-29 · A test home must hold everything
A test home is `CCLEAN_HOME` with the user profile, `LOCALAPPDATA` and `APPDATA` existing inside it and no real Windows profile in it. Only there are stand-ins read. With `CCLEAN_HOME` set otherwise there is no window, stand-in or elevation.

Why: `CCLEAN_HOME` alone moves only the state, so an agent could otherwise answer yes for real folders.
Rejected: trusting `CCLEAN_HOME` alone; a public `--yes` flag.

## 2026-12-29 · The elevated copy takes only compiled ids
It gets a plan hash, a port, a one-time number and target ids, goes on only when a run of that plan is going on with exactly these admin targets, takes paths, commands and keys from compiled code and writes to no folder of the user.

Why: plan files are writable by any program of the user, and an admin program that writes to a user folder can be led elsewhere by a link.
Rejected: a result file; the plan in the arguments.

## 2026-12-29 · One admin prompt for a plan
All admin items of a plan run after the other items in one elevated call. A declined prompt makes them `failed`. Admin targets always ask.

Why: one prompt is enough for one yes.
Rejected: one prompt per item.

## 2026-12-29 · A hidden admin-test target
`admin-test` opens `HKLM\SOFTWARE` for writing, writes nothing and closes it. Only `clean` and `plan clean` take it by name.

Why: no real admin target exists yet, and the owner needs something harmless to try the prompt.
Rejected: testing first with a real delete.

## 2026-12-29 · Browser caches come from a fixed list
Fixed browsers (Chrome, Edge, Brave, Vivaldi, Chromium, Firefox, Zen) and fixed folder names, one item per folder. Website storage, `Network` and the rest of a profile are never touched.

Why: cookies, history and passwords must stay, and a site can keep offline work in its storage.
Rejected: every folder with "cache" in its name.

## 2026-12-29 · Only the default cache places count
`UV_CACHE_DIR`, `PIP_CACHE_DIR` and `CARGO_HOME` are not read.

Why: such a variable could point the delete at any folder.
Rejected: following the variables.

## 2026-12-29 · The uv and Cargo caches wait for their tool
Each is skipped as a whole while its tool runs or a program runs from inside it. What proves a part complete is deleted first; `archive-v*` of uv stays whole when anything else stayed.

Why: `uvx` programs run from the cache, builds run at any time, and Cargo trusts a crate folder with `.cargo-ok` even when files are missing.
Rejected: deleting per file as in Temp.

## 2026-12-29 · `dist` and `build` need proof from git
A build tool next to the folder, git says ignored, git tracks nothing inside, and no repository in it. `.venv` needs `pyvenv.cfg` and a dependency file next to it, `.next` a `package.json`.

Why: a folder with source files must never be taken for build output.
Rejected: a `package.json` next to it as the only proof.

## 2026-12-29 · What an old installer is
A file directly in Downloads, 30 or more days old by the later of its created and changed time: an install package, or an `.exe` with `setup` or `install` in its name, but not `uninstall`. Deleted for good.

Why: these are the files that are safe to call installers, an uninstaller removes something instead, and the Recycle Bin would free nothing.
Rejected: every `.exe`; `.zip` and `.iso`; subfolders.

## 2026-12-29 · `--item` narrows old installers
Without it all old installers are taken.

Why: they are the owner's own files, and one yes covers a whole plan.
Rejected: all or nothing.

## 2026-12-29 · The Recycle Bin is one item
Emptied through the `trash` crate, and only of what was put in before the plan.

Why: the yes was for what was shown.
Rejected: deleting files in `$Recycle.Bin` directly.

## 2026-12-29 · The update cache job stops no service
It empties `SoftwareDistribution\Download`, leaves files in use and files newer than the plan (a plan time that is missing or in the future deletes nothing) and refuses while Windows waits for a restart. The elevated copy protects nothing inside that one folder, which it finds itself.

Why: the files may be needed for a pending update, and Windows services stay alone.
Rejected: stopping `wuauserv`.

## 2026-12-29 · `admin-test` stays for now
It goes once the owner test of an admin item has passed.

Why: that test still uses it, and no real admin delete is proven before it.
Rejected: removing it with the first real admin target.

## 2026-12-29 · What a leftover is
A folder directly in one of five known places whose whole name is a name of an app that cclean removed, and that no installed app claims. Each one is named with `--item`, and the proof is made again right before the delete. The run remembers whether a removed app was entertainment, so that `check` does not name what it left.

Why: such a folder can hold settings and work, and a name alone proves little while another version or a program of the same maker is installed.
Rejected: publisher folders; apps that were removed without cclean; a match on part of a name.

## 2026-12-29 · Uninstallers run as a normal program
An app is started like any program, also an admin app: its own uninstaller brings up the admin prompt. The elevated copy of cclean never runs one.

Why: the command comes from a registry entry, and a copy with admin rights must take nothing from there.

## 2026-12-29 · Apps are removed by name
`apps`, `apps remove <app>...` and `plan apps remove <app>...`. `<app>` is the whole display name or an id (`user/`, `pc/`, `pc32/` and the key). A name of two apps is an error that names the ids. No partial names, no `clean apps`.

Why: a removal cannot be undone, so nothing may be picked for the user.

## 2026-12-29 · What `apps` does not list
Entries without a name or uninstaller, system components, those marked not removable, updates, drivers, runtimes and redistributables. They cannot be removed with cclean.

Why: other programs depend on them.

## 2026-12-29 · Entertainment apps are not offered
A list compiled into cclean (store keys and links, store folders, publishers, names). `apps` gives only their number; only the exact name or id takes one.

Why: an agent cannot suggest what it was not told.

## 2026-12-29 · Which uninstall command runs
The quiet text, else the normal one. MSI becomes `msiexec /X{code} /passive /norestart`, a winget entry runs winget with the key as product code. A program path that is not clear is refused.

Why: the text is free text of the registry.

## 2026-12-29 · An app is removed when its entry is gone
Whatever the exit code says. cclean looks 2 minutes after the end, stops waiting after 30 minutes and ends nothing.

Why: exit codes of uninstallers are unreliable, and ending one can leave half an app.

## 2026-12-29 · Leftovers need a saved run
The run names each app before its uninstaller starts. Leftovers are only of those apps once their entry is gone.

Why: without that record there is no proof whose a folder was.

## 2026-12-29 · Shared folders are never leftovers
On top of "What a leftover is": folders shared by many programs and the folders of command-line tools are never taken, also when the name fits.

Why: `Python 3.11` must not take the folder of 3.14, nor the app Claude the folder of Claude Code.

## 2026-12-29 · Entertainment leftovers are not shown
Each leftover needs its own `--item`. Those of an entertainment app are not in `check`; the exact path takes them.

Why: same rule as for the apps.

## 2026-12-29 · Autostart leftovers are removed with a copy
Run values, Startup folder files and scheduled tasks whose program lay in the removed app folder and is gone. The run saves the old value, file or task XML.

Why: they start nothing any more, and the copy allows a restore by hand.

## 2026-12-29 · Tests use their own registry key
A test home reads apps from `HKCU\Software\cclean-test\<hash of the home>` and starts no uninstaller, `msiexec`, `winget`, `schtasks` or PowerShell: stand-ins say what would have happened. A moved state folder has no apps.

Why: a test must never remove a real program.

## 2026-12-29 · What else speaks against a leftover
On top of "What a leftover is": the publisher of an installed app claims the folder of its name, an app counts only when its run item is `done` or it has none, and the folders of AI tools count as tool folders.

Why: a maker's folder is shared by its apps, a declined or failed removal removed nothing, and models and settings outlive an app of the same name.

## 2026-12-29 · Each debloat item is a target
Each item has its own id in a group `debloat`. `debloat` alone lists and changes nothing; `debloat <id>...` takes ids only; `check`, `clean` and `run` never take one.

Why: all of them ask, and the elevated copy accepts only compiled ids.

Rejected: One target `debloat` with `--item`.

## 2026-12-29 · A setting is a compiled list of registry values
Key, name, off value, the values that count as off and, for admin ones, the old values that may be put back. An item that is off gives no change.

Why: a stricter value than ours, such as `AllowTelemetry` 0, must not be raised.

## 2026-12-29 · Admin settings are policy values only
The normal cclean writes user settings. The elevated copy writes `HKLM\SOFTWARE\Policies` and `HKCU\Software\Policies` from compiled keys and values.

Why: only admins can change those keys; a key the user can write could be a link that leads an admin program elsewhere.

## 2026-12-29 · Old values are saved before the first write
The plan holds `from` and `to`; a value that is no longer `from` skips the item; `done` needs a read after the write.

Why: a crash in the middle can still be undone.

## 2026-12-29 · Undo is a plan and a run of its own
`undo_of` is inside the plan hash, it always asks, and a value goes back only while it still is what cclean wrote. The undo of an undo is a usage error.

Why: a later change of the owner must not be overwritten.

Rejected: Undo without a yes.

## 2026-12-29 · Undo trusts only the old value from the run file
Keys and names are compiled in. The elevated copy restores only values on the compiled list; an admin setting with another current value is not turned off.

Why: any program of the user can write the run file.

Rejected: A second store in `HKLM`.

## 2026-12-29 · Store apps go for this user only
`Remove-AppxPackage` by exact package family name; undo installs with `winget --source msstore`, which accepts the Store agreements. App data is gone, and the question says both.

Why: the registry list of packages also holds old versions.

Rejected: Removing for all users and from the Windows image.

## 2026-12-29 · Apps the Store no longer offers are listed
Cortana, Maps, People and Mixed Reality Portal, with `undo` false.

Why: undo exists only where the app is still offered.

## 2026-12-29 · What is never on the debloat list
The Store, Defender, Windows Update, codecs, drivers, runtimes, App Installer, Terminal, Notepad, Photos, Camera, language packs, Edge, entertainment, and apps that hold the owner's work only on this PC.

Why: removing a package deletes its local data.

Rejected: Offering them with a warning.

## 2026-12-29 · What tracking means
Diagnostic data to the required minimum, tailored experiences, advertising id, app launch tracking, feedback questions, typing and inking data. No service or scheduled task, no widgets.

Why: these are settings that can be set and set back.

Rejected: Turning off DiagTrack.

## 2026-12-29 · No restart of Explorer or the PC
An item that shows only after signing in again says so.

Why: a restart of Explorer closes the owner's folders.

## 2026-12-29 · Undo also puts back autostart entries
Those that `leftovers` removed, each only when nothing with its name is there.

Why: the run saved them for this.

## 2026-12-29 · Debloat in a test home
Settings live below the test key, Store apps are a stand-in file. With a moved state folder there are no debloat items and no undo.

Why: tests never touch real settings.

## 2026-12-29 · Where startup entries come from
`Run` of the user and of the PC (64 and 32 bit), both Startup folders, scheduled tasks with a logon trigger and startup tasks of Store apps. Tasks below `\Microsoft\` and PC entries whose program lies in the Windows folder are only counted.

Why: Defender, drivers and tasks of Windows stay out; the count keeps the list honest.

Rejected: Listing all of them.

## 2026-12-29 · Off and on use the switches of Windows
The `StartupApproved` value, `State` of a Store app, `schtasks /Change`. Nothing is deleted. A state set by policy is shown and not changed.

Why: Task Manager and Settings show the same state.

Rejected: Deleting `Run` values.

## 2026-12-29 · Two startup targets
`startup` for entries of the user, written by the normal cclean; `startup-pc` with admin rights for entries of the PC and all tasks.

Why: A user may write `StartupApproved` in `HKCU`, not in `HKLM`, and can only read tasks, also their own.

Rejected: One target; trying without rights first.

## 2026-12-29 · The elevated copy finds startup entries itself
It gets `startup-pc` and the plan hash, lists the entries and picks those whose digest (source, name, command) is in the agreed plan. From the plan it takes only digest and on or off.

Why: The worst a wrong plan can do is flip the switch of an entry an admin made.

Rejected: Handing over the task name; leaving tasks out.

## 2026-12-29 · Startup entries are named whole
The whole name in any case or the id. Two with one name is a usage error with the ids. An entry already as wanted gives no change.

Why: The same as `apps`.

Rejected: Parts of names.

## 2026-12-29 · Undo of startup flips the switch back
Only while it still is what cclean set. The run saves target, id, digest, old and new state before the change.

Why: Only the state matters, so no old bytes are needed.

Rejected: Restoring raw bytes.

## 2026-12-29 · What `optimise` takes
`flush-dns` and `icon-cache` are free; `trim`, `component-cleanup` and `system-files` need admin rights and a yes. Without an id it does the free two. `run`, `clean` and `check` take none.

Why: No target means the free items; safe caches are free, admin asks.

Rejected: Bare `optimise` as a list.

## 2026-12-29 · The icon cache is deleted while Explorer runs
Only `iconcache_*.db`, `thumbcache_*.db` and `IconCache.db`, whatever their age. Explorer is not restarted.

Why: All of them can be opened for delete while Explorer runs.

Rejected: Ending Explorer.

## 2026-12-29 · The three repairs
`defrag <drive of Windows> /L`, DISM `/StartComponentCleanup` without `/ResetBase`, `sfc /scannow`. The last two refuse while Windows waits for a restart. cclean waits 60 minutes and never ends them.

Why: `/ResetBase` would block removing installed updates.

Rejected: All drives; `/ResetBase`; `/RestoreHealth`.

## 2026-12-29 · The power plan is only shown
`status` shows it; no command changes it.

Why: Showing was asked for, changing was not.

Rejected: A target for it.

## 2026-12-29 · Memory is grouped by program file
The size is the sum of the working sets. Never closable: programs of the Windows folder or with unknown path, the AI model server, cclean's own parents and a fixed list of terminals and coding agents.

Why: The yes window has other parents than the caller, so the caller is judged when the plan is made and the fixed list again at apply.

Rejected: Judging by parents only.

## 2026-12-29 · A close is asked, never forced
`taskkill` without `/F`, then up to 30 s. A program that still runs is `failed`. WSL is one row, closed with `wsl --shutdown`, and the question says that Docker and all Linux programs stop.

Why: Never force; exit codes of `taskkill` prove nothing.

Rejected: Ending processes.

## 2026-12-29 · Freed memory is its own number
`freed_memory_bytes` of the run item, never part of `freed_bytes`.

Why: `freed_bytes` promises disk space.

Rejected: One number for both.

## 2026-12-29 · What `status` reports
It changes nothing, exits 0 also with findings and gives null for a part it could not read. Findings: a drive under 10 % free, a disk that is not healthy, a restart pending, 1 GiB or more free to clean, under 10 % memory free, more than 10 startup entries on. Those a command helps with name it.

Why: The limits are defaults.

Rejected: Exit 1 with findings.

## 2026-12-29 · Test homes for startup, repairs, memory and status
Keys of the PC lie below the test key; tasks, processes, disks, restart and started programs are stand-in files. With a moved state folder nothing of this is listed or changed, and `status` leaves startup out.

Why: Tests never touch the real PC.

Rejected: Real processes in tests.

## 2026-12-29 · Without a command a person gets the app
The app opens when no command is given, stdin and stdout are terminals and `--json` is absent. Otherwise the help on stderr with exit 2, and `--json` alone is a usage error.

Why: Callers already know exit 2.

Rejected: Exit 0 for the help.

## 2026-12-29 · The app is part of the program
`src/tui/` uses the library for work and `src/cli/` for items and texts. It never starts cclean and has no rules of its own about what may be changed.

Why: One place for rules and words.

Rejected: A second set of texts; the app in the library.

## 2026-12-29 · Only ratatui is added
crossterm comes as `ratatui::crossterm`.

Why: The two versions cannot drift apart.

Rejected: A direct `crossterm` line.

## 2026-12-29 · The menu of the app
Clean, Apps, Debloat, Optimise, Startup, Memory, Status, History, with the free space of the drive of the user. Explore is not shown before it exists.

Why: Every action is in the app.

Rejected: A greyed out Explore.
Replaced by: 2026-12-29 · The Explore screen (Explore is the second row).

## 2026-12-29 · The keys of the app
Arrows, paging, Home, End, Space tick, Right open, Left or Esc back, Enter review, `?` why, `q` quit from the menu, Ctrl+C quit anywhere but during work. The last line names the keys that work now. No mouse.

Why: The app is for the keyboard.

Rejected: Mouse; a letter for every screen.

## 2026-12-29 · What is ticked at the start
Only the free items of Clean and Optimise, what the command without a name would take.

Why: Approval belongs to the item.

Rejected: Nothing ticked; ticking `ask` items.

## 2026-12-29 · Only `y` is a yes in the app
Enter leads to the review; `y` there does it, other keys but scrolling go back, and keys pressed before the review was drawn are dropped. It is the yes of a person for the plan as shown.

Why: A double Enter must not change anything.

Rejected: Enter as yes; typing `yes`.

## 2026-12-29 · The app works in threads
Reading and changing run in threads of their own, one change at a time. Leaving a screen drops its reading. The app cannot be left during a change.

Why: The keys always answer; a cut run would be `interrupted`.

Rejected: Blocking calls; cancelling a run.

## 2026-12-29 · A row of Clean has one approval
A row is a target with one kind of approval, in the blocks of `check`. Right opens its items. Models and leftovers are only ticked one by one.

Why: The same picture as `check`.

Rejected: One row per target with mixed approval.

## 2026-12-29 · A smallest window
Below 60 columns or 15 rows the app only asks for a larger window.

Why: No text is cut silently.

Rejected: Cutting text.

## 2026-12-29 · Colour in the app
Only where the commands allow it, with the 16 colours of the terminal. A state is also a word.

Why: `NO_COLOR` and light themes keep working.

Rejected: An own palette.

## 2026-12-29 · How the app is tested
Tests draw on `TestBackend` and press keys through the function of the real loop. A real terminal is tried in a test home only.

Why: Tests never touch the real PC.

Rejected: A pseudo terminal crate.

## 2026-12-29 · Agents do not use the app
The skill and the contract say that agents use the commands and never open or steer the app.

Why: Only a person says yes.

Rejected: Agents steering the app.

## 2026-12-29 · Models are found with the walk of cclean, jwalk is gone
`ai-models`, its launchers and `explore --files` use the walk in `src/scan/walk.rs`; `rayon` is a direct dependency.
Why: `jwalk` gave up on a folder when the shared pool stayed busy for more than 1 s, so `check` listed 26 of 41 models.
Rejected: keeping `jwalk` with a longer busy timeout.

## 2026-12-29 · `explore` lists folders and files, and `big` is gone
`explore [folder]` lists what is directly in one folder (default the user profile), `--files` the biggest files at any depth from 100M on; both show 50 by default and change nothing. `explore delete <path>...` and its `plan` form move named things to the Recycle Bin. A folder called `delete` is listed as `.\delete`. `big` is removed, with no alias.

Why: One command for what fills the disk; `--files` keeps what `big` did.

Rejected: Several folders in one call; both lists in one document; `clean --item`; keeping `big` as an alias.

## 2026-12-29 · One walk gives the size of every folder
The walk of `src/scan/walk.rs` sizes all folders below the start once. Sizes are file lengths from the directory listing, links count 0 and are not followed, unreadable folders are counted. The app keeps the folder sizes and reads the files of a folder when it is opened.

Why: It takes under a second where `jwalk` took over ten, and walking through folders in the app is then instant.

Rejected: `jwalk`; size on disk; reading the MFT; a new walk for each folder; every file in memory.

## 2026-12-29 · `explore delete` asks and goes to the Recycle Bin
The target `explore` in its own group always asks, has effect `changes`, no undo and no admin; `run`, `check` and `clean` never take it.

Why: A person chose the file, and Windows can restore it.

Rejected: Free items; admin deletes; a permanent delete.

## 2026-12-29 · What `explore delete` refuses
Protected paths, cclean itself, installed apps, AI models, project and worktree folders, git repositories, programs below `ai`, links, whole user folders and other profiles. The list is in `docs/contract.md`. Each refusal names the command that fits.

Why: A named path is one typing mistake away from something that must stay. Source files cannot be told from other files, so project folders are refused as a whole.

Rejected: A list of source file types; asking twice.

## 2026-12-29 · The bin must be proven to take it
Before the yes and again before the move: fixed local drive, bin on, size below its limit, no path too long. Any doubt refuses, and there is no permanent delete instead.

Why: Windows deletes for good what the bin cannot take.

Rejected: Trusting the shell; a permanent delete with a warning.

## 2026-12-29 · An item moves whole or not at all
Changed after the plan, in use or with a running program: nothing of it moves. Afterwards cclean looks in the bin; gone but not there is `failed`.

Why: A blocked or lost delete is never reported as success.

Rejected: Moving a part of a folder.

## 2026-12-29 · Recycled bytes are their own number
`recycled_bytes` of the run item, never part of `freed_bytes`; the texts name `cclean clean recycle-bin`. `undo` of such a run puts nothing back and points at the bin.

Why: `freed_bytes` promises free space, and Windows already restores from the bin.

Rejected: Counting it as freed; restoring through cclean.

## 2026-12-29 · The Explore screen
Second row of the menu. Right opens a folder, Left or Esc goes up and from the start folder to the menu, `u` goes above the start folder, `f` switches to the biggest files, `r` reads again, Space, `?` and Enter as everywhere. Ticks stay while walking, and a ticked folder stands for all in it.

Why: The keys of the other screens, shaped like Clean.

Rejected: A map of coloured boxes; a Delete key.

## 2026-12-29 · The Recycle Bin of a test home
It is `<CCLEAN_HOME>\RecycleBin`, with its limit in a stand-in file. With a moved state folder deletes are refused.

Why: No test and no agent puts anything in the real bin.

Rejected: Trying it with a temporary file.

## 2026-12-30 · All of a git work tree is refused
`explore delete` and the Explore screen refuse a path when it or a folder above it has an entry `.git`, folder or file, ignored and untracked files too. When that cannot be seen, it is refused. cclean does not ask `git`.

Why: Source files are protected wherever the repository is, and nobody can bring back an untracked file from git.

Rejected: Calling `git` for each path; allowing ignored files.

## 2026-12-30 · Exit 1 and 3 say why on stderr
With a run report or `asked` on stdout, the last line of stderr says why in one sentence. Stdout and exit codes stay.

Why: aautomation shows that line; before, a failed step said only that it ended with exit code 1.

Rejected: A new JSON field; changing aautomation.

## 2026-12-30 · The example automation is a nightly clean
`examples/nightly-clean/`: `cclean run --json` as `changes` with `again = "yes"`, a report of what was freed that ends quietly when nothing was, and a check of the disk.

Why: Free cleaning needs no person, and a plan without scripts would show raw bytes and have no check.

Rejected: A plan without scripts.

## 2026-12-30 · The example has no start
A comment shows the time start to add once aautomation has it.

Why: aautomation refuses to save a plan with a time start today.

Rejected: A folder start as a stand-in.

## 2026-12-30 · The example calls `cclean` by name
A comment says to write the full path when it is not on `PATH`.

Why: A public example cannot hold the path of one user.

Rejected: Changing `PATH` from cclean.

## 2026-12-30 · Ask items in an automation are documented, not shipped
`docs/contract.md` shows a script that takes exit 3 as good and a `wait` on `history <plan>`.

Why: One example is enough, and exit 3 keeps its meaning.

Rejected: A flag that makes exit 3 a success; a second example.

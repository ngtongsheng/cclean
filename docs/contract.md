# Contract
What `cclean` promises to a caller. Rules shared by the owner's tools are in [cli-rules.md](cli-rules.md). The examples come from real calls in a test home; paths are shortened to `C:\Users\you` and long lists are cut.

## Words
- A **target** is something cclean knows, with a stable id (`temp`, `cargo-target`, `ai-models`).
- An **item** is one thing found for a target: a folder or a file.
- A target has `id`, `group`, `title`, `why`, `effect` (`reads`, `changes`, `cannot_undo`), `undo` and `admin`. All targets today are in group `clean`, have `undo` false and `admin` false.
- An item has `target`, `path`, `bytes`, `approval` (`free` or `ask`) and `reason` (why it asks, else null).
- Approval belongs to the item, not the target: one old and one fresh build folder differ.

## Targets
| Id | Folder | Approval |
|---|---|---|
| `temp` | `%LOCALAPPDATA%\Temp`, without `Temp\claude` and `Temp\opencode` | free |
| `crashdumps` | `%LOCALAPPDATA%\CrashDumps` | free |
| `dxcache` | `%LOCALAPPDATA%\NVIDIA\DXCache` | free |
| `npm-cache` | `%LOCALAPPDATA%\npm-cache` | free |
| `agent-browser` | `%USERPROFILE%\.agent-browser` | free |
| `huggingface` | `%USERPROFILE%\.cache\huggingface` | ask |
| `torch` | `%USERPROFILE%\.cache\torch` | ask |
| `cargo-target` | each Cargo `target` folder under `%USERPROFILE%\projects` and `%USERPROFILE%\worktrees` | by age |
| `node-modules` | each `node_modules` folder under the same two | by age |
| `pnpm-store` | `%LOCALAPPDATA%\pnpm\store` | free |
| `ai-models` | model files, see [AI models](#ai-models) | ask |

**By age**: free when the newest file in the folder is 7 or more days old. Newer, unknown (no file, or a folder that could not be read) or a date in the future: ask. A `target` folder counts only when a `Cargo.toml` sits next to it or it holds `CACHEDIR.TAG` or `.rustc_info.json`.

## Commands
| Command | Does | JSON document |
|---|---|---|
| `cclean check [target...]` | Looks at all or the named targets, changes nothing | [check](#check) |
| `cclean list` | Names the targets without looking for files | [list](#list) |
| `cclean plan run`, `cclean plan clean [target...]` | Saves what that action would do, changes nothing | [plan](#plan) |
| `cclean apply <plan>` | Does what a saved plan says | [run](#run) |
| `cclean run` | Cleans all that is free | [run](#run) |
| `cclean clean [target...] [--item <path>] [--repoint-to <model>]` | Without a target the same as `run`; a named target takes all its items, ask ones too | [run](#run) |
| `cclean history [run]` | All runs, or one | [history](#history) |
| `cclean big [path...] [--min-size <size>] [--limit <n>]` | Lists big files, changes nothing | [big](#big) |

`--json` works in every position and gives exactly one JSON document on stdout. `--paths` adds the paths to text output. `--version` and `--help` print text.

## Approval
- A **free** item is a safe cache or old build output. An **ask** item is everything else.
- In a terminal (stdin and stderr are terminals, no `--json`) `run`, `clean` and `apply` show what they would do and ask `[y/N]`. That yes covers free and ask items.
- With `--json` or without a terminal nothing is asked. `run` and `clean` apply free items at once. If one item needs a yes, `run`, `clean` and `apply` do **nothing at all** and exit 3, code `needs-yes`; the message names the command for a person to run. There is no flag that says yes.
- A plan with one ask item is refused as a whole. To clean only free items, plan them without the others (`cclean plan run`).
- There is no yes window yet. An ask item can only be approved at the `[y/N]` prompt.
- The approval guards against mistakes, not against a hostile program running as the same user: such a program can type into a terminal it owns, or delete the files itself.

## Test homes
`CCLEAN_HOME` moves **only cclean's own state** (plans and runs, else `%LOCALAPPDATA%\cclean`). It does **not** move the folders that get cleaned: those come from `LOCALAPPDATA` and `USERPROFILE`. A test home sets all three. With `CCLEAN_HOME` alone, `run` cleans the real PC.

## What a plan guarantees
- `apply` acts only on paths that are in the plan. It looks for them again first; a path that is gone or no longer qualifies is `skipped`. What appeared as a new item is ignored.
- An item that was free in the plan and asks now is `skipped`.
- A plan works once, for 24 hours. One change runs at a time.
- In a cache folder it decides per file: a file created after the plan stays without a word, a file changed after it is `skipped`, the rest goes. The folder itself stays.
- A build folder goes as a whole or not at all: if something in it changed after the plan, is in use or is protected, all of it stays.
- A model changed after the plan is `skipped`. A model that a running program was started with is never deleted.
- Protected, in code: `vault`, `.ssh`, `Pictures`, `Documents` and `Desktop` in the user profile, the Windows folder, `Windows.old` and both Program Files folders. Links and junctions are never followed or deleted.
- `freed_bytes` counts only files that are gone after their delete.

## Limits of that guarantee
- Deletion is permanent: no Recycle Bin, no undo.
- A plan records folders, not each file. A file that was already in a cache folder when the plan was made and has not changed is deleted, whether or not anybody looked at it.
- "Changed" is read from the times Windows keeps for the file. A program that sets them back is not seen.
- A program can open a file of a build folder between the check and the delete; then part of the folder can stay.
- "Active" for a model means a running process has `--model` or `-m` with its path. A model loaded any other way is not seen as active.
- A relative path of a process whose working folder is unknown counts as in use for every model whose path ends with it.
- A single process whose command line cannot be read (normal for system processes) is passed over and refuses nothing, so a model it uses is not seen as active.
- When the list of running processes cannot be read, `check` and `plan` still work and show `active` as null, and every delete of a model, of `huggingface` and of `torch` fails with that reason.
- `bytes` in `check` and `plan` is what was measured then, not a promise of what will be freed. A file still open for writing can be measured too small or look older than it is.
- Links inside `node_modules` stay, so a pnpm project keeps empty folders, and the item still says `done`.

## Exit codes
| Exit | Code | Means |
|---|---|---|
| 0 | | Success. Files in use in free items are `skipped`, not a failure. Also a declined `[y/N]` |
| 1 | `failed` | Something failed. After a run with a `failed` item (`state` `partial` or `failed`) stdout holds the run report, not an error document. Else an error document, such as another run still going on |
| 2 | `usage` | Wrong call, or a plan or run that does not exist, or a plan that was used or is too old. The same call fails again |
| 3 | `needs-yes` | A person has to say yes. Nothing was changed |

Error document:

```json
{"error":{"code":"needs-yes","message":"plan p2 needs a person to say yes to 1 of its items; run `cclean apply p2` in a terminal without --json"}}
```

Other examples:

```json
{"error":{"code":"usage","message":"plan p1 was already used by run r1; make a new plan"}}
```
```json
{"error":{"code":"usage","message":"unknown target \"nope\"; did you mean \"temp\"? `cclean list` shows all targets"}}
```

## JSON documents

### list
```json
{"targets":[{"id":"temp","group":"clean","title":"Temp files","why":"Programs put files here while they work and often forget to delete them.","effect":"changes","undo":false,"admin":false}]}
```

### check
Every target asked for, each with its `items`. `total_bytes` counts each file once (a model inside a listed cache counts with the cache). `free_bytes` is what `run` would clean. `disk` is the drive of the user profile, or null. `skipped_dirs` counts folders that could not be read.

```json
{"targets":[
  {"id":"cargo-target","group":"clean","title":"Cargo target dirs","why":"Rust projects build these files from their source code, and the next build makes them again.","effect":"changes","undo":false,"admin":false,"items":[
    {"target":"cargo-target","path":"C:\\Users\\you\\projects\\new\\target","bytes":4000,"approval":"ask","reason":"The newest file is less than 1 day old; this is free to clean from 7 days."},
    {"target":"cargo-target","path":"C:\\Users\\you\\projects\\old\\target","bytes":3000,"approval":"free","reason":null}]},
  {"id":"ai-models","group":"clean","title":"AI models","why":"AI model files on this PC that you pick one by one; those in the HuggingFace and Torch caches are counted there, not twice.","effect":"cannot_undo","undo":false,"admin":false,"items":[
    {"target":"ai-models","path":"C:\\Users\\you\\ai\\models\\drop.gguf","bytes":2000,"approval":"ask","reason":"A model is deleted for good, and getting it back means a large download.","active":false,"launchers":["C:\\Users\\you\\ai\\start.bat"]}]}],
 "total_bytes":22000,"free_bytes":15000,"disk":{"total":933749583872,"available":160701980672},"skipped_dirs":0}
```

### plan
`made_at_ms` is milliseconds since 1970. `used_by` is the run that used the plan, else null. `items` are as in `check`. `repoint_to` is present only when `--repoint-to` was given.

```json
{"plan":"p1","made_at_ms":1798492056342,"used_by":null,"items":[{"target":"temp","path":"C:\\Users\\you\\AppData\\Local\\Temp","bytes":5000,"approval":"free","reason":null}]}
```

### run
The answer of `apply`, `run` and `clean`. `state` is `done`, `partial` (something failed, something was deleted), `failed` (something failed, nothing was deleted), `running` or `interrupted` (the two last only in `history`). `ended_at_ms` is null until the run ends.

`items` has one entry for each item of the plan, followed by one for each file in it that was skipped or failed. `result` is `done`, `skipped` or `failed`; `error` says why, else null. A file in use (Windows errors 5 and 32) is `skipped` in a free item and `failed` in an ask item.

```json
{"run":"r1","plan":"p1","state":"done","started_at_ms":1798492125011,"ended_at_ms":1798492125029,"freed_bytes":2048,"items":[
  {"target":"temp","path":"C:\\Users\\you\\AppData\\Local\\Temp","result":"done","freed_bytes":2048,"error":null},
  {"target":"temp","path":"C:\\Users\\you\\AppData\\Local\\Temp\\held.bin","result":"skipped","freed_bytes":0,"error":"The process cannot access the file because it is being used by another process. (os error 32)"}]}
```

A run that repointed launchers also has `launcher_updates`, a list of `{"launcher","backup","from","to"}` paths.

### history
`runs`, newest first, each a run document. `unreadable` lists damaged run files. The newest 200 runs and 50 plans are kept. `history <run>` gives one run document.

```json
{"runs":[{"run":"r1","plan":"p1","state":"done","started_at_ms":1798492056485,"ended_at_ms":1798492056497,"freed_bytes":5000,"items":[{"target":"temp","path":"C:\\Users\\you\\AppData\\Local\\Temp","result":"done","freed_bytes":5000,"error":null}]}],"unreadable":[]}
```

### big
Defaults: `%USERPROFILE%`, `--min-size 100M`, `--limit 50` (0 for no limit). A size is bytes or an integer with `K`, `M` or `G`. Links are not followed.

```json
{"roots":["C:\\Users\\you"],"min_bytes":1024,"total_matches":2,"files":[{"path":"C:\\Users\\you\\projects\\new\\target\\n.bin","bytes":4000},{"path":"C:\\Users\\you\\ai\\models\\drop.gguf","bytes":2000}]}
```

## AI models
Model files are looked for under `%USERPROFILE%` in `ai`, `.ollama\models`, `.cache\basalt`, `.cache\huggingface` and `.cache\torch`: files ending in `.gguf`, `.ggml`, `.basalt`, `.safetensors`, `.bin`, `.pt`, `.pth`, `.ckpt`, `.onnx` or `.h5`, and the weight blobs of Ollama and HuggingFace. `.exe` and `.dll` files, links, `.venv`, `.git` and `node_modules` are left out.

- `run` and `clean` without a target never take a model. Each model is named with `--item <path>` (repeatable), or picked by number by a person in a terminal. Without either, `ai-models` is a usage error.
- A **launcher** is a `.bat`, `.cmd` or `.ps1` file under `%USERPROFILE%\ai` that names a model file. When a deleted model has one, it is repointed to `--repoint-to <model>`, else to the one model that is left. With none or several left, that model fails and stays. The old launcher is saved to `<launcher>.bak` first. A launcher names a model only by its whole file name: `model.gguf` is not found in `small-model.gguf`. A file name inside a longer quoted command, such as `cmd /c "server -m model.gguf"`, is not found either; that launcher is neither listed nor changed. When the model cannot be deleted, its launchers get their old text again.

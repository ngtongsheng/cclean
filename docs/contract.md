# Contract
What `cclean` promises to a caller. Rules shared by the owner's tools are in [cli-rules.md](cli-rules.md). The examples come from real calls in a test home; paths are shortened to `C:\Users\you` and long lists are cut.

## Words
- A **target** is something cclean knows, with a stable id (`temp`, `cargo-target`, `ai-models`).
- An **item** is one thing found for a target: a folder or a file.
- A target has `id`, `group`, `title`, `why`, `effect` (`reads`, `changes`, `cannot_undo`), `undo` and `admin`. Targets are in group `clean`, except `apps` (group `apps`), the [debloat items](#debloat) (group `debloat`), `explore` (group `explore`, see [explore delete](#explore-delete)), and the groups [`startup`](#startup), [`optimise`](#optimise) and [`memory`](#memory). Debloat items (all but four Store apps), `startup` and `startup-pc` have `undo` true. `windows-update-cache`, three debloat settings, `startup-pc`, `component-cleanup`, `system-files` and `trim` have `admin` true; see [Admin rights](#admin-rights).
- An item that is not a file or folder of its own has a name as `path`: `Recycle Bin`.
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
| `browser-cache` | the cache folders of browsers, see [Browser and editor caches](#browser-and-editor-caches) | free |
| `editor-cache` | the cache folders of editors, see the same | free |
| `pip-cache` | `%LOCALAPPDATA%\pip\cache` | free |
| `uv-cache` | `%LOCALAPPDATA%\uv\cache`, see [uv and Cargo](#uv-and-cargo) | free |
| `cargo-registry` | `%USERPROFILE%\.cargo\registry\cache` and `src`, one item each | free |
| `huggingface` | `%USERPROFILE%\.cache\huggingface` | ask |
| `torch` | `%USERPROFILE%\.cache\torch` | ask |
| `cargo-target` | each Cargo `target` folder under `%USERPROFILE%\projects` and `%USERPROFILE%\worktrees` | by age |
| `node-modules` | each `node_modules` folder under the same two | by age |
| `next-build` | each `.next` folder under the same two | by age |
| `python-venv` | each `.venv` folder under the same two | ask |
| `build-output` | each `dist` and `build` folder under the same two | ask |
| `old-installers` | setup files in Downloads, one item per file, see [Old installers](#old-installers) | ask |
| `recycle-bin` | the Recycle Bin of all drives, one item | ask |
| `windows-update-cache` | `SoftwareDistribution\Download` in the Windows folder; admin | ask |
| `pnpm-store` | `%LOCALAPPDATA%\pnpm\store` | free |
| `ai-models` | model files, see [AI models](#ai-models) | ask |
| `leftovers` | folders and autostart entries that apps removed by cclean left behind, see [Leftovers](#leftovers) | ask |
| `apps` | installed programs, named one by one, see [Installed apps](#installed-apps) | ask |
| `explore` | files and folders that you name, moved to the Recycle Bin, see [explore delete](#explore-delete) | ask |

`admin-test` is a hidden target that only `clean admin-test` and `plan clean admin-test` take. It is not in `list`, `check` or `run`, and exists to try the way to admin rights: its job opens `HKLM\SOFTWARE` for writing, writes nothing and closes it. It asks.

**By age**: free when the newest file in the folder is 7 or more days old. Newer, unknown (no file, or a folder that could not be read) or a date in the future: ask.

`huggingface`, `torch`, `python-venv`, `build-output`, `old-installers`, `recycle-bin`, `windows-update-cache`, `ai-models`, `leftovers` and `apps` have `effect` `cannot_undo`, as have `component-cleanup` and the four Store apps that cannot come back. A `.venv`, `dist` or `build` is back only after an install or a build.

### Proof for build output
A folder is an item only with proof that a tool makes it again. The name alone counts only for `node_modules`.

| Folder | Proof |
|---|---|
| `target` | a `Cargo.toml` next to it, or it holds `CACHEDIR.TAG` or `.rustc_info.json` |
| `.next` | a `package.json` next to it |
| `.venv` | it holds `pyvenv.cfg`, and `pyproject.toml`, `requirements.txt`, `setup.py` or `Pipfile` sits next to it |
| `dist`, `build` | all of: a `pyproject.toml`, a `setup.py` or a `package.json` with a `build` script next to it; git says it is ignored; git tracks no file inside; no `.git` in it at any depth |

For `dist` and `build`, `git` must be on `PATH`. No repository, no `git` or an unclear answer: no item. The proof is checked again right before the delete.

### Browser and editor caches
One item per folder that is there. Only these names count; a link or junction on the way is passed over.

- Chrome, Edge, Brave, Vivaldi and Chromium (below `%LOCALAPPDATA%`): in `User Data`, the shared `ShaderCache`, `GrShaderCache`, `GraphiteDawnCache` and `GPUPersistentCache`; in each profile (`Default`, `Guest Profile`, `Profile *`), `Cache`, `Code Cache`, `GPUCache`, `DawnCache`, `DawnGraphiteCache` and `DawnWebGPUCache`.
- Firefox and Zen (below `%LOCALAPPDATA%`): `cache2` and `startupCache` in each profile.
- VS Code, VS Code Insiders, VSCodium, Cursor and Windsurf (below `%APPDATA%`): `Cache`, `CachedData`, `CachedExtensionVSIXs`, `Code Cache`, `GPUCache`, `DawnGraphiteCache` and `DawnWebGPUCache`.

Everything else in a profile stays: cookies, history, passwords and website storage (`Service Worker`, `IndexedDB`, `Local Storage`, `Network`).

### uv and Cargo
`uv-cache` is skipped as a whole while `uv` or `uvx` runs, `cargo-registry` while `cargo` or `rustc` runs, and both while a program runs from inside the folder: the item is `skipped` and its `error` names the program. When the list of running programs cannot be read, the item is `failed`.

What proves a part complete is deleted before the part. A crate folder loses `.cargo-ok` first and stays when that cannot be deleted. The `archive-v*` folders of uv go last, and stay (`skipped`) when anything else in the cache stayed. The index and `git` folders of Cargo are not touched.

### Old installers
A file directly in Downloads (not in a subfolder) of type `.msi`, `.msix`, `.msixbundle`, `.appx`, `.appxbundle`, or `.exe` with `setup` or `install` in its name and without `uninstall` in it, whose created and changed times are both 30 or more days old. Downloads is where Windows says it is. A Downloads folder that is a link gives no item.

`--item <path>` (repeatable) takes only those files of `old-installers`; without it all of them are taken. It needs the target to be named. A path that `check old-installers` does not list is a usage error.

### Leftovers
A folder or autostart entry that an app left behind when cclean removed it. Only apps in the saved runs count, and only while their registry entry is gone: an app that was removed without cclean, or that is installed again, has none. An app that a run did not remove (its item is `skipped` or `failed`) does not count; one without an item, as after a restart in the middle of a run, does.

A **folder** lies directly in `%LOCALAPPDATA%`, `%APPDATA%`, `%LOCALAPPDATA%\Programs` or `%PROGRAMDATA%`, or in the user profile with a dot before its name. Its whole name, in any case, is one of these: the name of the app, that name without the version and architecture at its end, the registry key unless it is a GUID, or the last folder of its install folder. Names shorter than 3 letters do not count.

An **autostart entry** is a value of the user's `Run` key, a `.lnk` or `.cmd` file in the Startup folder (at most 1 MB), or a scheduled task. It is a leftover when its one clear program lay in the install or uninstaller folder of a removed app and is gone. Its item has `bytes` 0, a `path` of `Run: <name>`, `Startup: <file>` or `Task: <\name>`, and `autostart`, a digest of the entry as it is now: an entry that changed after the plan is not removed. Before an entry is removed its old value, file or task XML is saved in the run, in `removed_autostart`.

Never a leftover folder:
- A folder that an installed app claims: it has the same name by the rules above, or the name of the app's publisher, with or without `Inc.`, `LLC`, `Ltd`, `Corporation`, `Co.` and the like, or its install folder or uninstaller lies in the folder. Hidden apps count too.
- Folders that many programs share, such as `Microsoft`, `Google`, `NVIDIA`, `Packages`, `Package Cache`, `Common` and `Temp`, and the folders of developer and AI tools in the user profile, such as `.claude`, `.ollama`, `.lmstudio`, `.cargo` and `.config`.
- Links, protected folders, the folder with cclean's own state, and folders that cannot be read.

Each folder and entry is named with `--item <path>` (repeatable), the `path` as `check leftovers` gives it. `leftovers` without it, or with a path that is no leftover, is a usage error. What an entertainment app left behind is not in `check`; its exact path takes it.

The proof is made again right before the delete: a folder that an app claims by then is `skipped`, as is one from which a program runs. A folder that holds a model in use is `failed` as a whole. When the history or the registry cannot be read there are no leftovers, and `skipped_dirs` counts it.

### Installed apps
`cclean apps` lists the programs that can be offered for removal, the biggest first and unknown sizes last. It changes nothing. `cclean apps remove <app>...` removes the named ones; `cclean plan apps remove <app>...` only saves what that would do.

`<app>` is the whole display name in any case, or an id: `user/<key>`, `pc/<key>` or `pc32/<key>`, the registry key of the app for this user, for the PC, or for 32-bit programs of the PC. `--paths` shows ids in text output. There are no partial names. A name that no app has, or that several apps have (the message names their ids), is a usage error. `check` has no `apps` target, and `check apps`, `clean apps` and `plan clean apps` are usage errors: apps are only listed by `apps` and removed by name. `run` never takes one.

**Not listed:**
- System parts: entries without a name or an uninstall command, entries Windows marks as system component or as not removable, updates and parts of another program, drivers, runtimes and redistributables. cclean cannot remove them; naming one is a usage error that points at Windows Settings.
- Entertainment: games, game stores and their games, and media programs, found by a list compiled into cclean. They are never suggested. Only the exact name or id takes one.

`not_listed` gives only the number of each, so that no caller can suggest what it was not told.

**How an app is removed.** cclean runs the uninstaller that the app registered, the quiet one when it is usable. For MSI it runs `msiexec /X{code} /passive /norestart`, also when the text says `/I`; for winget entries it runs winget with the registry key as product code. A command that is not clearly one `.exe` file with a full path, or that runs other programs or scripts (`cmd`, `powershell`, `rundll32` and the like), is refused with a usage error. cclean starts it as a normal program, also when it needs admin rights: its own uninstaller brings up the Windows admin prompt. The elevated copy of cclean never runs an uninstaller. Apps are removed one after the other.

**Skipped or failed.** Right before its turn the app is read again. It is `skipped` when it is no longer installed, changed after the plan, or another program would run than the plan says. It is `failed` when a program in its folder has an AI model loaded, or the list of running programs cannot be read.

**When it counts as gone.** An app is removed when its registry entry is gone, whatever the exit code says. cclean looks for 2 more minutes after the uninstaller ended, and stops waiting after 30 minutes in total; it ends no program, and the item is `failed`. Its `error` says what happened (cancelled, admin prompt declined, ended with a code, still there, still runs). An item that is `done` can have an `error` too: Windows wants a restart to finish.

**What the run saves.** Before the first uninstaller starts, the run names every app in `apps`: id, name, key, folders and, when true, that it is entertainment. [Leftovers](#leftovers) come only from these, so an app removed without cclean has none. `freed_bytes` of an app counts only its own install folder, and 0 when that folder is shared or unknown. `bytes` of an app is the size that Windows has on record: null in `apps` (0 in an item) when there is none.

**Limits.** An uninstaller does what its maker wrote: it can open its own window, delete more than its own folder or restart the PC, and there is no undo. Entries in `HKCU` can be written by any program of the user, so a name alone proves nothing: the question shows the program that will run.

### Recycle Bin
Emptying removes only what was put in before the second in which the plan was made. When everything in it is newer, the item is `skipped`; when something stays, it is `failed`. An empty bin gives no item.

### Windows Update cache
The job empties the folder and keeps it. It stops no service: files in use stay, and the item's `error` says how many (`skipped` when nothing was deleted, else `done`). While Windows waits for a restart to finish an update, the item is `failed` and nothing is deleted.

## Debloat
`cclean debloat` lists a fixed set of Windows extras, compiled into cclean: 16 settings and 19 built-in Store apps. `cclean debloat <id>...` turns the named settings off and removes the named apps, always after a yes (see [Approval](#approval)); `cclean plan debloat <id>...` only saves what that would do. It takes ids only. An id that is not on the list is a usage error. `check`, `clean` and `run` take none of them; naming one is a usage error that points at `debloat`. `list` names them with `group` `debloat`.

Not on the list: the Store, Defender, Windows Update, codecs, drivers, runtimes, App Installer, Terminal, Notepad, Photos, Camera, language packs, Edge, everything entertainment, and apps that hold your own work only on this PC (Sticky Notes, Mail and Calendar, Sound Recorder). Windows Settings removes other apps. `debloat` turns off no Windows service or scheduled task (sign-in tasks are switched by [`startup`](#startup)), and cclean restarts neither Explorer nor the PC.

| Id | What goes | Admin | Undo |
|---|---|---|---|
| `advertising-id` | Apps using your advertising id | no | yes |
| `start-suggestions` | Recommendations in Start | no | yes |
| `suggested-apps` | Apps that Windows installs on its own | no | yes |
| `settings-suggestions` | Suggested content in Settings | no | yes |
| `windows-tips` | Tips as notifications | no | yes |
| `lock-screen-tips` | Tips on the lock screen | no | yes |
| `welcome-page` | The welcome page after updates | no | yes |
| `finish-setup` | "Finish setting up your PC" screens | no | yes |
| `explorer-ads` | Offers in File Explorer | no | yes |
| `tailored-experiences` | Tips and ads based on diagnostic data | no | yes |
| `app-launch-tracking` | Notes of which apps you start | no | yes |
| `feedback-questions` | Feedback questions | no | yes |
| `typing-data` | Typing and handwriting data | no | yes |
| `diagnostic-data` | Optional diagnostic data | yes | yes |
| `recall` | Recall snapshots of the screen (the saved ones are deleted) | yes | yes |
| `web-search` | Web results in the search of Start | yes | yes |
| `copilot-app` | Copilot app | no | yes |
| `microsoft-365-copilot` | Microsoft 365 Copilot app | no | yes |
| `bing-search-app` | Bing results in Windows Search | no | yes |
| `news-app` | Microsoft News | no | yes |
| `weather-app` | Weather | no | yes |
| `get-help` | Get Help | no | yes |
| `feedback-hub` | Feedback Hub | no | yes |
| `phone-link` | Phone Link | no | yes |
| `outlook-app` | Outlook (new) | no | yes |
| `to-do` | Microsoft To Do | no | yes |
| `power-automate` | Power Automate | no | yes |
| `quick-assist` | Quick Assist | no | yes |
| `family-safety` | Microsoft Family | no | yes |
| `teams` | Microsoft Teams | no | yes |
| `linkedin` | LinkedIn | no | yes |
| `cortana` | Cortana | no | no |
| `maps` | Windows Maps | no | no |
| `people` | People | no | no |
| `mixed-reality-portal` | Mixed Reality Portal | no | no |

### Debloat list
`kind` is `setting` or `store_app`. `state` is `on` or `off`: a setting is `off` when all its values are, a Store app when it is not installed. A Store app that Windows does not let be removed is left out. `unreadable` counts settings that could not be read, plus 1 when the Store apps could not be read. Here three of the 35 items:

```json
{"items":[{"id":"advertising-id","kind":"setting","title":"Advertising id for apps","why":"Apps can no longer use one number for you to choose ads. You still see ads, but they fit you less.","state":"on","admin":false,"undo":true},{"id":"diagnostic-data","kind":"setting","title":"Optional diagnostic data","why":"Windows no longer sends Microsoft the optional data about how you use this PC. It still sends the required part.","state":"on","admin":true,"undo":true},{"id":"phone-link","kind":"store_app","title":"Phone Link","why":"Messages, calls, notifications and photos of your phone are no longer shown on this PC. A new Windows account or a big update of Windows can bring it back.","state":"on","admin":false,"undo":true}],"unreadable":0}
```

### Debloat items
In `plan`, `asked` and `history <plan>` a setting item has `change`: each registry value that is not off, with `key`, `name`, `from` and `to`. A missing value is null, a number a number, any other type `{"type","data"}`. A Store app item has `package`, the full name that was found; another one installed by the time of the yes is `skipped`. `path` is the title, `bytes` 0. Here `plan debloat advertising-id diagnostic-data phone-link`:

```json
{"plan":"p11","made_at_ms":1798524576879,"used_by":null,"items":[{"target":"advertising-id","path":"Advertising id for apps","bytes":0,"approval":"ask","reason":"It changes a setting of Windows.","change":[{"key":"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\AdvertisingInfo","name":"Enabled","from":1,"to":0}]},{"target":"diagnostic-data","path":"Optional diagnostic data","bytes":0,"approval":"ask","reason":"It changes a setting of Windows.","change":[{"key":"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection","name":"AllowTelemetry","from":3,"to":1}]},{"target":"phone-link","path":"Phone Link","bytes":0,"approval":"ask","reason":"Data that the app kept only on this PC is deleted. `undo` gets the app back from the Store, and winget then accepts the agreements of the Store for you.","package":"Microsoft.YourPhone_1.0.0.0_x64__8wekyb3d8bbwe"}]}
```

The same without `plan` answers [asked](#asked), exit 3 (`{"asked":{"plan","state","items","window"}}`, items as above).

What is off or not installed gets no item and is no error. When nothing is left, `--json` gives a run without items and nothing is asked:

```json
{"run":"r12","plan":"p15","state":"done","started_at_ms":1798524577804,"ended_at_ms":1798524577814,"freed_bytes":0,"items":[]}
```

### Changed settings and removed Store apps
A run that changed settings has `changed_settings`, and one that removed Store apps `removed_store_apps`. Both are saved before the first change, so an interrupted run can be undone. A setting whose change failed stays there only when a part of it was changed.

```json
{"run":"r9","plan":"p12","state":"done","started_at_ms":1798524576940,"ended_at_ms":1798524576980,"freed_bytes":0,"items":[{"target":"advertising-id","path":"Advertising id for apps","result":"done","freed_bytes":0,"error":null},{"target":"phone-link","path":"Phone Link","result":"done","freed_bytes":0,"error":null},{"target":"diagnostic-data","path":"Optional diagnostic data","result":"done","freed_bytes":0,"error":null}],"changed_settings":[{"target":"advertising-id","values":[{"key":"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\AdvertisingInfo","name":"Enabled","from":1,"to":0}]},{"target":"diagnostic-data","values":[{"key":"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection","name":"AllowTelemetry","from":3,"to":1}]}],"removed_store_apps":[{"target":"phone-link","family":"Microsoft.YourPhone_8wekyb3d8bbwe","package":"Microsoft.YourPhone_1.0.0.0_x64__8wekyb3d8bbwe"}]}
```

A setting is `done` only after a read that shows the new value. One whose value is no longer as the plan says is `skipped`. An admin setting with an old value that cclean does not know, and so could not put back, is `failed` and left alone. A Store app is removed for this user only.

## Undo
`cclean undo <run>` puts back what a run changed, always after a yes: settings, Store apps that the Store still offers, autostart entries that `leftovers` removed, and startup entries that `startup` switched. `cclean plan undo <run>` only saves the plan. An undo is a plan with `undo_of` (part of what the yes covers) and gives a run of its own with `undo_of`. It is kept as long as the run is: the newest 200 runs.

- A setting value is put back only while it still is what cclean wrote. When a value changes between the plan and the yes, the whole setting is `skipped`.
- A Store app is installed again with winget from the Store, in its newest version and without its old data; winget accepts the agreements of the Store for you, and the question says so. An app that is there again is left alone.
- An autostart entry is put back only when nothing with its name is there.
- A startup entry is switched back only while it is still as cclean set it; else it is in `not_put_back`. Its undo items have `startup` with `from` and `to` swapped.
- What `explore delete` moved is not put back: the files are in the Recycle Bin, where Windows restores them.
- Deleted files, removed programs, and the apps that the Store no longer has (`cortana`, `maps`, `people`, `mixed-reality-portal`) do not come back.

`not_put_back` names what stays, with a sentence, in the answer of `undo` and `plan undo` (absent when nothing stays). Here `undo` after `debloat advertising-id diagnostic-data phone-link`:

```json
{"asked":{"plan":"p13","state":"waiting","undo_of":"r9","items":[{"target":"advertising-id","path":"Advertising id for apps","bytes":0,"approval":"ask","reason":"It changes a setting of Windows back.","change":[{"key":"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\AdvertisingInfo","name":"Enabled","from":0,"to":1}]},{"target":"diagnostic-data","path":"Optional diagnostic data","bytes":0,"approval":"ask","reason":"It changes a setting of Windows back.","change":[{"key":"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection","name":"AllowTelemetry","from":1,"to":3}]},{"target":"phone-link","path":"Phone Link","bytes":0,"approval":"ask","reason":"It installs the app again from the Store, in its newest version and without its old data. winget accepts the agreements of the Store for you."}],"window":"none"}}
```

`history <plan>` of it has `undo_of` too, and its run:

```json
{"run":"r10","plan":"p13","undo_of":"r9","state":"done","started_at_ms":1798524577223,"ended_at_ms":1798524577262,"freed_bytes":0,"items":[{"target":"advertising-id","path":"Advertising id for apps","result":"done","freed_bytes":0,"error":null},{"target":"phone-link","path":"Phone Link","result":"done","freed_bytes":0,"error":null},{"target":"diagnostic-data","path":"Optional diagnostic data","result":"done","freed_bytes":0,"error":null}],"changed_settings":[{"target":"advertising-id","values":[{"key":"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\AdvertisingInfo","name":"Enabled","from":0,"to":1}]},{"target":"diagnostic-data","values":[{"key":"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection","name":"AllowTelemetry","from":1,"to":3}]}]}
```

`plan undo` of a run that also removed Windows Maps:

```json
{"plan":"p18","made_at_ms":1798524577970,"used_by":null,"items":[{"target":"advertising-id","path":"Advertising id for apps","bytes":0,"approval":"ask","reason":"It changes a setting of Windows back.","change":[{"key":"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\AdvertisingInfo","name":"Enabled","from":0,"to":1}]}],"undo_of":"r13","not_put_back":[{"target":"maps","why":"The Store no longer has this app, so it cannot come back."}]}
```

These are usage errors (exit 2), with the message saying why: the run does not exist, is still going on, only deleted files or removed programs, ran repairs of Windows, moved files to the Recycle Bin, is itself an undo, or has nothing left to put back (also after a successful undo).

```json
{"error":{"code":"usage","message":"run r9 has nothing left to put back"}}
```
```json
{"error":{"code":"usage","message":"run r10 is itself an undo; `cclean debloat advertising-id diagnostic-data phone-link` turns off again what it put back"}}
```
```json
{"error":{"code":"usage","message":"run r1 only deleted files or removed programs; deleted files and removed programs cannot come back"}}
```

### Limits of debloat and undo
- Windows updates can turn settings on again, and a new account or a big update can bring Store apps back.
- Recall deletes its saved snapshots, and app data is gone with its app; undo brings neither back.
- On Windows Pro the required diagnostic data is always sent; `diagnostic-data` only stops the optional part.
- Some changes show only after you sign in again.

## Startup
`cclean startup` lists what starts by itself when you sign in. `cclean startup off <name>...` and `startup on <name>...` switch entries, always after a yes; `plan startup off|on` only saves what that would do. A switch deletes no entry, file or task: it sets the same off mark that Windows sets itself, or disables the task.

| Id | What it switches | Approval | Admin | Undo |
|---|---|---|---|---|
| `startup` | entries of this user: the `Run` key, the Startup folder and Store apps | ask | no | yes |
| `startup-pc` | entries of the whole PC and every scheduled task with a sign-in trigger | ask | yes | yes |

`check`, `clean` and `run` take neither; naming one is a usage error that points at `startup`.

An entry has `id`, `name`, `source`, `program` (null when the command does not name one clearly), `state` (`on` or `off`), `admin` and `changeable` (false when a policy decides it). The id is `<source>/<key>`: `user/Mine`, `folder/a.cmd`, `store/Some.App_abc123/StartIt`, `pc/...`, `pc32/...`, `pc-folder/b.cmd`, `task/\Tool`. `source` is `user`, `folder`, `store`, `pc`, `pc32`, `pc-folder` or `task`. A Store entry is named by its package and has no `program`. Entries that are on come first, then by name.

`<name>` is the whole name in any case, or the id; there are no partial names. A name that no entry has, that several have (the message lists their ids), or that a policy decides is a usage error. `--paths` shows ids in text output.

**Not listed:** tasks under `\Microsoft\`, and entries of the whole PC whose program lies in the Windows folder. `not_listed` is only their number. `unreadable` counts what could not be read.

Here `startup --json`:

```json
{"entries":[{"id":"task/\\Tool Updater","name":"\\Tool Updater","source":"task","program":"C:\\Apps\\Tool\\tool.exe","state":"on","admin":true,"changeable":true},{"id":"user/Discord","name":"Discord","source":"user","program":"C:\\Apps\\Discord\\Discord.exe","state":"on","admin":false,"changeable":true},{"id":"store/Spotify.Music_abc123/Spotify","name":"Spotify.Music","source":"store","program":null,"state":"on","admin":false,"changeable":true}],"not_listed":0,"unreadable":0}
```

An item has the name as `path`, `bytes` 0 and `startup`: the `id`, a `digest` of what the entry starts, and the state `from` and `to`. Here `startup off Discord` answers [asked](#asked), exit 3:

```json
{"asked":{"plan":"p1","state":"waiting","items":[{"target":"startup","path":"Discord","bytes":0,"approval":"ask","reason":"It changes what starts when you sign in.","startup":{"id":"user/Discord","digest":"1186560502e7e2da2bc37bd437c1de18a107f43e7abb515d003d994cf3d0bfaf","from":"on","to":"off"}}],"window":"none"}}
```

A run has `changed_startup`, saved for [undo](#undo), one object per entry:

```json
{"run":"r1","plan":"p3","state":"done","started_at_ms":1798553068329,"ended_at_ms":1798553068412,"freed_bytes":0,"items":[{"target":"startup","path":"Discord","result":"done","freed_bytes":0,"error":null},{"target":"startup-pc","path":"Updater","result":"done","freed_bytes":0,"error":null}],"changed_startup":[{"target":"startup","id":"user/Discord","name":"Discord","digest":"1186560502e7e2da2bc37bd437c1de18a107f43e7abb515d003d994cf3d0bfaf","from":"on","to":"off"},{"target":"startup-pc","id":"pc/Updater","name":"Updater","digest":"2d4f78188902a0a0ff0fe2d27e1e439b21d8b8456aa14c81c4f0f8046c815629","from":"on","to":"off"}]}
```

The entry is read again right before the switch. It is `skipped` when it is gone or cannot be read, starts something else than in the plan, is decided by a policy now, or is in the asked state already. It is `done` only after a read that shows the new state. When an entry is in the asked state already, there is no item for it: with nothing left, `--json` gives a run without items, and text says `Off already: Discord. Nothing was changed.`

## Optimise
`cclean optimise` does the two free items. `cclean optimise <id>...` does the named ones; `plan optimise [id...]` only saves them. An unknown id is a usage error. `check`, `clean` and `run` take none of them. `list` names them with `group` `optimise`.

| Id | What it does | Approval | Admin | Undo |
|---|---|---|---|---|
| `flush-dns` | `ipconfig /flushdns` | free | no | no |
| `icon-cache` | deletes the icon and thumbnail cache files of the user | free | no | no |
| `component-cleanup` | `DISM /Online /Cleanup-Image /StartComponentCleanup /NoRestart`; `effect` is `cannot_undo` | ask | yes | no |
| `system-files` | `sfc /scannow` | ask | yes | no |
| `trim` | `defrag <drive of Windows> /L` | ask | yes | no |

Free items run at once, also with `--json`; admin items wait for a yes. Here `optimise --json`, then `optimise component-cleanup system-files trim` (the paths of the admin items name the folder or drive):

```json
{"run":"r3","plan":"p5","state":"done","started_at_ms":1798553069262,"ended_at_ms":1798553069283,"freed_bytes":6144,"items":[{"target":"flush-dns","path":"flush-dns","result":"done","freed_bytes":0,"error":null},{"target":"icon-cache","path":"C:/Users/you/AppData/Local\\Microsoft\\Windows\\Explorer","result":"done","freed_bytes":6144,"error":null}]}
```
```json
{"asked":{"plan":"p7","state":"waiting","items":[{"target":"component-cleanup","path":"\\\\?\\C:\\Windows\\WinSxS","bytes":0,"approval":"ask","reason":"It needs admin rights."},{"target":"system-files","path":"\\\\?\\C:\\Windows","bytes":0,"approval":"ask","reason":"It needs admin rights."},{"target":"trim","path":"\\\\?\\C:\\","bytes":0,"approval":"ask","reason":"It needs admin rights."}],"window":"none"}}
```

**The icon cache** is `IconCache.db` in `%LOCALAPPDATA%` and `iconcache_*.db` and `thumbcache_*.db` in `Microsoft\Windows\Explorer` there, whatever their age; links are not followed. Explorer is not restarted, so files it holds stay: each is an extra run item with `result` `skipped`, and when nothing could be deleted the item is `skipped`.

**How a repair is judged.** Only by the exit code: 0 is `done`, and so is 3010 of DISM, with the `error` `Windows wants a restart to finish it.` Else the item is `failed` and the `error` names the tool, the code and its last line. cclean waits up to 60 minutes and never ends a repair tool; after that the item is `failed` and the tool goes on. `component-cleanup` and `system-files` fail without starting while Windows waits for a restart.

## Memory
`cclean memory` lists the running programs by the memory they use, the biggest first (text shows 15), and changes nothing. `cclean memory close <app>...` asks the named ones to close, after a yes; `plan memory close` only saves it. The one target is `memory`: ask, no admin, no undo. `check`, `clean` and `run` do not take it.

```json
{"total_bytes":34063257600,"available_bytes":9858457600,"apps":[{"id":"C:\\Apps\\ai\\basalt.exe","name":"basalt","processes":1,"bytes":2000000000,"can_close":false,"why_not":"ai_model"},{"id":"WSL","name":"WSL","processes":1,"bytes":1500000000,"can_close":true,"why_not":null},{"id":"C:\\Apps\\Chrome\\chrome.exe","name":"chrome","processes":2,"bytes":1200000000,"can_close":true,"why_not":null}],"windows_bytes":105000000}
```

`id` is the full path of the program, or `WSL`; `name` is the file name without `.exe`. **Not listed:** programs in the Windows folder or with an unknown file; their memory is `windows_bytes`.

`<app>` is the id or the whole name. Never closed, with `can_close` false: programs that run an AI model, such as `basalt`, `llama-server` and `ollama` (`why_not` `ai_model`), and cclean, what started it, and terminals, shells and agents (`caller`). Naming one is a usage error, as is an unknown name or one that several programs have:

```json
{"error":{"code":"usage","message":"\"basalt\" runs an AI model, so cclean does not close it"}}
```

**How a close is judged.** Right before its turn the program is looked up again (`skipped` when it does not run any more). cclean asks its processes to close (`taskkill` without `/F`), or runs `wsl --shutdown`, which stops Docker and all Linux programs, and waits 30 seconds (60 for WSL). It is `done` when it is gone, with `freed_memory_bytes`; this is never part of `freed_bytes`. Else it is `failed`: it may ask you something or have gone to the tray. Nothing is ever forced.

```json
{"run":"r6","plan":"p10","state":"partial","started_at_ms":1798553070162,"ended_at_ms":1798553070183,"freed_bytes":0,"items":[{"target":"memory","path":"C:\\Apps\\Chrome\\chrome.exe","result":"done","freed_bytes":0,"freed_memory_bytes":1200000000,"error":null},{"target":"memory","path":"C:\\Apps\\Teams\\teams.exe","result":"failed","freed_bytes":0,"error":"It still runs. It may ask you something, or it went to the tray."}]}
```

The item of a close has the path of the program as `path` and its memory as `bytes`.

## Status
`cclean status` reads the state of the PC and changes nothing. It exits 0 also when a part could not be read: that part is null, and stderr has `not read: ...`.

```json
{"drives":[{"path":"C:\\","total_bytes":1000000000000,"available_bytes":50000000000}],"disks":[{"name":"Example NVMe","kind":"ssd","health":"healthy"}],"memory":{"total_bytes":34000000000,"available_bytes":3000000000},"startup":{"on":5,"off":0},"restart_pending":false,"power_plan":"Balanced","free_to_clean_bytes":0,"findings":[{"id":"drive-space","text":"Under 10 % free on C:","command":"cclean check"},{"id":"memory","text":"Under 10 % of the memory is free","command":"cclean memory"}]}
```

`kind` is `ssd`, `hdd` or `unknown`; `health` is `healthy`, `warning`, `unhealthy` or `unknown`. `free_to_clean_bytes` is what `run` would clean. `findings` are in this order, each with `id`, `text` and `command` (null when no command helps):

| Id | When | Command |
|---|---|---|
| `disk-health` | a disk is not `healthy`, `unknown` too | none |
| `drive-space` | under 10 % free on a drive | `cclean check` |
| `restart-pending` | Windows waits for a restart | none |
| `memory` | under 10 % of the memory free | `cclean memory` |
| `free-to-clean` | 1 GiB or more is free to clean | `cclean run` |
| `startup` | more than 10 entries are on | `cclean startup` |

With `CCLEAN_HOME` set and no test home, `disks`, `restart_pending`, `power_plan` and `startup` are null.

### Limits of startup, memory and repairs
- Programs share memory, so the sizes of working sets add up to more than is in use.
- A program can go to the tray instead of closing.
- An update of an app can turn its startup entry on again.
- SFC has no documented exit codes; cclean takes 0 as done.
- The gain of `component-cleanup` is the change of the free space of the whole drive, so other programs that write at the same time change it.

## Commands
| Command | Does | JSON document |
|---|---|---|
| `cclean` | In a terminal opens [the app](#the-app); else prints the help, exit 2 | |
| `cclean check [target...]` | Looks at all or the named targets, changes nothing | [check](#check) |
| `cclean list` | Names the targets without looking for files | [list](#list) |
| `cclean debloat` | Lists the Windows extras that can go off, changes nothing | [debloat](#debloat-list) |
| `cclean debloat <id>...`, `cclean plan debloat <id>...` | Asks for a yes to turn them off; `plan` only saves it | [asked](#asked), [plan](#plan) |
| `cclean undo <run>`, `cclean plan undo <run>` | Asks for a yes to put back what a run changed; `plan` only saves it | [asked](#asked), [plan](#plan) |
| `cclean status` | Reads the state of the PC, changes nothing | [status](#status) |
| `cclean startup` | Lists what starts at sign-in, changes nothing | [startup](#startup) |
| `cclean startup off\|on <name>...`, `cclean plan startup off\|on <name>...` | Asks for a yes to switch entries; `plan` only saves it | [asked](#asked), [plan](#plan) |
| `cclean optimise [id...]`, `cclean plan optimise [id...]` | Does the free items or the named ones; admin ones wait | [run](#run), [asked](#asked), [plan](#plan) |
| `cclean memory` | Lists running programs by memory, changes nothing | [memory](#memory) |
| `cclean memory close <app>...`, `cclean plan memory close <app>...` | Asks for a yes to close the named programs | [asked](#asked), [plan](#plan) |
| `cclean apps` | Names the installed programs that can be removed | [apps](#apps) |
| `cclean apps remove <app>...` | Asks for a yes to remove the named programs | [asked](#asked) |
| `cclean plan apps remove <app>...` | Saves what that would do, changes nothing | [plan](#plan) |
| `cclean plan run`, `cclean plan clean [target...]` | Saves what that action would do, changes nothing | [plan](#plan) |
| `cclean apply <plan>` | Does what a saved plan says | [run](#run) |
| `cclean run` | Cleans all that is free | [run](#run) |
| `cclean clean [target...] [--item <path>] [--repoint-to <model>]` | Without a target the same as `run`; a named target takes all its items, ask ones too | [run](#run) |
| `cclean answer <plan>` | Asks again about a plan that waits for a yes | [asked](#asked) |
| `cclean history [run\|plan]` | All runs, one run, or what became of the question about a plan | [history](#history) |
| `cclean explore [folder] [--files [--min-size <size>]] [--limit <n>]` | Lists what is in a folder by size, or its biggest files, changes nothing | [explore](#explore) |
| `cclean explore delete <path>...` | Asks for a yes to move the named files and folders to the Recycle Bin | [asked](#asked) |
| `cclean plan explore delete <path>...` | Saves what that would do, changes nothing | [plan](#plan) |

A folder that is called `delete` is listed with `cclean explore .\delete`.

`--json` works in every position and gives exactly one JSON document on stdout. `--paths` adds the paths to text output. `--version` and `--help` print text.

## The app
`cclean` without a command opens a full-screen app when stdin and stdout are terminals and `--json` is absent. It is for a person. It uses the same code, targets, approval, plans and history as the commands, and does nothing that they cannot do. It exits 0 when the person quits and 1 when it cannot run.

A caller without a terminal never gets the app: `cclean` without a command prints the help on stderr, keeps stdout empty and exits 2. `cclean --json` without a command is a `usage` error document with exit 2.

The app changes something only after its review, which shows what would happen. `y` there, once the end of the text was on the screen, is the same yes as `y` at the `[y/N]` of a command: it covers free and ask items, and admin items still go behind the Windows prompt. Every other key that does not scroll goes back, and keys pressed before the review was drawn are dropped. While something is changed the app cannot be left.

A program that controls a terminal could start the app and press `y`. The limits of [What the window does not guarantee](#what-the-window-does-not-guarantee) apply: this guards against mistakes, not against a hostile program. Agents use the commands and never open or steer the app.

## Approval
- A **free** item is a safe cache or old build output. An **ask** item is everything else. An admin item always needs a yes, also when a saved plan calls it free. Every debloat item, `startup off` and `on`, `memory close`, `explore delete` and every undo asks; `run` and `clean` never take one.
- In a terminal (stdin and stderr are terminals, no `--json`) `run`, `clean`, `apply` and `answer` show what they would do and ask `[y/N]`. That yes covers free and ask items. Anything but yes changes nothing and records nothing, so a waiting question stays open.
- With `--json` or without a terminal the caller is never asked and there is no flag that says yes. `run`, and `clean` without a target, take only free items: they never ask and never answer `asked`. `clean <target...>` applies the free items of those targets at once and puts their ask items in a plan of their own, which waits. `apply <plan>` of a plan with an ask item waits as a whole, because a plan works once. The answer is [asked](#asked), exit 3.

## Questions
A question is a plan that waits for a yes. It has no number of its own: `answer p3` and `history p3` are about plan `p3`. Its state comes from the plan:

| State | Means |
|---|---|
| `waiting` | Nobody has answered |
| `yes` | The plan was used; `run` names the run |
| `no` | A person said no. The plan can never be applied |
| `expired` | The plan is more than 24 hours old, or was removed |

A yes is for the exact items that were shown. A plan that changed after that is refused.

### The yes window
`cclean` opens a console window of its own that lists what waits. A person types the whole word `yes` or `no` and Enter (any case; spaces around it are ignored). What is typed in the first second is dropped. After `yes` the window does the work itself, shows the result and closes; the caller does not wait for it. Closing the window is no answer. One window is open on the PC at a time: another question gets `busy` and waits until `answer <plan>` opens it. `cclean` waits up to 30 seconds for the window to come up. After that the answer is `none` and stays true: the plan stays `waiting`, and a window that comes later cannot ask and names `cclean answer <plan>`.

`window` in [asked](#asked) says what happened:
- `opened`: the window is on the screen.
- `busy`: another question is on the screen.
- `none`: a test home, a moved state folder, or the window could not open. The reason is on stderr.

### What the window does not guarantee
The approval guards against mistakes, not against a hostile program running as the same user. Such a program can type into the window or into a terminal it owns, write cclean's state files, replace the `cclean` program, or delete the files itself.

The window is what runs the hidden command `ask <plan>` with a one-time ticket that cclean hands it in `CCLEAN_TICKET`. Callers never run `ask` or set that variable.

## Admin rights
`cclean` runs as a normal user. After the yes, all admin items of a plan run after the other items in one short-lived elevated copy of cclean, behind one Windows prompt.

The elevated copy (the hidden command `elevated`) accepts only the hash of a plan, a port, a one-time number and ids of admin targets that are compiled into cclean. It takes no path, command or registry key from an argument or a file. It goes on only when a run of that plan is going on and all the ids it got are among the admin targets of the plan (cclean leaves out a setting that changed since the plan). The values it writes for a [debloat](#debloat) setting are compiled in too; in an [undo](#undo) it takes the old value from the agreed plan, writes it only over the value that cclean wrote, and only when it is on the compiled list of old values. For `startup-pc` it takes the id, the digest and the states of each entry from the agreed plan, finds the entry again in Windows, and switches it only while the digest still fits. It writes to no folder of the user and reports over `127.0.0.1`.

A declined prompt makes the admin items `failed`, with a sentence that says so. Limit: when another account gives its password at the prompt, the copy sees the folders of that account, finds no plan and does nothing; the items are `failed`. The approval above applies here too: a hostile program of the same user can replace the `cclean` program before the prompt.

## Test homes
`CCLEAN_HOME` moves **only cclean's own state** (plans and runs, else `%LOCALAPPDATA%\cclean`). It does **not** move the folders that get cleaned: those come from `LOCALAPPDATA`, `APPDATA` and `USERPROFILE`. With `CCLEAN_HOME` alone, `run` cleans the real PC.

A **test home** is `CCLEAN_HOME` set and the folders of `USERPROFILE`, `LOCALAPPDATA` and `APPDATA` all existing inside it (real paths are compared), with no real Windows profile inside it. There:
- No window opens and nothing is elevated.
- `<CCLEAN_HOME>\stand-ins\answer.txt`, when it exists, is what a person types in the window. The call still answers `waiting` and exit 3; read `history <plan>` for the outcome. Without the file the question waits.
- `<CCLEAN_HOME>\stand-ins\<id>.txt` (`admin-test.txt`, `windows-update-cache.txt`, `trim.txt`, `component-cleanup.txt`, `system-files.txt`) holding `done` makes that admin job succeed without doing anything; else the item fails. An admin debloat setting needs no file: the stand-in copy writes it in the test key, and a file with other text makes it fail.
- `startup` reads keys below the test key (`Run` for the user, `HKLM\...` for the PC, `HKCU\...` for Store apps), Startup folders below `APPDATA` and `ProgramData`, and `stand-ins\tasks.xml`. `tasks-denied.txt` also names tasks that cannot be switched. The admin switch needs no stand-in file.
- `flush-dns` writes its command to `stand-ins\started.txt`; `stand-ins\flush-dns.txt` with another text than `done` makes it fail.
- `stand-ins\processes.txt` is the list of processes for `memory`, lines of `<id>|<parent id>|<path or name>|<bytes>` with `|stays` for one that does not close; `vmmemWSL` is WSL, and the line with the file name `cclean` is cclean itself. Without the file no process runs. `taskkill` and `wsl` commands go to `stand-ins\started.txt`.
- `stand-ins\status.json` gives `status` its `drives`, `disks`, `memory`, `restart_pending` and `power_plan`; a missing `drives` or `memory` is read from the PC.
- `<CCLEAN_HOME>\stand-ins\running.txt`, one program path or name per line, is the list of running programs for `uv-cache`, `cargo-registry` and `leftovers`. Without the file nothing runs. `running-models.txt`, one full path per line, is the programs that have an AI model loaded.
- Installed programs are read from `HKCU\Software\cclean-test\<hash of the test home>`, subkeys `user`, `pc`, `pc32` and `Run` (the autostart values), never from the real keys. The hash is the first 32 hex digits of SHA-256 over the canonical path of `CCLEAN_HOME` in lower case (`\\?\c:\...`). Whoever fills the key removes it.
- No uninstaller, `msiexec`, `winget`, `schtasks` or PowerShell is started. `stand-ins\uninstall.txt`, lines of `<id>=done|restart|cancelled|stays` (default `stays`), says what an uninstaller would have done; `stand-ins\started.txt` gets the command. Scheduled tasks are `stand-ins\tasks.xml`; `stand-ins\tasks-denied.txt` names those that cannot be deleted.
- Windows settings are values below `<test key>\HKCU\...` and `<test key>\HKLM\...`, where the test key is the one above, also for the copy that stands in for the elevated one. The real keys are never read or written.
- Store apps are `stand-ins\store-apps.txt`, one package full name per line (`<name>_<version>_<arch>_<resource>_<publisher>`; with `=stays` at the end, Windows cannot remove it). `stand-ins\store-refused.txt`, one Store id per line, names those that winget cannot install. No PowerShell and no winget starts; `stand-ins\started.txt` gets the command.
- Downloads is `Downloads` in the profile, the Recycle Bin is the folder `<CCLEAN_HOME>\RecycleBin` (what is directly in it was put in when last changed; `stand-ins\recycle-limits.txt` holds the size in bytes from which it takes nothing, or `off`, and while `stand-ins\recycle-lost.txt` exists what is put in vanishes), the Windows folder of the update cache is `<CCLEAN_HOME>\Windows` and `%PROGRAMDATA%` is `<CCLEAN_HOME>\ProgramData`.

When `CCLEAN_HOME` is set and it is no test home, there is no Recycle Bin item, no update cache item, no installed app and no leftover, no debloat item and no undo of settings or Store apps, no window opens, no stand-in is read, nothing is elevated and admin items fail with a sentence.

## What a plan guarantees
- `apply` acts only on paths that are in the plan. It looks for them again first; a path that is gone or no longer qualifies is `skipped`. What appeared as a new item is ignored.
- An item that was free in the plan and asks now is `skipped`.
- A plan works once, for 24 hours. A declined plan is refused. One change runs at a time.
- In a cache folder it decides per file: a file created after the plan stays without a word, a file changed after it is `skipped`, the rest goes. The folder itself stays.
- A build folder (`target`, `node_modules`, `.next`, `.venv`, `dist`, `build`) goes as a whole or not at all: if something in it changed after the plan, is in use or is protected, all of it stays.
- A model changed after the plan is `skipped`. A model that a running program was started with is never deleted.
- An old installer changed after the plan is `skipped`.
- In a leftover each file that changed after the plan stays, and the folder with it. The folder goes when nothing is left in it.
- In the update cache a file newer than the plan stays without a word. When the time of the plan is missing or in the future, nothing there is deleted and the item is `failed`.
- Protected, in code: `vault`, `.ssh`, `Pictures`, `Documents` and `Desktop` in the user profile, the Windows folder, `Windows.old` and both Program Files folders. Links and junctions are never followed or deleted. Two targets reach further: the admin job of `windows-update-cache` deletes in that one folder of Windows, and emptying the Recycle Bin removes what is in it wherever it came from, links as links.
- `explore delete` moves an item as a whole or not at all, and never deletes it for good instead. It is looked at again before the move: `skipped` when something in it changed after the plan, its size is not the planned one or a program runs from it; `failed` when it is refused now, a file is in use, or the bin does not take it. Gone and not found in the bin is `failed`.
- `freed_bytes` counts only files that are gone after their delete.

## Limits of that guarantee
- Deletes of `run`, `clean` and `apply` are permanent, and none has an [undo](#undo). Only `explore delete` moves to the Recycle Bin, and Windows restores from there. [Undo](#undo) covers [debloat](#debloat) changes, [startup](#startup) switches and removed autostart entries.
- Sizes are file lengths, not space on the drive: a file with several hard links counts once for each, and a file that is only online counts in full.
- A file in a folder that a cloud service syncs is deleted from the cloud too.
- A file of the uv cache or the pnpm store that is hard-linked into a `.venv` or `node_modules` frees no space when it goes from the cache, though `freed_bytes` counts it.
- Only the default cache places are looked at: `UV_CACHE_DIR`, `PIP_CACHE_DIR`, `CARGO_HOME` and moved browser or editor profiles are not read.
- A tool that starts after the check of running programs can meet a cache that is being deleted.
- A plan records folders, not each file. A file that was already in a cache folder when the plan was made and has not changed is deleted, whether or not anybody looked at it.
- "Changed" is read from the times Windows keeps for the file. A program that sets them back is not seen.
- A program can open a file of a build folder between the check and the delete; then part of the folder can stay.
- "Active" for a model means a running process has `--model` or `-m` with its path. A model loaded any other way is not seen as active.
- A relative path of a process whose working folder is unknown counts as in use for every model whose path ends with it.
- A single process whose command line cannot be read (normal for system processes) is passed over and refuses nothing, so a model it uses is not seen as active.
- When the list of running processes cannot be read, `check` and `plan` still work and show `active` as null, and every delete of a model, of `huggingface`, of `torch` and of a leftover fails with that reason.
- `bytes` in `check` and `plan` is what was measured then, not a promise of what will be freed. A file still open for writing can be measured too small or look older than it is.
- Links inside `node_modules` stay, so a pnpm project keeps empty folders, and the item still says `done`.

## Automations
A call fits a `command` step of aautomation: `--json` gives one JSON document on stdout, and exit 0 means that it worked. [examples/nightly-clean/](../examples/nightly-clean/) is a nightly clean built this way: `cclean run --json`, a report of what was freed, and a check of the disk. aautomation finds a program through the `PATH` that Windows has on record for the user: when `cclean` is not on it, write the full path.

| Call | Settings of the step |
|---|---|
| `check`, `status` and the lists: `list`, `apps`, `debloat`, `startup`, `memory`, `explore`, `history` | `effect = "reads"` |
| `run`, and `clean` without a target | `effect = "changes"`, `again = "yes"` |
| `clean <target>` of a target with `effect` `changes` | `effect = "changes"`, `again = "ask"`: a second call can ask a second time |
| `clean <target>` of a target with `effect` `cannot_undo` | `effect = "cannot_undo"`: aautomation asks before the step, and cclean still asks too |

- A file in use in a free item is `skipped`, so a nightly run still exits 0.
- A run in which something failed exits 1 and fails the step, although the rest is cleaned. The error that aautomation shows is the [last line of stderr](#exit-codes).
- A result over 1 MB fails the step after the work was done.

### Items that ask
`clean <target>` with an ask item ends with exit 3, which fails a `command` step. So a script of the automation runs the command, takes exit 3 as good and prints the document. A `wait` step then follows the answer with `history <plan>`. A yes to a question of aautomation never replaces the yes of cclean. `yes` means that the run began: a second `wait` reads its result with `history <run>`.

`ask.py`:

```python
# /// script
# requires-python = ">=3.12"
# dependencies = []
# ///
"""Runs cclean clean on the named targets. Exit 3, "something waits for a yes", counts as good."""

import json
import subprocess
import sys

done = subprocess.run(
    ["cclean", "clean", *sys.argv[1:], "--json"], stdin=subprocess.DEVNULL, capture_output=True
)
sys.stderr.buffer.write(done.stderr)
if done.returncode == 0:
    print(json.dumps({"stop": "Nothing waits for a yes."}))
else:
    sys.stdout.buffer.write(done.stdout)
    sys.exit(0 if done.returncode == 3 else done.returncode)
```

`automation.toml` (`aautomation check` accepts it, and warns only that it has no `[check]`):

```toml
format = 1
name = "clean-builds"
title = "Clean new build output"
about = "Deletes Cargo build output; asks first about what is new."
icon = "trash"
double_start = "skip"

[[steps]]
id = "ask"
kind = "command"
run = ["uv", "run", "ask.py", "cargo-target"]
effect = "changes"
again = "ask"
tell = "Answer in the window of cclean, or run: cclean answer {{steps.ask.asked.plan}}"

[[steps]]
id = "answer"
kind = "wait"
run = ["cclean", "history", "{{steps.ask.asked.plan}}", "--json"]
read = "state"
done = ["yes"]
needs_you = ["waiting"]
failed = ["no", "expired"]
every = "1m"
limit = "25h"

[[steps]]
id = "result"
kind = "wait"
run = ["cclean", "history", "{{steps.answer.run}}", "--json"]
read = "state"
done = ["done"]
failed = ["partial", "failed", "interrupted"]
every = "30s"
limit = "2h"
```

## Exit codes
| Exit | Code | Means |
|---|---|---|
| 0 | | Success. Files in use in free items are `skipped`, not a failure. Also a declined `[y/N]` |
| 1 | `failed` | Something failed. After a run with a `failed` item (`state` `partial` or `failed`) stdout holds the run report, not an error document, also when something waits too. Else an error document, such as another run still going on |
| 2 | `usage` | Wrong call, or a plan or run that does not exist, or a plan that was used, declined or is too old. The same call fails again |
| 3 | | Something waits for a yes. Stdout holds [asked](#asked), not an error document |

Error documents:

```json
{"error":{"code":"usage","message":"plan p1 was already used by run r1; make a new plan"}}
```
```json
{"error":{"code":"usage","message":"a person said no to plan p2; make a new plan"}}
```
```json
{"error":{"code":"usage","message":"unknown target \"nope\"; did you mean \"temp\"? `cclean list` shows all targets"}}
```

When stdout holds a [run](#run) report or [asked](#asked) and the exit code is 1 or 3, the last line of stderr says why in one sentence, with and without `--json`:

```text
error: 1 of 2 failed: C:\Apps\Teams\teams.exe: It still runs. It may ask you something, or it went to the tray. (for the rest: cclean history r6)
plan p3 waits for a yes: cclean answer p3
```

The first names the first item that failed. When something failed and something waits too, the exit code is 1 and the line is about the failure.

## JSON documents

### list
```json
{"targets":[{"id":"temp","group":"clean","title":"Temp files","why":"Programs put files here while they work and often forget to delete them.","effect":"changes","undo":false,"admin":false},{"id":"startup-pc","group":"startup","title":"Startup entries of the PC","why":"Programs and tasks of the whole PC that start by themselves at sign-in. Turning one off deletes nothing.","effect":"changes","undo":true,"admin":true},{"id":"trim","group":"optimise","title":"SSD trim","why":"Tells the drive of Windows which space is free. Windows also does this by itself at times.","effect":"changes","undo":false,"admin":true},{"id":"memory","group":"memory","title":"Running programs","why":"Programs that run now and use memory. They are asked to close and can be started again.","effect":"changes","undo":false,"admin":false}]}
```

### apps
`bytes`, `publisher`, `version` and `folder` are null when the app does not say.

```json
{"apps":[
  {"id":"user/NoteNest","name":"Note Nest","publisher":null,"version":null,"bytes":null,"folder":null},
  {"id":"user/PaintPal","name":"Paint Pal 2.1","publisher":"Pal Works","version":"2.1","bytes":null,"folder":"C:\\Users\\you\\AppData\\Local\\Programs\\Paint Pal"}],
 "not_listed":{"entertainment":1,"system":0}}
```

An item of `apps` in [plan](#plan), [asked](#asked) and `history <plan>` has the name as `path` and an `app` with what the yes is for: `program` is the command that will run. Here `apps remove user/PaintPal`:

```json
{"asked":{"plan":"p1","state":"waiting","items":[{"target":"apps","path":"Paint Pal 2.1","bytes":0,"approval":"ask","reason":"It cannot be undone. The uninstaller may open its own window, ask for admin rights or restart the PC.","app":{"id":"user/PaintPal","publisher":"Pal Works","version":"2.1","program":"\"C:\\Users\\you\\AppData\\Local\\Programs\\Paint Pal\\uninstall.exe\"","uninstall":"C:\\Users\\you\\AppData\\Local\\Programs\\Paint Pal\\uninstall.exe","quiet_uninstall":null}}],"window":"none"}}
```

The run of it, from `history r1`:

```json
{"run":"r1","plan":"p1","state":"done","started_at_ms":1798521000000,"ended_at_ms":1798521000040,"freed_bytes":0,
 "items":[{"target":"apps","path":"Paint Pal 2.1","result":"done","freed_bytes":0,"error":null}],
 "apps":[{"id":"user/PaintPal","name":"Paint Pal 2.1","key":"PaintPal","folder":"C:\\Users\\you\\AppData\\Local\\Programs\\Paint Pal","uninstaller_folder":"C:\\Users\\you\\AppData\\Local\\Programs\\Paint Pal"}]}
```

A run that failed has the reason in the item, such as `The uninstaller ended without an error, but the app is still there.`

Afterwards `clean leftovers --item <path> --item "Run: PaintPal"` asks, with these items:

```json
{"asked":{"plan":"p4","state":"waiting","items":[
  {"target":"leftovers","path":"C:\\Users\\you\\AppData\\Roaming\\Paint Pal","bytes":40000,"approval":"ask","reason":"Paint Pal 2.1 left it behind when it was removed. It can hold your settings and files, and nothing in it can be brought back."},
  {"target":"leftovers","path":"Run: PaintPal","bytes":0,"approval":"ask","reason":"Paint Pal 2.1 was removed, and this still starts a program of it that is gone. A copy of the entry is kept in the run.","autostart":"c4299b6d84c33e8b2b793bdc18d91189a6bc8f73f0c1a769659a6ed7dd0c0f67"}],"window":"none"}}
```

Its run has `removed_autostart`, the old entries (`data` is the registry value as bytes, cut here):

```json
{"run":"r3","plan":"p4","state":"done","started_at_ms":1798521289621,"ended_at_ms":1798521289661,"freed_bytes":40000,
 "items":[{"target":"leftovers","path":"C:\\Users\\you\\AppData\\Roaming\\Paint Pal","result":"done","freed_bytes":40000,"error":null},{"target":"leftovers","path":"Run: PaintPal","result":"done","freed_bytes":0,"error":null}],
 "removed_autostart":[{"kind":"run","name":"PaintPal","value_type":"REG_SZ","data":[34,0,67,0,58,0]}]}
```

### check
Every target asked for, each with its `items`. `total_bytes` counts each file once (a model inside a listed cache counts with the cache, and what lies in a leftover counts with the leftover). `free_bytes` is what `run` would clean. `disk` is the drive of the user profile, or null. `skipped_dirs` counts folders that could not be read.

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
`made_at_ms` is milliseconds since 1970. `used_by` is the run that used the plan, else null. `items` are as in `check`. `repoint_to` is present only when `--repoint-to` was given, `declined` only when true.

```json
{"plan":"p1","made_at_ms":1798492056342,"used_by":null,"items":[{"target":"temp","path":"C:\\Users\\you\\AppData\\Local\\Temp","bytes":5000,"approval":"free","reason":null}]}
```

### run
The answer of `apply`, `run` and `clean`. `state` is `done`, `partial` (something failed, something was deleted), `failed` (something failed, nothing was deleted), `running` or `interrupted` (the two last only in `history`). `ended_at_ms` is null until the run ends.

`items` has one entry for each item of the plan, followed by one for each file in it that was skipped or failed. `result` is `done`, `skipped` or `failed`; `error` says why, else null. A `done` item has an `error` too when Windows wants a restart to finish it (a repair or a removed app). A file in use (Windows errors 5 and 32) is `skipped` in a free item and `failed` in an ask item.

```json
{"run":"r1","plan":"p1","state":"done","started_at_ms":1798492125011,"ended_at_ms":1798492125029,"freed_bytes":2048,"items":[
  {"target":"temp","path":"C:\\Users\\you\\AppData\\Local\\Temp","result":"done","freed_bytes":2048,"error":null},
  {"target":"temp","path":"C:\\Users\\you\\AppData\\Local\\Temp\\held.bin","result":"skipped","freed_bytes":0,"error":"The process cannot access the file because it is being used by another process. (os error 32)"}]}
```

A run that repointed launchers also has `launcher_updates`, a list of `{"launcher","backup","from","to"}` paths. A run that removed apps also has `apps`, and one that removed autostart entries `removed_autostart`, see [apps](#apps). Runs of [startup](#startup) have `changed_startup`, and items of [memory](#memory) `freed_memory_bytes` when the program closed.

### asked
The answer when something waits. `items` are full item documents, so a caller can say what waits and why. `plan` is the plan that waits, `window` one of `opened`, `busy`, `none`.

When nothing ran, `asked` is the only key (`clean torch`, `apply` and `answer` of a plan with an ask item):

```json
{"asked":{"plan":"p3","state":"waiting","items":[{"target":"torch","path":"C:\\Users\\you\\.cache\\torch","bytes":2000,"approval":"ask","reason":"A program may still use these files, and getting them back means a large download."}],"window":"none"}}
```

When free items ran in the same call, the document is that [run](#run) with `asked` added. Here `clean temp cargo-target`:

```json
{"run":"r1","plan":"p1","state":"done","started_at_ms":1798503083593,"ended_at_ms":1798503083608,"freed_bytes":8000,"items":[{"target":"temp","path":"C:\\Users\\you\\AppData\\Local\\Temp","result":"done","freed_bytes":5000,"error":null},{"target":"cargo-target","path":"C:\\Users\\you\\projects\\old\\target","result":"done","freed_bytes":3000,"error":null}],"asked":{"plan":"p2","state":"waiting","items":[{"target":"cargo-target","path":"C:\\Users\\you\\projects\\new\\target","bytes":4000,"approval":"ask","reason":"The newest file is less than 1 day old; this is free to clean from 7 days."}],"window":"none"}}
```

`answer <plan>` of a plan that needs no yes, or that was used, declined or is too old, is exit 2.

### history
`runs`, newest first, each a run document. `unreadable` lists damaged run files. `waiting` lists the open questions, newest first, each as `history <plan>` gives it. The newest 200 runs and 50 plans are kept. `history <run>` gives one run document.

```json
{"runs":[{"run":"r1","plan":"p1","state":"done","started_at_ms":1798492056485,"ended_at_ms":1798492056497,"freed_bytes":5000,"items":[{"target":"temp","path":"C:\\Users\\you\\AppData\\Local\\Temp","result":"done","freed_bytes":5000,"error":null}]}],"unreadable":[],"waiting":[{"plan":"p2","state":"waiting","items":[{"target":"cargo-target","path":"C:\\Users\\you\\projects\\new\\target","bytes":4000,"approval":"ask","reason":"The newest file is less than 1 day old; this is free to clean from 7 days."}],"run":null}]}
```

`history <plan>` gives the question: `state` as in [Questions](#questions), `items` (empty when the plan is gone) and `run` (null unless `yes`). A plan that nobody was asked about is exit 2.

```json
{"plan":"p3","state":"yes","items":[{"target":"torch","path":"C:\\Users\\you\\.cache\\torch","bytes":2000,"approval":"ask","reason":"A program may still use these files, and getting them back means a large download."}],"run":"r2"}
```

### explore
Defaults: the folder `%USERPROFILE%`, `--limit 50` (0 for no limit). Links are not followed, and a folder that cannot be read is counted in `skipped_dirs`. A missing folder, a file or a link as the folder is a usage error. Sizes are file lengths, see [the limits](#limits-of-that-guarantee).

Without `--files`, what is directly in the folder, the biggest first. `kind` is `folder`, `file` or `link`, and a link counts 0 bytes. `total_entries` counts all of them, also those cut by `--limit`.

`why_not` says why [`explore delete`](#explore-delete) does not take it, as far as its path tells, else null. null is no promise: the delete also looks at what is in a folder, at AI models and at the Recycle Bin.

```json
{"folder":"C:\\Users\\you","bytes":18500,"total_entries":4,"skipped_dirs":0,"entries":[
  {"path":"C:\\Users\\you\\old-videos","kind":"folder","bytes":12000,"why_not":null},
  {"path":"C:\\Users\\you\\projects","kind":"folder","bytes":4000,"why_not":"It is C:\\Users\\you\\projects, where your code is. `cclean clean` takes the build folders in it."},
  {"path":"C:\\Users\\you\\ai","kind":"folder","bytes":2000,"why_not":null},
  {"path":"C:\\Users\\you\\notes.txt","kind":"file","bytes":500,"why_not":null}]}
```

With `--files`, the biggest files at any depth, from `--min-size 100M` on. A size is bytes or an integer with `K`, `M` or `G`. `--min-size` without `--files` is a usage error. Here `--min-size 1K --limit 2`:

```json
{"folder":"C:\\Users\\you","min_bytes":1024,"total_matches":4,"skipped_dirs":0,"files":[
  {"path":"C:\\Users\\you\\old-videos\\trip\\beach.mp4","bytes":9000,"why_not":null},
  {"path":"C:\\Users\\you\\projects\\new\\target\\n.bin","bytes":4000,"why_not":"It lies in C:\\Users\\you\\projects, where your code is. `cclean clean` takes the build folders in it."}]}
```

### explore delete
`cclean explore delete <path>...` moves the named files and folders to the Recycle Bin, always after a yes (see [Approval](#approval)); `cclean plan explore delete <path>...` only saves what that would do. A path is relative to the current folder or full, without wildcards. Of two paths where one lies in the other only the outer one stays. There is no admin prompt, and `run`, `check` and `clean` never take the target `explore`; naming it there is a usage error.

The answer is [asked](#asked), exit 3:

```json
{"asked":{"plan":"p2","state":"waiting","items":[{"target":"explore","path":"C:\\Users\\you\\old-videos","bytes":12000,"approval":"ask","reason":"It goes to the Recycle Bin."}],"window":"none"}}
```

The run of it, from `history r1`. `recycled_bytes` is what went to the bin. It is never part of `freed_bytes`: the space is free only after `cclean clean recycle-bin`. `undo` of such a run is a usage error that says that Windows restores the files from the bin.

```json
{"run":"r1","plan":"p2","state":"done","started_at_ms":1798563272277,"ended_at_ms":1798563272297,"freed_bytes":0,"items":[{"target":"explore","path":"C:\\Users\\you\\old-videos","result":"done","freed_bytes":0,"recycled_bytes":12000,"error":null}]}
```

**Refused**, for the path itself, for anything in it and for a folder that holds it:
- `vault`, `.ssh`, `Pictures`, `Documents` and `Desktop` in the user profile, the Windows folder, `Windows.old` and both Program Files folders;
- cclean's own program, plans and runs; `WinGet\Packages` and `Package Cache`;
- AI model files that `ai-models` lists, and folders of installed apps and of their uninstallers;
- `projects` and `worktrees` in the user profile;
- all of a git work tree, wherever it is: what has a `.git`, folder or file, or lies below a folder that has one, also files that git ignores or does not track; `.git` itself and a folder that holds one. When that cannot be seen, it is refused;
- `.exe` and `.dll` files below `%USERPROFILE%\ai`.

**Refused as a whole**, while what is in them can go: the user profile, `AppData` with `Local`, `LocalLow` and `Roaming`, `%PROGRAMDATA%`, `Downloads`, `Music`, `Videos`, and the tool folders that [Leftovers](#leftovers) never take, such as `.claude` and `.cargo`.

Refused too: a drive, the folders above the user profile, other profiles, `$Recycle.Bin`, `System Volume Information`, a link or what is reached through one, what a cloud service manages, a name with a colon or with a dot or space at its end, and a folder in which something cannot be read.

**The Recycle Bin has to take it**, because Windows can delete for good what its bin cannot take: a fixed local drive whose bin is on, a size below the limit of that bin, and no path of 260 characters or more. Any doubt refuses. It is checked before the yes and again before the move. With a moved state folder everything is refused.

A refused path is a usage error (exit 2) for the whole call, and the message names the path and the reason, with the command that fits when there is one:

```json
{"error":{"code":"usage","message":"\"C:\\Users\\you\\ai\\models\\drop.gguf\": It is an AI model. `cclean clean ai-models --item <path>` deletes a model."}}
```

## AI models
Model files are looked for under `%USERPROFILE%` in `ai`, `.ollama\models`, `.cache\basalt`, `.cache\huggingface` and `.cache\torch`: files ending in `.gguf`, `.ggml`, `.basalt`, `.safetensors`, `.bin`, `.pt`, `.pth`, `.ckpt`, `.onnx` or `.h5`, and the weight blobs of Ollama and HuggingFace. `.exe` and `.dll` files, links, `.venv`, `.git` and `node_modules` are left out.

- `run` and `clean` without a target never take a model. Each model is named with `--item <path>` (repeatable), or picked by number by a person in a terminal. Without either, `ai-models` is a usage error.
- A **launcher** is a `.bat`, `.cmd` or `.ps1` file under `%USERPROFILE%\ai` that names a model file. When a deleted model has one, it is repointed to `--repoint-to <model>`, else to the one model that is left. With none or several left, that model fails and stays. The old launcher is saved to `<launcher>.bak` first. A launcher names a model only by its whole file name: `model.gguf` is not found in `small-model.gguf`. A file name inside a longer quoted command, such as `cmd /c "server -m model.gguf"`, is not found either; that launcher is neither listed nor changed. When the model cannot be deleted, its launchers get their old text again.

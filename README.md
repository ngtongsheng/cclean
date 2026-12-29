# cclean

Finds and clears the files that fill a Windows drive, such as caches, build output and big files, shows what fills a folder, removes installed programs you name, and turns off Windows ads, tips, tracking, Copilot, Recall, web results in Start and built-in Store apps you pick.

It also shows what starts with Windows and switches it off, empties the DNS, icon and thumbnail caches, runs three repairs of Windows, shows which programs use the memory and reports how the PC is doing.

It knows temp files, crash dumps, the caches of browsers, editors, npm, pnpm, pip, uv and Cargo, build output of projects, old installers, the Recycle Bin, the Windows Update cache, AI models, installed programs and what removed apps left behind. `cclean list` names them all.

## Install
`bash scripts/install.sh`

Builds `cclean`, installs it for the current user (`cargo install --path . --locked`) and copies the agent skill to `~/.claude/skills/cclean` and `~/.agents/skills/cclean` when those folders exist.

## The app
Run `cclean` in a terminal. It opens a full-screen app with the free space of your drive and this menu:

| Row | What you do there |
|---|---|
| Clean | Tick caches, temp files and build output; open a row to tick single items |
| Explore | Walk through folders by size; tick files and folders to move to the Recycle Bin |
| Apps | Remove programs, then their leftovers |
| Debloat | Turn off Store apps, ads, tracking and AI |
| Optimise | Empty caches of Windows, run repairs |
| Startup | Switch what starts at sign-in |
| Memory | See running programs and close some |
| Status | See how the PC is doing |
| History | See earlier runs, undo one, answer what waits |

| Key | What it does |
|---|---|
| Up, Down, PageUp, PageDown, Home, End | Move or scroll |
| Enter | Open a menu row; in a list, review what is ticked |
| Space | Tick or clear |
| Right | Open a row of Clean, or a folder in Explore |
| Esc, Left | Go back; in Explore up a folder |
| `f` | Explore: folders or the biggest files |
| `u` | Explore, at its first folder: go above it |
| `?` | Say why |
| `y` | In the review: do it |
| `/` | Apps: filter by name |
| `r` | Explore, Status, Memory: read again |
| `u` | A run in History: undo it |
| `l` | After removing an app: its leftovers |
| `q` | Quit, from the menu |
| Ctrl+C | Quit, except while something is changed |

The last line always names the keys that work now. Nothing is changed before the review and its `y`. The window needs at least 60 columns and 15 rows. Agents do not use the app; they use the commands.

## Commands
| Command | What it does |
|---|---|
| `cclean check [target...]` | Shows what takes space; changes nothing |
| `cclean run` | Cleans all that is free |
| `cclean clean [target...]` | Cleans the named targets |
| `cclean apps` | Lists the programs that can be removed; changes nothing |
| `cclean apps remove <app>...` | Removes the named programs with their own uninstallers, after your yes |
| `cclean plan run`, `cclean plan clean [target...]`, `cclean plan apps remove <app>...` | Saves what would be done; changes nothing |
| `cclean status` | Says how the PC is doing and which command helps; changes nothing |
| `cclean startup [off\|on <name>...]` | Lists what starts with Windows; switches named entries, after your yes |
| `cclean optimise [id...]` | Empties small caches; named repairs run after your yes |
| `cclean memory [close <app>...]` | Lists programs by memory; asks named ones to close, after your yes |
| `cclean debloat [id...]` | Lists the Windows extras; with ids turns them off, after your yes |
| `cclean undo <run>` | Puts back the settings, Store apps, startup and autostart entries a run changed |
| `cclean apply <plan>` | Does what a saved plan says |
| `cclean answer <plan>` | Asks again about a plan that waits for a yes |
| `cclean history [run\|plan]` | Shows earlier runs and what became of a question |
| `cclean list` | Names the targets |
| `cclean explore [folder] [--files]` | Lists what fills a folder, or its biggest files; changes nothing |
| `cclean explore delete <path>...` | Moves the named files and folders to the Recycle Bin, after your yes |

Every command takes `--json`. Items are `free` (safe caches, build output of 7 days or older) or need your yes. In a terminal you get a `[y/N]` question. When an agent or script asks, a small window opens where you type `yes` or `no`, and the caller does not wait. Items that need admin rights run after one Windows prompt. This guards against mistakes, not against a hostile program on your account. Cleaning deletes for good; only `explore delete` moves to the Recycle Bin, where Windows restores. `undo` brings back no file. Targets, approval, JSON documents and exit codes: [docs/contract.md](docs/contract.md).

[examples/nightly-clean/](examples/nightly-clean/) is a nightly clean for aautomation; you start it by hand until aautomation has time starts.

## Development
- `cargo run -- check` builds and runs the check
- `bash scripts/check.sh` runs format, lint and tests
- `bash scripts/smoke.sh` builds the release binary and exercises it in a temporary home
- `bash scripts/audit.sh` checks dependencies for known security problems (needs network)

A test home sets `CCLEAN_HOME`, with `LOCALAPPDATA`, `APPDATA` and `USERPROFILE` inside it. `CCLEAN_HOME` alone moves only cclean's own state, not the folders that get cleaned.

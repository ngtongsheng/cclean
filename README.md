# cclean

Finds and clears the files that fill a Windows drive, such as caches, build output and big files, removes installed programs you name, and turns off Windows ads, tips, tracking, Copilot, Recall, web results in Start and built-in Store apps you pick.

It also shows what starts with Windows and switches it off, empties the DNS, icon and thumbnail caches, runs three repairs of Windows, shows which programs use the memory and reports how the PC is doing.

It knows temp files, crash dumps, the caches of browsers, editors, npm, pnpm, pip, uv and Cargo, build output of projects, old installers, the Recycle Bin, the Windows Update cache, AI models, installed programs and what removed apps left behind. `cclean list` names them all.

## Install
`bash scripts/install.sh`

Builds `cclean`, installs it for the current user (`cargo install --path . --locked`) and copies the agent skill to `~/.claude/skills/cclean` and `~/.agents/skills/cclean` when those folders exist.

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
| `cclean big [path...]` | Lists big files |

Every command takes `--json`. Items are `free` (safe caches, build output of 7 days or older) or need your yes. In a terminal you get a `[y/N]` question. When an agent or script asks, a small window opens where you type `yes` or `no`, and the caller does not wait. Items that need admin rights run after one Windows prompt. This guards against mistakes, not against a hostile program on your account. Deleting is permanent; `undo` brings back no deleted file. Targets, approval, JSON documents and exit codes: [docs/contract.md](docs/contract.md).

## Development
- `cargo run -- check` builds and runs the check
- `bash scripts/check.sh` runs format, lint and tests
- `bash scripts/smoke.sh` builds the release binary and exercises it in a temporary home
- `bash scripts/audit.sh` checks dependencies for known security problems (needs network)

A test home sets `CCLEAN_HOME`, with `LOCALAPPDATA`, `APPDATA` and `USERPROFILE` inside it. `CCLEAN_HOME` alone moves only cclean's own state, not the folders that get cleaned.

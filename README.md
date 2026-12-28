# cclean

Finds and clears the files that fill a Windows drive, such as caches, build output and big files.

## Install
`bash scripts/install.sh`

Builds `cclean`, installs it for the current user (`cargo install --path . --locked`) and copies the agent skill to `~/.claude/skills/cclean` and `~/.agents/skills/cclean` when those folders exist.

## Commands
| Command | What it does |
|---|---|
| `cclean check [target...]` | Shows what takes space; changes nothing |
| `cclean run` | Cleans all that is free |
| `cclean clean [target...]` | Cleans the named targets |
| `cclean plan run`, `cclean plan clean [target...]` | Saves what would be done; changes nothing |
| `cclean apply <plan>` | Does what a saved plan says |
| `cclean history [run]` | Shows earlier runs |
| `cclean list` | Names the targets |
| `cclean big [path...]` | Lists big files |

Every command takes `--json`. Items are `free` (safe caches, build output of 7 days or older) or need your yes, which only a person at the terminal can give. Deleting is permanent. Targets, approval, JSON documents and exit codes: [docs/contract.md](docs/contract.md).

## Development
- `cargo run -- check` builds and runs the check
- `bash scripts/check.sh` runs format, lint and tests
- `bash scripts/smoke.sh` builds the release binary and exercises it in a temporary home
- `bash scripts/audit.sh` checks dependencies for known security problems (needs network)

A test home sets `CCLEAN_HOME`, `LOCALAPPDATA` and `USERPROFILE`. `CCLEAN_HOME` alone moves only cclean's own state, not the folders that get cleaned.

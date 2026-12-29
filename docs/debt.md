# Debt
One row per shortcut taken on purpose.

| What | Why | When to fix |
|---|---|---|
| Links inside `node_modules` are never removed, so a pnpm project keeps empty folders and links after a clean, and the item still says `done` | The rule from the clean engine never deletes a link, also not the link itself | When the owner agrees to remove links inside build output without following them |
| A launcher that names a model inside a longer quoted command (`cmd /c "server -m model.gguf"`) is not found, so it still names the model after the delete | The rewrite replaces whole quoted texts; the old match broke such a command | When a launcher on the PC is written that way |
| The hidden target `admin-test` opens `HKLM\SOFTWARE` for writing and changes nothing | The way to admin rights needs a harmless test by the owner | Remove it once the owner test of an admin item has passed |
| `check` sometimes lists only part of `ai-models` (26 of 41, `skipped_dirs` 1), also in builds before loop 6 of the cleanup work | Suspected, unconfirmed: the 1 s busy timeout of `jwalk` runs out while the shared rayon pool is full | When it shows again, or in the next loop that touches the scan |

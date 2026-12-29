# Debt
One row per shortcut taken on purpose.

| What | Why | When to fix |
|---|---|---|
| Links inside `node_modules` are never removed, so a pnpm project keeps empty folders and links after a clean, and the item still says `done` | The rule from the clean engine never deletes a link, also not the link itself | When the owner agrees to remove links inside build output without following them |
| A launcher that names a model inside a longer quoted command (`cmd /c "server -m model.gguf"`) is not found, so it still names the model after the delete | The rewrite replaces whole quoted texts; the old match broke such a command | When a launcher on the PC is written that way |
| The hidden target `admin-test` opens `HKLM\SOFTWARE` for writing and changes nothing | No real target needs admin rights yet, and the way to them needs a harmless test by the owner | Loop 6 removes it once a real admin target works |

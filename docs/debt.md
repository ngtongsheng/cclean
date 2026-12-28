# Debt
One row per shortcut taken on purpose.

| What | Why | When to fix |
|---|---|---|
| Links inside `node_modules` are never removed, so a pnpm project keeps empty folders and links after a clean, and the item still says `done` | The rule from the clean engine never deletes a link, also not the link itself | When the owner agrees to remove links inside build output without following them |

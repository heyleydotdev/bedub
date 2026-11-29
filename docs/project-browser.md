# Project Browser (v1)

Entry screen of Bedub. Premiere-Pro-like structure, minimal behavior.

## Layout

- Left rail: "New Project" name field + Create button, then a search field and sort selector (Last modified / Name A–Z).
- Main area: grid of project cards — name, last modified date.

## Behavior

- Create: name from the rail field, trimmed; empty name does nothing.
- Card click: opens the project's Editor (same window, Back returns) and bumps `updated_at`.
- Context menu on a card: Rename (inline field on the card; Enter commits, Esc cancels) and Delete (card becomes "Delete <name>? Cancel/Delete" in place).
- Search is a live case-insensitive substring match on the name. Sort default: Last modified, newest first.

## Storage

- One folder per project under the OS app-data dir (`%APPDATA%/Bedub/projects/<id>/` on Windows), each holding `project.json`.
- `<id>` is generated from the creation time in milliseconds; it never changes, so rename never moves files.
- `project.json` fields: `id`, `name`, `created_at`, `updated_at` (Unix epoch milliseconds), and `script` (the ordered Script lines, absent in files written before Scripts existed). Voices and models are not stored yet.
- "Last modified" is shown relative (`just now`, `5m ago`, `3h ago`, `2d ago`); no absolute date formatting yet.

## Out of scope (v1)

Open Project dialog, thumbnails, tags/filters by voice or model, multi-window, themes.

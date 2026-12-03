# Project Browser (v1)

Entry screen of Bedub. Premiere-Pro-like structure, minimal behavior.

## Layout

- Top bar: Projects heading with count, then a search field, sort selector (Last modified / Name A–Z) and Create button.
- Main area: grid of project cards — name, last modified date.
- New Project dialog: name and location fields, Browse… (native folder picker), Cancel / Create.

## Behavior

- Create opens the New Project dialog with the name preselected: `Untitled N`, one past the highest `Untitled N` already in use. Typing replaces the whole name; Esc leaves the dialog without typing.
- Location defaults to the app-data projects folder (shown in full) and must be an existing absolute folder. A location that is missing shows the error in the dialog and keeps it open.
- Enter or Create saves the project; Esc, Cancel or a click on the scrim closes the dialog. Create is greyed out while the trimmed name is empty. Tab swaps between name and location.
- Card click: opens the project's Editor (same window, Back returns) and bumps `updated_at`.
- Context menu on a card: Rename (inline field on the card; Enter commits, Esc cancels) and Delete (card becomes "Delete <name>? Cancel/Delete" in place).
- Search is a live case-insensitive substring match on the name. Sort default: Last modified, newest first.
- Escape or a click outside the search field blurs it; the query stays and keeps filtering until edited.

## Storage

- One folder per project, each holding `project.json`: under the OS app-data dir (`%APPDATA%/Bedub/projects/<id>/` on Windows) unless the user picked another location in the dialog, in which case `<location>/<id>/`.
- Non-default locations are remembered in `%APPDATA%/Bedub/locations.json`, so the Browser lists projects from every chosen location together. Projects already in the default folder need no migration.
- `<id>` is generated from the creation time in milliseconds (bumped if that id is taken); it never changes, so rename never moves files.
- `project.json` fields: `id`, `name`, `created_at`, `updated_at` (Unix epoch milliseconds), and `script` (the ordered Script lines, absent in files written before Scripts existed). Voices and models are not stored yet.
- "Last modified" is shown relative (`just now`, `5m ago`, `3h ago`, `2d ago`); no absolute date formatting yet.

## Out of scope (v1)

Open Project dialog, thumbnails, tags/filters by voice or model, multi-window, themes.

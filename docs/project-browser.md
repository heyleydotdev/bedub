# Project Browser (v1)

Entry screen of Bedub. Premiere-Pro-like structure, minimal behavior.

## Layout

- Page header: Projects title with count, then the search field (muted magnifier,
  `Search…` placeholder), the sort selector (Last modified / Name A–Z) and New Project.
- Main area: grid of project cards — name, last modified date.
- New Project dialog: name and location fields, Browse… (native folder picker), Cancel / Create.

## Navigation

- The title bar has Back and Forward chevrons between the app name and the title-bar menus.
  Alt+Left / Alt+Right and the mouse's back/forward buttons navigate the same way from
  anywhere in the window.
- They move through visited screens: Project Browser, Editor and Settings page.
  Opening a Project or the Settings page, and closing a Project are new navigations; a new
  navigation clears the Forward trail.
- Back and Forward save the Script before leaving the Editor; a Project deleted since it
  was visited is skipped.

## Behavior

- Create opens the New Project dialog with the name preselected: `Untitled N`, one past the highest `Untitled N` already in use. Typing replaces the whole name; Esc leaves the dialog without typing.
- Location defaults to the app-data projects folder (shown in full) and must be an existing absolute folder. A location that is missing shows the error in the dialog and keeps it open.
- Enter or Create saves the project; Esc, Cancel or a click on the scrim closes the dialog. Create is greyed out while the trimmed name is empty. Tab swaps between name and location.
- Card click: opens the project's Editor (same window, Back returns) and bumps `updated_at`.
- Context menu on a card: Edit and Delete, separated by a divider.
- Edit opens the Edit Project dialog with the name prefilled and selected. Enter or Save renames; Cancel, Esc or a click outside closes without saving; Save is greyed out while the trimmed name is empty; a failed save shows in the dialog.
- Delete opens an alert naming the project and warning that its files are permanently deleted. Cancel takes focus; confirming removes the folder and the card, and a failure shows on the Browser.
- Search is a live case-insensitive substring match on the name. Sort default: Last modified, newest first.
- Escape or a click outside the search field blurs it; the query stays and keeps filtering until edited.

## Storage

- One folder per project, each holding `project.json`: under the OS app-data dir (`%APPDATA%/com.heyleydotdev.bedub/projects/<id>/` on Windows) unless the user picked another location in the dialog, in which case `<location>/<id>/`.
- Non-default locations are remembered in `%APPDATA%/com.heyleydotdev.bedub/locations.json`, so the Browser lists projects from every chosen location together. Projects already in the default folder need no migration.
- `<id>` is generated from the creation time in milliseconds (bumped if that id is taken); it never changes, so rename never moves files.
- `project.json` fields: `id`, `name`, `created_at`, `updated_at` (Unix epoch milliseconds), and `script` (the ordered Script lines, absent in files written before Scripts existed). Each line is `{ text, start_ms, end_ms, voice }`; files from before timed lines store strings, which load as text-only lines. Voices and models are not stored at the Project level yet.
- "Last modified" is shown relative (`just now`, `5m ago`, `3h ago`, `2d ago`); no absolute date formatting yet.
- There is no migration from the old `%APPDATA%\Bedub` folder; existing data there stays untouched until moved manually.

## Out of scope (v1)

Open Project dialog, thumbnails, tags/filters by voice or model, multi-window, themes.

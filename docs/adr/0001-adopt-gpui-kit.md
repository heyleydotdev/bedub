# 0001 — Adopt GPUI Kit as the component library

## Status

Accepted.

## Context

Bedub's UI was hand-built on GPUI: a bespoke text field with caret, selection, drag and
scroll handling, hand-drawn dialog and context menu overlays, and a root keyboard handler
routing keys by editing state. That code is the largest and least tested part of the app,
and it re-implements behaviour a component library already provides.

## Decision

Depend on `gpui-kit = "0.12"` and use it for the whole interface: `Label`, `Button`,
`Input`, `Textarea`, `Dialog`, `PopupMenu` dropdowns, `context_menu`, and the kit theme.
No bespoke text input or overlay rendering remains; the only app-level keys are Tab
between the New Project fields, Escape blurring the search field, Ctrl+W closing the
Project, and Alt+Left / Alt+Right for Back and Forward.

The title bar's File, Edit and Help menus are dropdown triggers rather than the kit's
application-installed `AppMenuBar`. Each trigger builds its dropdown when it opens, which
keeps the menus reliable while the page changes and lets the dropdown panels set their own
minimum width. The items still come from one menu definition.

`gpui-kit` re-exports GPUI and pins its own published snapshot of it (`gpui-pre`, exact
versions) rather than tracking Zed's `main`. The app therefore depends on `gpui-kit`
alone; the previous `gpui` and `gpui_platform` git dependencies are removed. Code keeps
`use gpui_kit::*` and components through `gpui_kit::component`.

The Script is edited as one `Textarea`. The Script's stored shape is unchanged: lines are
derived from the text and trimmed on save. Line numbers and Tab-between-lines are dropped
because nothing depends on them yet.

_Superseded by [0005](0005-timed-script-lines.md): the Script is now a list of timed,
voiced lines._

## Consequences

- Roughly a third of `app.rs` (the custom field and key handler) is deleted.
- Accessibility (AccessKit roles, names and states) comes from the components.
- GPUI is frozen at `gpui-kit`'s pinned snapshot. Upgrading GPUI means upgrading Kit. Do not
  add a direct `gpui` dependency, and do not enable `gpui-fast` without migrating the whole
  graph.
- Theme choices belong to Kit; the app's old hard-coded palette constants are gone.
- The Script was written shortly after typing pauses, and flushed on Back and on window
  close. _Superseded by [0005](0005-timed-script-lines.md): it is now written when a line
  is committed._

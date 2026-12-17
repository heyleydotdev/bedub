# Coding Standards

Baseline conventions for this repository. The shared floor, not a framework playbook — the
stack is Rust + GPUI (a desktop app), so web/React/API conventions do not apply here.

## Principles

1. **Readability first.** Code is read more than written. Names carry the meaning; comments
   only explain what the code cannot.
2. **KISS.** The simplest thing that works. No premature optimisation, no clever code.
3. **DRY.** One implementation of a rule. If the same shape appears twice, extract it.
4. **YAGNI.** Build what the ticket needs. No options, abstractions or hooks for a future
   nobody has asked for.

## Model vs view

- Validation, defaults and path rules live in the tested model (`Store`); a GPUI event handler
  only wires input to a model call. Check this before reviewing UI state.

## Menus

- A conditional menu item's disabled state comes from a named `can_*` predicate on the
  menu state; the menu builder only calls predicates and never computes availability
  inline.
- An unavailable item stays visible and disabled, so the menu keeps a stable shape and
  still shows what the app can do.
- Capture what availability depends on when the trigger is pressed, and build the panel
  from that state when it opens. The panel must not reuse items captured by the previous
  render, which can show stale focus or Project state.
- Edit items follow the focused field's capabilities. Cut needs an editable field with a
  copyable selection; Copy needs a copyable selection, so it stays enabled in a read-only
  field; Paste needs an editable field and never reads the clipboard to decide; Undo and
  Redo need an editable field; Select All needs text that is not already all selected.
- Undo and Redo stay enabled on an empty history because the kit exposes no history query;
  record that limitation as a `shortcut:` note on their predicate.

## Naming

- Names describe what a thing is or does: `visible_projects`, `open_project`,
  `confirm_delete`, not `vp`, `handle`, `tmp`.
- Functions are verb phrases (`create_project`), types are nouns (`Project`, `Store`).
- Test names are sentences describing the behaviour:
  `query_matches_any_part_of_a_name_case_insensitively`.

## Immutability

- Take `&T` / `&[T]` unless ownership is needed; return borrowed data where the caller already
  owns it (e.g. `visible_projects` returns `Vec<&Project>`).
- Mutate only what must change. GPUI event handlers take `&mut self` by design; that is the
  boundary, not an excuse to mutate broadly.
- Prefer producing a new value over editing one in place when both are equally simple.

## Error Handling

- Fallible operations return `Result<T, String>` and the message is shown to the user. A design
  standard may make a specific refusal silent (the Editor's composer); the domain still returns
  the message.
- Never swallow an error on the path that writes or destroys user data. `let _ =` is for
  genuinely irrelevant results only.
- Unreadable or corrupt saved data is skipped rather than crashing the screen.

## Comments

- Comment the why, one line. No restating the code.
- Known limitation with a planned upgrade path:
  `// shortcut: <the limit>, <when to upgrade>`.
- Public items get a `///` line saying what they guarantee.

## Constants

- No bare magic numbers in logic; name them (`MAX_RETRIES`, `DEBOUNCE_DELAY_MS`).
- Colours and values reused within a view live as constants at the top of the view module.
  A one-off size used once may stay inline.

## Design standards

Read `DESIGN_STANDARDS.md`. To generate, refine, shorten or audit it, use the `design-standards` skill.

## Tests

- Test behaviour through public seams, not private helpers or rendering internals.
- Arrange / Act / Assert, one behaviour per test.
- Expected values come from the spec or a worked example, never recomputed the way the code
  computes them.
- Assert what the user can observe: which Projects, in what order, with what names.

## Smells to reject

- **Mysterious name** — rename it; if no honest name exists, the design is unclear.
- **Duplicated code** — extract the shared shape.
- **Feature envy** — move the logic to the data it reaches into.
- **Primitive obsession** — a primitive standing in for a domain concept gets a small type.
- **Repeated switches** — the same `match` on the same type in several places.
- **Speculative generality** — delete parameters, traits and hooks nothing calls.
- **Long function / deep nesting** — split, and prefer early returns.

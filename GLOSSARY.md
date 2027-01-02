# Bedub

Desktop app for producing TTS (text-to-speech) audio from written material, using AI voice models. This glossary covers the dubbing project domain.

## Language

**Project**:
The user-facing unit of work in Bedub: one piece of material being dubbed, with its own settings and output. Has a display name that need not be unique.
_Avoid_: File, document, session, workspace

**Project Browser**:
The app's entry screen: create a project, search and sort existing projects, open one.
_Avoid_: Home screen, start screen, dashboard, launcher

**Page header**:
The band under the title bar that names the screen and holds its controls: search, filters,
sort, the main action and the more-actions menu. Each screen has one: the Project Browser
shows "Projects", the Editor the Project name, Settings the selected section, and Logs
"Logs".
_Avoid_: Page title bar, toolbar, top bar

**Project name**:
The human-readable label shown in the Project Browser. Freely editable and not an identifier; two projects may share one.
_Avoid_: Title, filename

**Project location**:
The folder the user chose to hold a Project's files. Projects from every location are listed together in the Project Browser.
_Avoid_: Path, directory, save location

**Close Project**:
Saving the Script, ending work on the open Project and returning to the Project Browser.
_Avoid_: Back, close file, close window

**Exit**:
Quitting the app, as distinct from closing a Project.
_Avoid_: Quit project, close

**Back and Forward**:
Moving between screens without explicitly closing a Project. In History mode they walk every visited screen; in Project Browser mode Back returns to the Project Browser and Forward returns to the screen left before that Back. Escape only dismisses a page to the screen underneath.
_Avoid_: Close Project, browser navigation

**Script**:
A Project's material to be dubbed, as an ordered list of lines. Written in the Editor and saved into the Project.
_Avoid_: Text, document, transcript

**Script line**:
One timed unit of speech in a Script, spoken by one **Voice**. Positional: a line has no identity of its own.
_Avoid_: Subtitle, cue, paragraph, row, entry

**Subtitle file**:
An external timed-text file (SubRip `.srt` today) whose cues can become Script lines. It belongs outside a Project until imported.
_Avoid_: Script, subtitle track

**Subtitle import**:
Reading a Subtitle file and turning its cues into Script lines, either replacing the current Project's Script or saving it and creating a new Project for the import. Settings > Editor can remember the choice.
_Avoid_: Upload, transcript import

**Editor**:
The screen where a Project's Script is written: the list of **Script lines** with a composer
for the next line pinned below it.
_Avoid_: Text view, writer, transcript view, subtitle editor

**Line dialog**:
The modal opened by a Script line's Expand action or by double-clicking the line: its standard scrollable dialog body
holds an unlabeled, spaced vertical form for the line's text, times and Voice, the shared **Player** with a leading
**Render line** control, and a shared alert area beneath the Player that shows either an **Overrun** warning, whose
close action fits its Timeframe, or the End-after-Start refusal as a kit error alert with no close action that clears
on a time edit or Voice choice; its footer offers Cancel and **Save Changes**.
_Avoid_: Expand dialog, details dialog, drawer, inspector

**Save Changes**:
The primary save action when editing an existing Script line in the Composer or Line dialog; the Composer's action for
a new line reads Add line instead.
_Avoid_: Update, Save, Apply, Submit

**Script row control**:
One of the 28px circular ghost icon controls at the right end of a Script line's row: Play/Stop, Render line and
Expand. Its progress ring sits at the button edge and shows only while that control's playback or render is active.
_Avoid_: Row button, toolbar icon, action button

**Loaded line**:
The Script line whose values are loaded into the Composer for editing, shown selected in the Editor list; Add line
becomes Save Changes while one is loaded.
_Avoid_: Active line, current line, selected line

**Composer**:
The Editor's single rounded box for writing the next Script line: the line's text at the top,
with its Start, End and Voice below. It adds a line at the bottom, or updates the line it was
loaded from.
_Avoid_: Input, form, chat box, editor box

**Script line draft**:
The unsaved text, Start, End and Voice of one Script line being written or edited. The
Composer holds one for the next line or a Loaded line; the Line dialog holds one for the line
it edits.
_Avoid_: Edit buffer, form state, draft line

**Unsaved draft**:
A Script line draft in the Composer or Line dialog whose text, Start, End or Voice differs
from the loaded line or new-line defaults it started with.
_Avoid_: Dirty field

**Transliteration**:
Writing Sinhala by typing the Latin letters its sounds suggest ("Singlish"), which Bedub turns
into Unicode Sinhala as the user types. Follows the Sipon phonetic convention.
_Avoid_: Phonetic font, conversion, IME, Singlish input

**Sinhala text field**:
A text field holding Sinhala speech text: the Composer, the Line dialog's text field and the
Test voice dialog's text field. Each shows a `සිං`/`EN` Input mode toggle.
_Avoid_: Input, textarea, text box

**Input mode**:
Whether a Sinhala text field transliterates typed Latin into Sinhala or inserts the Latin as
typed. Every Sinhala text field shows a `සිං`/`EN` toggle, and all share one remembered Input mode.
_Avoid_: Keyboard, layout, language

**Player**:
The shared audio panel used by Test voice and the Line dialog: a focusable muted panel with a visible focus ring, a
curved 56-point waveform (a faint full curve under a foreground played prefix), a 28px circular Play/Pause button (and,
in the Line dialog, a leading 28px Render line button), a seek slider and mono times. Dragging the seek slider pauses
playback and releasing seeks, resuming only if playback was running.
_Avoid_: Audio widget, transport control, waveform box

**Player shortcut**:
Unmodified Space toggles Play/Pause and unmodified Left/Right seek back or forward 5 seconds in a **Player** that is
focused or playing; text fields keep their keys, and an inactive player ignores them.
_Avoid_: Hotkey, keybinding, media key

**Model**:
A speech-synthesis model Bedub can run locally: one Voice, its ONNX network and its config, taken from the Model catalogue. Its identity is the assets repository the app downloads it from; the upstream Hugging Face repository is provenance. Downloading a Model stores its files on the user's machine.
_Avoid_: Checkpoint, weights, model file, upstream repository

**Model catalogue**:
The fixed, app-defined set of Models the Models section lists. Only Models in the catalogue can be downloaded.
_Avoid_: Model store, repository list

**Model colour**:
A Model's fixed identity colour, shown as a dot beside its name in the Model catalogue and Voice selectors and as the
colour of the badge naming it on Script lines. A Model that is not downloaded keeps the colour dimmed; a Voice naming no
catalogue Model has none.
_Avoid_: Voice colour, tag colour, random colour

**Voice**:
The speaker a Model speaks with. Today each Model has exactly one Voice; a Model may later carry several.
_Avoid_: Model, speaker file, preset

**Synthesis**:
Running a Voice's Model over text to produce audio. Works offline once the Model is downloaded.
_Avoid_: Inference, generation, run the model

**Render**:
Producing Script audio with each line's Voice: a Render line, the Editor's Render action,
or a Force re-render. One Synthesis or one Test voice Take is not a Render.
_Avoid_: Export, batch synthesis, generate

**Render line**:
Producing one Script line's audio by synthesising its text with its Voice and writing that
line's WAV into the Project.
_Avoid_: Single render, single-line synthesis, preview

**Render action**:
The Editor header's **Render** action: rendering every Script line with a usable Voice that
does not yet have rendered audio, in order, and writing one WAV per line into the Project.
Lines without a usable Voice are skipped, and existing audio is kept.
_Avoid_: Render all, Re-render all, batch render, export, generate all

**Force re-render**:
Running the Render action on every Script line with a usable Voice, including lines that
already have rendered audio, replacing each line's WAV as it finishes. A failed or cancelled
line keeps its previous WAV.
_Avoid_: Re-render all, retry, regenerate

**Timeframe**:
A Script line's Start-to-End span. End is never edited before Start; raising Start past End
moves End up with it. A line has a Timeframe only when End follows Start. Untimed lines have
none. Playback and Export trim a line's rendered audio to its Timeframe.
_Avoid_: Slot, window, interval

**Time field drag speed**:
How far one pixel of horizontal drag moves the pressed Start or End time segment, as a
multiplier chosen in Settings > Editor (0.25×, 0.5×, 1×, 2×, 4×; default 1× = one unit per
pixel). It applies to the Composer and the Line dialog. Invalid or non-finite stored values
snap to the nearest allowed stop, with NaN falling back to 1×.
_Avoid_: Drag threshold, scrub speed, sensitivity

**Overrun**:
Rendered audio longer than its line's Timeframe. The Script line marks Expand as a warning
and the Line dialog alerts to it with a warning whose close action fits the Timeframe to the
audio. Both the warning and yellow Expand clear as soon as the draft End fits, before
saving. Playback and Export still trim the audio to the Timeframe.
_Avoid_: Too long, overflow, clipping

**Rendered**:
A Script line has rendered audio: a readable WAV in the Project for its current text and
Voice. Changing the line's text or Voice makes it not rendered; changing its times does
not. Rendered audio may Overrun its Timeframe and stays Rendered.
_Avoid_: Done, complete, cached

**Export dialog**:
The modal the Editor's Export action opens: it names the Project, shows how many Script
lines are rendered, and saves the rendered lines as one audio file. It holds the screen
while a save prompt or an encode runs.
_Avoid_: Render page, queue, progress screen

**Export**:
One audio file made from the Project's rendered Script lines joined in Script order with a
short silence between them, saved as WAV or MP3 wherever the user chooses. Lines that are
not rendered are left out.
_Avoid_: Mixdown, download, render

**Test voice**:
The Models section action that opens a dialog for synthesising arbitrary Sinhala text with a downloaded Model and playing the result in the dialog, proving the Model runs.
_Avoid_: Preview, sample, test run

**Take**:
One finished Test voice generation: the audio the dialog's player holds. The dialog keeps only the latest Take; earlier WAVs remain on disk.
_Avoid_: Result, render, job

**Settings page**:
The screen holding the app's settings, opened from File > Settings: a sidebar of Settings
sections beside the selected section's content.
_Avoid_: Preferences, options, dashboard, control panel

**Settings section**:
One entry in the Settings page's sidebar. The sections name app-wide settings; Models is
the Model catalogue.
_Avoid_: Tab, panel, subpage

**Models section**:
The Settings section listing the Model catalogue, where a Model is downloaded and deleted.
Started downloads report progress and offer pause, resume, retry and cancel in the Download
queue.
_Avoid_: Models page, Model store, downloads screen

**Model info**:
A read-only dialog listing a Model's repository, size and metadata, opened from a Model
card's options menu.
_Avoid_: Model detail page, settings

**Download queue**:
The Model downloads still in progress, paused, failed or being removed, with their state and
progress, shown in the title bar's popover. Finished downloads leave the queue.
_Avoid_: Downloads page, transfers, jobs

**Download error**:
The cause a failed Model download reports in a dialog opened from its card.
_Avoid_: Log, failure page

**Synthesis error**:
The cause a failed Synthesis reports inline in the Test voice dialog.
_Avoid_: Log, failure page

**Cancel**:
Stopping an unfinished Model download and removing the files it stored.
_Avoid_: Stop, abort, remove

**Delete**:
Removing a downloaded Model's files from the machine.
_Avoid_: Uninstall, remove

**Removing**:
The interval between asking to remove a Model's downloaded files and their being gone; the
Model shows this state until it ends.
_Avoid_: Deleting, cleaning up

**App data**:
Bedub's per-user data folder, `%APPDATA%\com.heyleydotdev.bedub`, holding Projects, the
Project location index, Models, Synthesis output, settings and Logs. There is no migration
from the former `%APPDATA%\Bedub` folder; existing data there must be moved manually.
_Avoid_: Save folder, cache, config dir

**Release**:
A published version of Bedub on GitHub Releases: its Windows setup installer and checksum
file, with the matching Changelog section as release notes.
_Avoid_: Build, version, update

**Update**:
A newer Release than the version running: Bedub checks GitHub Releases at startup and every
four hours while running, and offers an Update when a newer stable Release carries an
installer and checksum file.
_Avoid_: Upgrade, patch, download

**Update trigger**:
The title bar's refresh control immediately before the Download queue trigger and the
window controls, shown only while an Update is available. It opens the Update dialog.
_Avoid_: Update button, notification badge, upgrade icon

**Update dialog**:
The modal opened by the Update trigger: it names the newer version, shows its Release notes,
and offers Later and Update. Update downloads the installer with progress, verifies its
checksum and size, saves the Script, starts the installer and exits so the installer can
relaunch Bedub; downloading and installing lock the dialog, and failures stay inline with
Retry.
_Avoid_: Updater, download window, patch dialog

**Changelog**:
The record of what each Release changed, kept newest first in the repository and bundled
into the app.
_Avoid_: Release history, news feed, updates list

**Changelog page**:
The screen opened from Help > Changelog that shows the bundled Changelog offline.
_Avoid_: What's new dialog, release notes page

**Installer**:
The per-user Windows setup program built for a Release: it installs `bedub.exe` and the
DirectML runtime under the user's Programs folder, adds a Start Menu shortcut and
uninstaller, replaces an installed version in place without touching user data, and on
interactive uninstall asks whether to delete Bedub's Projects, Models, settings and logs.
_Avoid_: Updater, package, portable zip

**Title-bar menu**:
One of the File, Edit and Help menus in the app's title bar: a trigger and the panel of
app-wide actions it opens. Its contents and availability depend on whether a Project is
open and on the capabilities of the text field focused when the trigger was pressed, not
on the current screen.
_Avoid_: Menu bar, application menu, top menu, dropdown

**Menu availability**:
Whether a Title-bar menu item can act right now. File items follow the open Project; Edit
items follow the focused field's editability, selection and text, captured when the trigger
was pressed; Settings, Logs, Exit and About are always available. An unavailable item stays
visible but disabled.
_Avoid_: Enabled state, menu state, greyed state

**Screen focus**:
The one element the screen on show gives focus to: the editor composer's text field in the
Editor, the page itself in Settings, and nothing in the Project Browser. Leaving a screen
drops the focus it held, so no hidden field stays the target of typing or Edit items.
_Avoid_: Last focused, stale focus, global focus

**Navigation history**:
The trail of visited screens the title bar's Back and Forward chevrons move through.
_Avoid_: Breadcrumbs, stack

**Log**:
The record of events that happened while Bedub ran, kept across restarts so a problem can
be understood after the fact.
_Avoid_: Console, output, diagnostics

**Log entry**:
One event in the Log: when it happened, its level, its source, and what happened.
_Avoid_: Line, message, row

**Log source**:
The part of Bedub a Log entry came from: the app itself, a Project, a Model download, or a Synthesis.
_Avoid_: Category, module, target

**Trace**:
A developer-only stream of structured events and spans emitted while Bedub runs, kept out
of the Log.
_Avoid_: Log, debug log, console

**Logs page**:
The screen, opened from Help > Logs, that shows the Log newest first and filters it by
level, source and text.
_Avoid_: Console, debug panel, diagnostics screen

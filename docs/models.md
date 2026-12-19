# Models section (v1)

The Model catalogue: download the Sinhala speech Models Bedub can run.

Downloads go to `<app-data>/com.heyleydotdev.bedub/models/<repository>/` (APPDATA on Windows,
`~/.local/share` elsewhere) and survive restarts. There is no migration from the old
`%APPDATA%\Bedub` folder; Models stored there must be moved manually.

## Layout

- The Settings page's 48px header band in the title bar's colour: a `Models` heading only.
- A responsive grid of Model cards on the Project Browser's column math, with a 280px
  minimum because a card carries more, capped at four columns. Cards size to their content;
  the tags section has no fixed height.
- Card: voice name preceded by the Model's 8px identity-colour dot (Sanjaya blue `#60a5fa`,
  Roshan emerald `#34d399`, Nipunika pink `#f472b6`, Sanuki amber `#fbbf24`), Hugging Face
  repository, wrapping chips (`Male`/`Female`, `Sinhala`, `VITS · 22 kHz`, `MPL-2.0`), then
  a split `DropdownButton` pinned to the bottom-right.
  The card has no progress bar or status line.
- Model dots are 8px circles beside the visible name: in Models card titles, before the
  selected Voice in the closed Composer and Line dialog selectors, and beside each option in
  both Voice menus. A Voice matching no catalogue Model renders without a dot; `None` and
  missing Voices show no coloured dot.
- The split button's action half follows the state: `Download`, `Pause` or `Resume` with
  the same circular progress, `Retry`, or a disabled `Downloaded`. Its caret opens the
  Model options menu.
- The title bar ends with a window-control-sized Download queue button whose icon colour
  carries the queue's state; its popover lists every unfinished download.

## Behaviour

- File > Settings opens the Settings page; its Models section shows the catalogue. The Script
  is saved first; an open Project stays open, so Back returns to the Editor, otherwise to
  the Project Browser. The title bar's Back chevron or Escape does the same.
- The Model options menu always offers `Model Info`, which opens a dialog with the Voice's
  repository, size, gender, language, architecture and licence.
- A Downloaded Model's menu offers `Test voice` after `Model Info`. It is disabled while
  that Model's Synthesis job is queued, loading, generating or cancelling. It opens a dialog
  prefilled with the sample sentence; `Generate` synthesises the edited Sinhala text. The
  field transliterates Singlish as it is typed, and its `සිං`/`EN` toggle shares the
  remembered Input mode with the Editor composer. The
  Text label's row carries the status on its right: `Waiting for another voice…`, `Loading
  the model…`, `Generating audio…`, then `Done`, or `Cancelling…` / `Cancelled` after a
  cancel. An idle dialog shows no status. The player is always visible but inactive until a
  Take exists: waveform, play/pause, seek slider and elapsed/total time, with a flat
  waveform and `0:00 / 0:00` while it has nothing to play. Generation
  writes a timestamped WAV under `<app-data>/com.heyleydotdev.bedub/synthesis/<Voice>/` but does not open it;
  `Open file` does. A failure sits below the text field with the cause in a Geist Mono box
  and the previous take still plays; the Log gets one Error entry under the Synthesis source.
  Real audio output is verified manually on a machine with an output device; automated tests
  never open a sound device.
- While a Test voice job is queued, loading, generating or cancelling, Escape, the backdrop
  and the dialog's header X do nothing. `Cancel` asks the worker to stop the load or
  inference; the dialog unlocks only after the worker confirms `Cancelled`, and a cancelled
  job writes no file.
- States: Not downloaded → Downloading → Paused → Downloaded, plus Failed.
  - Not downloaded: `Download`.
  - Downloading: `Pause`, with the circular progress still showing; the menu offers Cancel.
  - Paused: `Resume`, with the same circular progress; the menu and the Download queue
    offer Cancel.
  - Downloaded: the action is a disabled `Downloaded`; the menu offers `Test voice` and
    Delete.
  - Failed: `Retry`; a warning icon button before the split button opens a `Downloading
    <Voice> failed` dialog with the cause in a Geist Mono code box. The menu offers Cancel;
    the queue also offers Retry.
- Downloads run independently, several at once. Cancel forgets the local copy.
- Delete asks for confirmation in an alert dialog, naming the Model and its size.
- What is on disk is the state: all files present at their expected sizes means Downloaded;
  a leftover partial file means Paused; nothing means Not downloaded. A partial download
  reappears in the Download queue as Paused after a restart.

## Download queue

- The trigger appears only while a download is Downloading, Paused or Failed. Finished
  downloads leave the popover, and the trigger disappears once none remain.
- The popover's title is the static word `Downloads`; there is no count or byte summary.
- Rows are separated by dividers and list only unfinished downloads, in catalogue order.
  Each row carries the Model name, icon-only controls, the full progress bar, and a
  `text_xs` line under it: bytes downloaded of the total on the left and the percentage on
  the right. A paused bar turns amber and a failed bar red; there is no status text.
- Controls: Pause and Cancel while downloading, Resume and Cancel while paused, Retry and
  Cancel when failed, each with tooltips and accessible names. Retry stays in sync with the
  Model card.
- The trigger's icon is blue while anything downloads, red if any failed, and amber if any
  paused.

## The downloader

- Each Model downloads three files from its pinned Hugging Face commit: the weights
  checkpoint, its config and `romanizer.py`. The README, the launcher script and
  requirements are not downloaded.
- Files stream into `<file>.part` and resume with an HTTP Range request from the bytes
  already on disk; this works after Pause, Retry, a restart and a failed attempt.
- When a file finishes, its size is checked; the weights' SHA-256 is also checked against
  the Hugging Face LFS hash. Only then is the part renamed into place. A mismatch discards
  the part and fails the download with the reason.
- Pause stops the worker at the next chunk and keeps the parts. Resume starts a new
  worker that continues them with a Range request. Retry continues after a failure.
  Cancel stops the worker and deletes the Model's folder.
- One worker thread per Model; all started Models transfer in parallel. The app polls
  progress every 100 ms while a worker is running.

## Out of scope (v1)

Choosing the models folder, a concurrency limit, stored-size accounting, search and
filters, hardware compatibility checks, queued scheduling, and accurate speed or ETA
measurement.

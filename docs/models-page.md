# Models (v1)

The Model catalogue: download the Sinhala speech Models Bedub can run. UI only; the
downloader is a mock.

## Layout

- The Editor's 48px header band in the title bar's colour: Models heading with the
  catalogue count.
- A responsive grid of Model cards on the Project Browser's column math, with a 280px
  minimum because a card carries more, capped at four columns.
- Card: voice name, Model info button, Hugging Face repository, wrapping chips
  (`Male`/`Female`, `Sinhala`, `VITS · 22 kHz`, `MPL-2.0`), then a full-width progress bar
  with its status line beneath, then the state's actions pinned to the bottom-right.
- The title bar ends with a download queue button: a dot shows the queue's state and its
  popover lists every started download with a summary and per-Model progress.

## Behaviour

- File > Models opens the page. The Script is saved first; an open Project stays open, so
  Back returns to the Editor, otherwise to the Project Browser. The title bar's Back
  chevron or Escape does the same.
- The info button opens a dialog with the Voice's repository, size, gender, language,
  architecture and licence. Close dismisses it.
- States: Not downloaded → Downloading → Paused → Downloaded, plus Failed.
  - Not downloaded: Download.
  - Downloading: Pause, Cancel.
  - Paused: Resume, Cancel.
  - Downloaded: a Downloaded mark and Delete.
  - Failed: Retry, Cancel.
- Downloads run independently, several at once. Cancel forgets the local copy.
- Delete asks for confirmation in an alert dialog, naming the Model and its size.
- Nothing is stored: restarting the app returns every row to Not downloaded.

## Download queue

- Lists every Model whose download has been started, with a one-line summary of the
  downloading count and aggregate bytes, then one progress row per Model.
- The title-bar dot is blue while anything downloads, red if any failed, amber if any
  paused, green when every started download finished, and absent before anything starts.
- The popover is read-only; pause, resume and cancel stay on the Models page.

## The mock downloader

- In memory only, no network and no disk writes.
- 80 MB/s, ticks every 100 ms.
- Each Model's first attempt fails at around 60%, so the Failed and Retry UI is reachable;
  Retry resumes and finishes.

## Out of scope (v1)

Real downloading, persistence across restarts, search and filters, choosing the models
folder, stored-size accounting, hardware compatibility checks, queued scheduling, and
accurate speed or ETA measurement.

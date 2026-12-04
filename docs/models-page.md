# Models (v1)

The Model catalogue: download the Sinhala speech Models Bedub can run. UI only; the
downloader is a mock.

## Layout

- Header: Back, Models heading with the catalogue count.
- Subtitle: "Sinhala voice models by Dialog Axiata and the University of Moratuwa,
  downloaded from Hugging Face."
- One row per Model: voice name, Hugging Face repository, chips (`Male`/`Female`,
  `Sinhala`, `VITS · 22 kHz`, size, `MPL-2.0`), then the state's actions.
- Downloading, Paused and Failed rows add a full-width progress bar with a status line
  under the name.

## Behaviour

- File > Models opens the page. The Script is saved first; an open Project stays open, so
  Back returns to the Editor, otherwise to the Project Browser. Escape does the same.
- States: Not downloaded → Downloading → Paused → Downloaded, plus Failed.
  - Not downloaded: Download.
  - Downloading: Pause, Cancel.
  - Paused: Resume, Cancel.
  - Downloaded: a Downloaded mark and Delete.
  - Failed: Retry, Cancel.
- Downloads run independently, several at once. Cancel forgets the local copy.
- Delete asks for confirmation in an alert dialog, naming the Model and its size.
- Nothing is stored: restarting the app returns every row to Not downloaded.

## The mock downloader

- In memory only, no network and no disk writes.
- 80 MB/s, ticks every 100 ms.
- Each Model's first attempt fails at around 60%, so the Failed and Retry UI is reachable;
  Retry resumes and finishes.

## Out of scope (v1)

Real downloading, persistence across restarts, search and filters, a Model detail view,
choosing the models folder, stored-size accounting, hardware compatibility checks, queued
downloads, and accurate speed or ETA measurement.

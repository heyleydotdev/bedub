# 0008 — Ship a per-user installer and update from GitHub Releases

## Status

Accepted.

## Context

Bedub is Windows x64 only and ships a statically linked ONNX Runtime plus a
`DirectML.dll` beside `bedub.exe`. There were no release artifacts, no changelog and no way
for users to learn that a newer version exists or install it without re-downloading the
project. Users also keep Projects, Models, settings and logs under the reverse-DNS folder
`%APPDATA%\com.heyleydotdev.bedub`, outside the install folder, so updates and uninstalls
must not silently destroy them and another Bedub cannot collide with them. There is no
migration from the old `%APPDATA%\Bedub` folder; existing local data there stays untouched
and must be moved manually.

## Decision

- Releases are GitHub Releases created by `.github/workflows/release.yml` when a `v*` tag
  is pushed; the workflow rejects a tag whose version differs from `Cargo.toml`. Assets are
  `bedub-<version>-windows-x64-setup.exe` and `SHA256SUMS.txt`; the release body is the
  matching `CHANGELOG.md` section.
- The installer is Inno Setup 6 (`installer/bedub.iss`): per-user, no elevation, installs
  `bedub.exe`, `DirectML.dll` and `LICENSE` to `%LOCALAPPDATA%\Programs\Bedub`, adds a Start
  Menu shortcut and uninstall entry. Silent setup replaces an installed copy and relaunches
  Bedub only when passed `/RESTARTAPP=1`. Interactive uninstall asks whether to delete
  `%APPDATA%\com.heyleydotdev.bedub`; default and silent uninstall keep user data.
- `CHANGELOG.md` is bundled at compile time. Help > Changelog opens an in-app Changelog page
  rendered by a small parser for headings, paragraphs and bullet lists; no Markdown
  dependency is added.
- Release builds check
  `GET https://api.github.com/repos/heyleydotdev/bedub/releases/latest` at startup and every
  four hours until a newer stable Release is found. Debug builds and tests never check.
  Drafts and prereleases are ignored. While an Update is available, the title bar shows an
  Update trigger beside the Download queue trigger.
- The Update dialog shows the Release notes with Later and Update. Update downloads the
  installer to the temp folder with progress, verifies its size and its SHA-256 from
  `SHA256SUMS.txt`, saves the Script, launches the installer with silent update flags and
  quits; the installer relaunches Bedub. Failures stay inline with Retry. Update check,
  download and install events log under the App Log source.
- Update check and download use the existing `ureq` and `sha2` dependencies. The installer
  build uses Inno Setup only in CI. Builds and installers stay unsigned and have no custom
  icon yet.

## Release checklist

1. Bump the version in `Cargo.toml`.
2. Add a matching `## <version> ` section to `CHANGELOG.md`.
3. Push the `v<version>` tag.
4. Verify the published GitHub Release carries the installer, `SHA256SUMS.txt` and the
   matching Changelog section.

## Considered Options

- **MSI/WiX**: native enterprise deployment, but a heavier authoring toolchain and MSI
  update/relaunch flows for no gain over Inno Setup's per-user EXE. Rejected.
- **Portable exe self-replacement**: downloads a new `bedub.exe`, renames the running one and
  restarts. Avoids an installer, but leaves `DirectML.dll` in-place handling, no Start Menu
  entry or uninstall entry, and more failure modes while files are locked. Rejected.
- **An update framework crate**: brings its own release manifest, signing assumptions or
  runtime. Rejected because the GitHub Releases API, `ureq` and `sha2` already cover the
  whole contract.
- **Link Help > Changelog to the GitHub page or fetch the changelog**: less local code, but
  requires a browser or network and shows future versions that the installed build does not
  contain. Rejected; the bundled page works offline and the Update dialog uses the release
  body for newer notes.
- **Check once every 24 hours**: fewer requests, but users who keep Bedub open would wait a
  day for an update notice. Every four hours while running was chosen instead.
- **Delete user data on uninstall by default**: removes leftovers, but is destructive.
  Rejected; the uninstaller offers deletion with No as the default, and silent uninstall
  keeps data.
- **Sign the installer and exe**: removes the SmartScreen prompt, but needs a certificate the
  project does not have. Deferred; checksum verification still protects update downloads.

## Consequences

- Every release tag must carry a matching `Cargo.toml` version and a `CHANGELOG.md` section;
  otherwise the release workflow fails before publishing.
- The installer must include `target/release/DirectML.dll` built by `ort-sys`; the workflow
  checks it exists before compiling the installer.
- The update check sends one unauthenticated GitHub API request at startup and every four
  hours while no update is offered; failures are logged as warnings and retried on the next
  interval. GitHub's unauthenticated rate limit is 60 requests per hour per IP, shared by
  users behind one NAT.
- Installing an update runs a silent per-user installer and restarts Bedub; a failed save of
  the Script aborts the update before the installer starts.
- Unsigned builds may show a SmartScreen prompt; there is no custom app or installer icon.
- Update availability resets on restart and is not persisted; the app re-checks at startup.

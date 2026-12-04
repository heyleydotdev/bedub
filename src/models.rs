//! The curated Model catalogue and the in-memory download state behind the Models page.
//! Nothing here touches the network or the disk.

use std::time::Duration;

const MIB: u64 = 1024 * 1024;

/// The speaker a Model speaks with. Today every Model has exactly one.
pub struct Voice {
    pub name: &'static str,
    pub female: bool,
}

/// One downloadable Model: a Hugging Face repository of a single Sinhala Voice.
pub struct Model {
    pub voice: Voice,
    pub repo: &'static str,
    /// The repository's weight file, in bytes.
    pub bytes: u64,
}

/// The language every Model in the catalogue speaks.
pub const LANGUAGE: &str = "Sinhala";
/// The architecture and sample rate every Model in the catalogue shares.
pub const ARCHITECTURE: &str = "VITS \u{00b7} 22 kHz";
/// The licence every Model in the catalogue is published under.
pub const LICENCE: &str = "MPL-2.0";

/// The Model catalogue, in page order.
pub static CATALOGUE: [Model; 4] = [
    Model {
        voice: Voice {
            name: "Sanjaya",
            female: false,
        },
        repo: "dialoglk/SinhalaVITS-TTS-M1",
        bytes: 997_726_134,
    },
    Model {
        voice: Voice {
            name: "Roshan",
            female: false,
        },
        repo: "dialoglk/SinhalaVITS-TTS-M2",
        bytes: 997_726_134,
    },
    Model {
        voice: Voice {
            name: "Nipunika",
            female: true,
        },
        repo: "dialoglk/SinhalaVITS-TTS-F1",
        bytes: 997_726_134,
    },
    Model {
        voice: Voice {
            name: "Sanuki",
            female: true,
        },
        repo: "dialoglk/SinhalaVITS-TTS-F2",
        bytes: 997_726_134,
    },
];

/// Rounds bytes to whole MiB the way the page shows sizes.
fn rounded_mb(bytes: u64) -> u64 {
    (bytes + MIB / 2) / MIB
}

/// Formats a byte count the way the page shows it.
pub fn format_mb(bytes: u64) -> String {
    format!("{} MB", rounded_mb(bytes))
}

/// Formats an aggregate byte count, switching to GB once it reads 1024 MB.
pub fn format_size(bytes: u64) -> String {
    let mib = rounded_mb(bytes);
    if mib >= 1024 {
        format!("{:.1} GB", mib as f64 / 1024.)
    } else {
        format!("{mib} MB")
    }
}

/// How often the mock downloader advances.
pub const TICK: Duration = Duration::from_millis(100);
/// Mock download speed, shared by the progress bytes and the speed label.
pub const SPEED_MB_PER_SEC: u64 = 80;
pub const SPEED_BYTES_PER_SEC: u64 = SPEED_MB_PER_SEC * MIB;
const TICK_BYTES: u64 = SPEED_BYTES_PER_SEC * TICK.as_millis() as u64 / 1000;
/// The mock downloader fails each Model's first attempt here, so Failed/Retry is reachable.
const FAIL_AT_PERCENT: u64 = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DownloadState {
    NotDownloaded,
    Downloading,
    Paused,
    Downloaded,
    Failed,
}

/// A Model's local copy, or the mock attempt to fetch it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Download {
    pub state: DownloadState,
    pub bytes: u64,
    failed_once: bool,
}

impl Default for DownloadState {
    fn default() -> Self {
        Self::NotDownloaded
    }
}

impl Download {
    pub fn start(&mut self) {
        if self.state == DownloadState::NotDownloaded {
            *self = Self {
                state: DownloadState::Downloading,
                ..Self::default()
            };
        }
    }

    pub fn pause(&mut self) {
        if self.state == DownloadState::Downloading {
            self.state = DownloadState::Paused;
        }
    }

    pub fn resume(&mut self) {
        if self.state == DownloadState::Paused {
            self.state = DownloadState::Downloading;
        }
    }

    pub fn retry(&mut self) {
        if self.state == DownloadState::Failed {
            self.state = DownloadState::Downloading;
        }
    }

    /// Forgets the local copy, mid-download or after it finished.
    pub fn cancel(&mut self) {
        *self = Self::default();
    }

    /// Advances a running download by one tick; returns whether it is still running.
    pub fn tick(&mut self, total: u64) -> bool {
        if self.state != DownloadState::Downloading || total == 0 {
            return false;
        }
        self.bytes = (self.bytes + TICK_BYTES).min(total);
        // shortcut: the mock fails once per Model, upgrade when the real downloader lands
        if !self.failed_once && self.bytes * 100 >= total * FAIL_AT_PERCENT {
            self.failed_once = true;
            self.state = DownloadState::Failed;
            return false;
        }
        if self.bytes >= total {
            self.state = DownloadState::Downloaded;
            return false;
        }
        true
    }

    pub fn percent(&self, total: u64) -> f32 {
        if total == 0 {
            0.
        } else {
            (self.bytes as f64 * 100. / total as f64) as f32
        }
    }

    pub fn eta_seconds(&self, total: u64) -> u64 {
        (total.saturating_sub(self.bytes) + SPEED_BYTES_PER_SEC - 1) / SPEED_BYTES_PER_SEC
    }

    /// The one-line status the Models page shows for this download.
    pub fn status_text(&self, total: u64) -> String {
        let done = format_mb(self.bytes);
        let total_text = format_mb(total);
        match self.state {
            DownloadState::Paused => format!("Paused \u{00b7} {done} of {total_text}"),
            DownloadState::Failed => {
                format!("Download failed \u{00b7} {done} of {total_text}")
            }
            DownloadState::Downloading => format!(
                "{done} of {total_text} \u{00b7} {SPEED_MB_PER_SEC} MB/s \u{00b7} {}s left",
                self.eta_seconds(total)
            ),
            // Not downloaded and downloaded both read as the size; keep the arms split so a
            // future state-specific readout cannot silently fall through here.
            DownloadState::NotDownloaded => total_text,
            DownloadState::Downloaded => total_text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOTAL: u64 = 100 * MIB;

    #[test]
    fn catalogue_lists_the_sinhala_voices_in_page_order() {
        let entries: Vec<_> = CATALOGUE
            .iter()
            .map(|model| (model.voice.name, model.repo))
            .collect();

        assert_eq!(
            entries,
            [
                ("Sanjaya", "dialoglk/SinhalaVITS-TTS-M1"),
                ("Roshan", "dialoglk/SinhalaVITS-TTS-M2"),
                ("Nipunika", "dialoglk/SinhalaVITS-TTS-F1"),
                ("Sanuki", "dialoglk/SinhalaVITS-TTS-F2"),
            ]
        );
    }

    #[test]
    fn aggregate_size_switches_to_gb_at_1024_mb() {
        assert_eq!(format_size(0), "0 MB");
        assert_eq!(format_size(1023 * MIB), "1023 MB");
        assert_eq!(format_size(1024 * MIB), "1.0 GB");
        assert_eq!(format_size(3991 * MIB), "3.9 GB");
    }

    #[test]
    fn first_attempt_fails_once_then_retry_finishes() {
        let mut download = Download::default();
        download.start();

        while download.tick(TOTAL) {}

        assert_eq!(download.state, DownloadState::Failed);
        assert!(download.percent(TOTAL) >= FAIL_AT_PERCENT as f32);
        let failed_at = download.bytes;

        download.retry();
        while download.tick(TOTAL) {}

        assert_eq!(download.state, DownloadState::Downloaded);
        assert_eq!(download.bytes, TOTAL);
        assert!(download.bytes > failed_at);
    }

    #[test]
    fn pause_freezes_progress_until_resume() {
        let mut download = Download::default();
        download.start();
        download.tick(TOTAL);
        let progress = download.bytes;

        download.pause();
        assert!(!download.tick(TOTAL));
        assert_eq!(download.state, DownloadState::Paused);
        assert_eq!(download.bytes, progress);

        download.resume();
        assert_eq!(download.state, DownloadState::Downloading);
        assert!(download.tick(TOTAL));
        assert!(download.bytes > progress);
    }

    #[test]
    fn cancel_returns_to_not_downloaded_with_no_bytes() {
        let mut download = Download::default();
        download.start();
        download.tick(TOTAL);

        download.cancel();

        assert_eq!(download.state, DownloadState::NotDownloaded);
        assert_eq!(download.bytes, 0);
        assert_eq!(download.percent(TOTAL), 0.);
    }

    #[test]
    fn status_text_covers_every_download_state() {
        let mut download = Download::default();
        assert_eq!(download.status_text(TOTAL), "100 MB");

        download.start();
        assert!(download.tick(TOTAL));
        assert_eq!(
            download.status_text(TOTAL),
            "8 MB of 100 MB \u{00b7} 80 MB/s \u{00b7} 2s left"
        );

        download.pause();
        assert_eq!(
            download.status_text(TOTAL),
            "Paused \u{00b7} 8 MB of 100 MB"
        );

        download.resume();
        while download.tick(TOTAL) {}
        assert_eq!(
            download.status_text(TOTAL),
            "Download failed \u{00b7} 64 MB of 100 MB"
        );

        download.retry();
        while download.tick(TOTAL) {}
        assert_eq!(download.status_text(TOTAL), "100 MB");
    }
}

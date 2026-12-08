//! The curated Model catalogue and the in-memory download state behind the Models section.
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

/// The Model catalogue, in catalogue order.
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

/// Rounds bytes to whole MiB the way the catalogue shows sizes.
fn rounded_mb(bytes: u64) -> u64 {
    (bytes + MIB / 2) / MIB
}

/// Formats a byte count the way the catalogue shows it.
pub fn format_mb(bytes: u64) -> String {
    format!("{} MB", rounded_mb(bytes))
}

/// How often the mock downloader advances.
pub const TICK: Duration = Duration::from_millis(100);
/// Mock download speed.
pub const SPEED_BYTES_PER_SEC: u64 = 80 * MIB;
const TICK_BYTES: u64 = SPEED_BYTES_PER_SEC * TICK.as_millis() as u64 / 1000;
/// The mock downloader fails each Model's first attempt here, so Failed/Retry is reachable.
const FAIL_AT_PERCENT: u64 = 60;
/// The cause the mock downloader reports when it fails.
const FAILURE: &str = "The connection was interrupted while downloading the model files.";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DownloadState {
    #[default]
    NotDownloaded,
    Downloading,
    Paused,
    Downloaded,
    Failed,
}

impl DownloadState {
    /// Whether the download still needs attention in the card menu or Download queue.
    pub fn is_unfinished(self) -> bool {
        matches!(self, Self::Downloading | Self::Paused | Self::Failed)
    }
}

/// A Model's local copy, or the mock attempt to fetch it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Download {
    pub state: DownloadState,
    pub bytes: u64,
    /// Why the last attempt failed, shown in the Model card's error dialog.
    pub error: Option<&'static str>,
    failed_once: bool,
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
            self.error = None;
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
            self.error = Some(FAILURE);
            return false;
        }
        if self.bytes >= total {
            self.state = DownloadState::Downloaded;
            self.error = None;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOTAL: u64 = 100 * MIB;

    #[test]
    fn catalogue_lists_the_sinhala_voices_in_catalogue_order() {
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
    fn first_attempt_fails_once_then_retry_finishes() {
        let mut download = Download::default();
        download.start();

        while download.tick(TOTAL) {}

        assert_eq!(download.state, DownloadState::Failed);
        assert!(download.percent(TOTAL) >= FAIL_AT_PERCENT as f32);
        assert_eq!(download.error, Some(FAILURE));
        let failed_at = download.bytes;

        download.retry();
        assert_eq!(download.error, None);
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
    fn percent_reports_the_completed_fraction() {
        let download = Download {
            bytes: 25 * MIB,
            ..Download::default()
        };

        assert_eq!(download.percent(TOTAL), 25.);
        assert_eq!(download.percent(0), 0.);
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
}

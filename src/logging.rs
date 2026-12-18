//! The app's Log: tracing events written as JSON Lines by `tracing-appender`,
//! rotated daily (UTC) and pruned to the last few days. A custom layer also feeds
//! the in-app Logs page; file writes run on `tracing-appender`'s worker thread.

use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Arc, Mutex, OnceLock,
    },
};

use serde::{Deserialize, Serialize};
use tracing::{
    field::{Field, Visit},
    Level as TracingLevel, Subscriber,
};
use tracing_appender::{
    non_blocking::{NonBlockingBuilder, WorkerGuard},
    rolling::{RollingFileAppender, Rotation},
};
use tracing_subscriber::{
    filter::{LevelFilter, Targets},
    fmt,
    layer::{Context, Layer, SubscriberExt as _},
    registry::LookupSpan,
};

/// The Log file prefix and suffix used by the rolling appender.
const PREFIX: &str = "bedub";
const SUFFIX: &str = "jsonl";
/// The rolling appender keeps at most this many daily files.
const KEEP_FILES: usize = 4;
/// How many entries the Logs page keeps in memory.
pub const RECENT_LIMIT: usize = 5_000;

/// How serious an entry is; the Logs page filters on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warn,
    Info,
}

impl Level {
    /// The spaced label the Logs page shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "Error",
            Self::Warn => "Warn",
            Self::Info => "Info",
        }
    }

    /// Position in the Logs page's level toggles.
    pub fn index(self) -> usize {
        match self {
            Self::Error => 0,
            Self::Warn => 1,
            Self::Info => 2,
        }
    }
}

/// The part of Bedub an entry came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    App,
    Project,
    Download,
    Synthesis,
}

impl Source {
    /// The label the Logs page shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Project => "Project",
            Self::Download => "Download",
            Self::Synthesis => "Synthesis",
        }
    }

    /// The value used for the `source` tracing field.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Project => "project",
            Self::Download => "download",
            Self::Synthesis => "synthesis",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "app" => Some(Self::App),
            "project" => Some(Self::Project),
            "download" => Some(Self::Download),
            "synthesis" => Some(Self::Synthesis),
            _ => None,
        }
    }
}

/// One recorded event. Ids, never names or Script text, may be attached.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    /// Milliseconds since the Unix epoch.
    pub time: i64,
    pub level: Level,
    pub source: Source,
    /// Redacted of the home folder when written.
    pub message: String,
    /// The Project id, when the event belongs to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The Model repo id, when the event belongs to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Entry {
    /// Builds an entry stamped with the current time.
    pub fn new(level: Level, source: Source, message: impl Into<String>) -> Self {
        Self {
            time: crate::project::now_millis() as i64,
            level,
            source,
            message: message.into(),
            project: None,
            model: None,
        }
    }

    /// Attaches the Project id the event belongs to.
    #[cfg(test)]
    pub fn project(mut self, id: impl Into<String>) -> Self {
        self.project = Some(id.into());
        self
    }

    /// Attaches the Model repo id the event belongs to.
    pub fn model(mut self, repo: impl Into<String>) -> Self {
        self.model = Some(repo.into());
        self
    }

    /// Whether this entry contains `query`, already lowercased.
    pub fn matches(&self, query: &str) -> bool {
        self.message.to_lowercase().contains(query)
            || self
                .project
                .as_deref()
                .is_some_and(|project| project.to_lowercase().contains(query))
            || self
                .model
                .as_deref()
                .is_some_and(|model| model.to_lowercase().contains(query))
    }

    /// Emits this entry through `tracing`; used where an operation collects entries
    /// before they are logged.
    pub fn emit(self) {
        let source = self.source.as_str();
        macro_rules! emit {
            ($level:ident) => {
                if let (Some(project), Some(model)) =
                    (self.project.as_deref(), self.model.as_deref())
                {
                    tracing::$level!(
                        source = source,
                        project = project,
                        model = model,
                        "{}",
                        self.message
                    );
                } else if let Some(project) = self.project.as_deref() {
                    tracing::$level!(source = source, project = project, "{}", self.message);
                } else if let Some(model) = self.model.as_deref() {
                    tracing::$level!(source = source, model = model, "{}", self.message);
                } else {
                    tracing::$level!(source = source, "{}", self.message);
                }
            };
        }
        match self.level {
            Level::Error => emit!(error),
            Level::Warn => emit!(warn),
            Level::Info => emit!(info),
        }
    }
}

static SUBSCRIBERS: OnceLock<Mutex<Vec<SyncSender<Entry>>>> = OnceLock::new();

/// The folder holding the Log files.
pub fn dir() -> PathBuf {
    crate::project::app_data_dir().join("logs")
}

/// Keeps a permissive global subscriber alive in tests so scoped test subscribers
/// never race with a no-op subscriber over tracing's callsite interest cache.
#[cfg(test)]
pub(crate) fn ensure_test_subscriber() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = tracing::subscriber::set_global_default(tracing_subscriber::registry());
    });
}

/// Builds a subscriber that captures Bedub events into Entries.
pub struct LogLayer {
    on_entry: Arc<dyn Fn(Entry) + Send + Sync>,
}

impl LogLayer {
    /// Creates a layer that hands each Info+ Bedub event to `on_entry`.
    pub fn new(on_entry: impl Fn(Entry) + Send + Sync + 'static) -> Self {
        Self {
            on_entry: Arc::new(on_entry),
        }
    }
}

#[derive(Default)]
struct SpanFields {
    source: Option<String>,
    project: Option<String>,
    model: Option<String>,
}

#[derive(Default)]
struct Fields {
    message: Option<String>,
    source: Option<String>,
    project: Option<String>,
    model: Option<String>,
}

impl Fields {
    fn set(&mut self, name: &str, value: String) {
        match name {
            "message" => self.message = Some(value),
            "source" => self.source = Some(value),
            "project" => self.project = Some(value),
            "model" => self.model = Some(value),
            _ => {}
        }
    }

    fn span_fields(&self) -> SpanFields {
        SpanFields {
            source: self.source.clone(),
            project: self.project.clone(),
            model: self.model.clone(),
        }
    }
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.set(field.name(), value.to_owned());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.set(field.name(), format!("{value:?}"));
    }
}

impl<S> Layer<S> for LogLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        if !attrs.metadata().target().starts_with("bedub") {
            return;
        }
        let mut fields = Fields::default();
        attrs.record(&mut fields);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(fields.span_fields());
        }
    }

    fn on_event(&self, event: &tracing::Event<'_>, ctx: Context<'_, S>) {
        if !event.metadata().target().starts_with("bedub") {
            return;
        }
        let level = match *event.metadata().level() {
            TracingLevel::ERROR => Level::Error,
            TracingLevel::WARN => Level::Warn,
            TracingLevel::INFO => Level::Info,
            _ => return,
        };
        let mut fields = Fields::default();
        event.record(&mut fields);
        let (mut source, mut project, mut model) = (fields.source, fields.project, fields.model);
        if let Some(span) = ctx.event_span(event) {
            for span in span.scope() {
                let extensions = span.extensions();
                let Some(span_fields) = extensions.get::<SpanFields>() else {
                    continue;
                };
                if source.is_none() {
                    source.clone_from(&span_fields.source);
                }
                if project.is_none() {
                    project.clone_from(&span_fields.project);
                }
                if model.is_none() {
                    model.clone_from(&span_fields.model);
                }
            }
        }
        let Some(source) = source.as_deref().and_then(Source::parse) else {
            return;
        };
        let message = fields.message.unwrap_or_default();
        (self.on_entry)(Entry {
            time: crate::project::now_millis() as i64,
            level,
            source,
            message: redact(&message),
            project,
            model,
        });
    }
}

/// Opens the Log and installs the global subscriber; keep the guard alive until exit.
pub fn init() -> Option<WorkerGuard> {
    let dir = dir();
    let writer: Box<dyn Write + Send> = match RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(PREFIX)
        .filename_suffix(SUFFIX)
        .max_log_files(KEEP_FILES)
        .build(&dir)
    {
        Ok(appender) => Box::new(RedactingWriter::new(appender)),
        Err(error) => {
            eprintln!("Could not open the Log: {error}");
            Box::new(io::sink())
        }
    };
    let (non_blocking, guard) = NonBlockingBuilder::default().finish(writer);
    let file_layer = fmt::layer()
        .json()
        .flatten_event(true)
        .with_current_span(false)
        .with_ansi(false)
        .with_writer(non_blocking)
        .with_filter(Targets::new().with_target("bedub", LevelFilter::INFO));
    let log_layer = LogLayer::new(broadcast);
    #[cfg(debug_assertions)]
    let dev_layer = fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_span_events(fmt::format::FmtSpan::NEW | fmt::format::FmtSpan::CLOSE)
        .with_filter(Targets::new().with_target("bedub", LevelFilter::DEBUG));
    #[cfg(debug_assertions)]
    let subscriber = tracing_subscriber::registry()
        .with(file_layer)
        .with(log_layer)
        .with(dev_layer);
    #[cfg(not(debug_assertions))]
    let subscriber = tracing_subscriber::registry()
        .with(file_layer)
        .with(log_layer);
    if let Err(error) = tracing::subscriber::set_global_default(subscriber) {
        eprintln!("Could not install the Log subscriber: {error}");
    }
    Some(guard)
}

/// Logs a panic through the same Log, then runs the previous hook.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|location| format!("{}:{}", location.file(), location.line()))
            .unwrap_or_else(|| "unknown location".to_owned());
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("panic");
        tracing::error!(source = "app", "Panic at {}: {}", location, message);
        previous(info);
    }));
}

/// The newest entries across every kept file, oldest first.
pub fn read_recent(dir: &Path, limit: usize) -> Vec<Entry> {
    if limit == 0 {
        return Vec::new();
    }
    let mut files: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(readable) => readable
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let name = path.file_name()?.to_str()?;
                (path.is_file()
                    && name.starts_with(&format!("{PREFIX}."))
                    && name.ends_with(&format!(".{SUFFIX}"))
                    && name != format!("{PREFIX}.{SUFFIX}"))
                .then_some(path)
            })
            .collect(),
        Err(_) => return Vec::new(),
    };
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    let mut entries = VecDeque::with_capacity(limit);
    for path in files {
        read_into(&path, limit, &mut entries);
    }
    entries.into()
}

fn read_into(path: &Path, limit: usize, entries: &mut VecDeque<Entry>) {
    let Ok(file) = File::open(path) else {
        return;
    };
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else {
            break;
        };
        let Some(entry) = parse_entry(&line) else {
            // A crash can leave one partial line; skip it and keep the rest.
            continue;
        };
        if entries.len() == limit {
            entries.pop_front();
        }
        entries.push_back(entry);
    }
}

fn parse_entry(line: &str) -> Option<Entry> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let time = value
        .get("timestamp")?
        .as_str()
        .and_then(|time| chrono::DateTime::parse_from_rfc3339(time).ok())?
        .timestamp_millis();
    let level = match value.get("level")?.as_str()? {
        "ERROR" => Level::Error,
        "WARN" => Level::Warn,
        "INFO" => Level::Info,
        _ => return None,
    };
    let spans = value.get("spans").and_then(serde_json::Value::as_array);
    let lookup = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                spans.and_then(|spans| {
                    spans.iter().rev().find_map(|span| {
                        span.get(key)
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned)
                    })
                })
            })
    };
    let message = value.get("message")?.as_str()?.to_owned();
    let source = Source::parse(lookup("source")?.as_str())?;
    Some(Entry {
        time,
        level,
        source,
        message,
        project: lookup("project"),
        model: lookup("model"),
    })
}

/// The platform program that opens a path with its default application.
#[cfg(target_os = "windows")]
const OPENER: &str = "explorer";
#[cfg(target_os = "macos")]
const OPENER: &str = "open";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const OPENER: &str = "xdg-open";

/// Reveals a Log folder in the platform file manager.
pub fn open_folder(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    open_file(folder)
}

/// Opens a file with the platform's default application for it.
pub fn open_file(file: &Path) -> io::Result<()> {
    Command::new(OPENER).arg(file).spawn().map(|_| ())
}

/// A live feed of entries written from now on; dropping the receiver ends it.
pub fn subscribe() -> Receiver<Entry> {
    let (sender, receiver) = mpsc::sync_channel(256);
    if let Ok(mut subscribers) = subscribers().lock() {
        subscribers.push(sender);
    }
    receiver
}

fn subscribers() -> &'static Mutex<Vec<SyncSender<Entry>>> {
    SUBSCRIBERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn broadcast(entry: Entry) {
    let Ok(mut subscribers) = subscribers().lock() else {
        return;
    };
    subscribers.retain(|subscriber| match subscriber.try_send(entry.clone()) {
        // shortcut: a full 256-entry buffer drops the entry from this page only; it is
        // still on disk and the page shows the newest 5,000. Raise or count the drops if
        // a burst above ~1,000 entries/s ever appears.
        Ok(()) | Err(TrySendError::Full(_)) => true,
        Err(TrySendError::Disconnected(_)) => false,
    });
}

/// Replaces the user's home folder with `~` in anything that may carry a path.
fn redact(message: &str) -> String {
    match home_dir() {
        Some(home) => redact_with(message, &home),
        None => message.to_owned(),
    }
}

fn home_dir() -> Option<String> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .filter(|home| !home.is_empty())
}

fn redact_with(message: &str, home: &str) -> String {
    let forward = home.replace('\\', "/");
    message.replace(home, "~").replace(&forward, "~")
}

/// Redacts the home folder from a serialized JSON line, including its escaped form.
fn redact_serialized(line: &str, home: &str) -> String {
    let escaped = home.replace('\\', "\\\\");
    let forward = home.replace('\\', "/");
    line.replace(&escaped, "~")
        .replace(home, "~")
        .replace(&forward, "~")
}

struct RedactingWriter<W> {
    inner: W,
    home: Option<String>,
    buffer: Vec<u8>,
}

impl<W: Write> RedactingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            home: home_dir(),
            buffer: Vec::new(),
        }
    }

    #[cfg(test)]
    fn with_home(inner: W, home: Option<String>) -> Self {
        Self {
            inner,
            home,
            buffer: Vec::new(),
        }
    }

    fn write_line(&mut self, line: &[u8]) -> io::Result<()> {
        let text = String::from_utf8_lossy(line);
        let text = match &self.home {
            Some(home) => redact_serialized(&text, home),
            None => text.into_owned(),
        };
        self.inner.write_all(text.as_bytes())
    }
}

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(buf);
        while let Some(pos) = self.buffer.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=pos).collect();
            self.write_line(&line)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.buffer.is_empty() {
            let line = std::mem::take(&mut self.buffer);
            self.write_line(&line)?;
        }
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bedub-log-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn log_layer_maps_levels_and_inherits_span_fields() {
        ensure_test_subscriber();
        let entries = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(LogLayer::new({
            let entries = Arc::clone(&entries);
            move |entry| entries.lock().unwrap().push(entry)
        }));
        tracing::subscriber::with_default(subscriber, || {
            let project = tracing::info_span!("project", source = "project", project = %"42");
            let _project = project.enter();
            let job = tracing::info_span!("job", model = %"repo");
            let _job = job.enter();
            tracing::warn!("Opened project");
            tracing::error!(source = "app", "Explicit source wins");
        });
        let entries = entries.lock().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].level, Level::Warn);
        assert_eq!(entries[0].source, Source::Project);
        assert_eq!(entries[0].project.as_deref(), Some("42"));
        assert_eq!(entries[0].model.as_deref(), Some("repo"));
        assert_eq!(entries[0].message, "Opened project");
        assert_eq!(entries[1].source, Source::App);
        assert_eq!(entries[1].project.as_deref(), Some("42"));
    }

    #[test]
    fn log_layer_ignores_lower_levels_and_missing_sources() {
        ensure_test_subscriber();
        let entries = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(LogLayer::new({
            let entries = Arc::clone(&entries);
            move |entry| entries.lock().unwrap().push(entry)
        }));
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!(source = "app", "not a Log level");
            tracing::trace!(source = "app", "not a Log level");
            tracing::info!("missing source");
            tracing::info!(source = "unknown", "unknown source");
            tracing::info!(source = "app", "kept");
        });
        let entries = entries.lock().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].message, "kept");
    }

    #[test]
    fn log_layer_uses_nearest_span_and_event_overrides() {
        ensure_test_subscriber();
        let entries = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(LogLayer::new({
            let entries = Arc::clone(&entries);
            move |entry| entries.lock().unwrap().push(entry)
        }));
        tracing::subscriber::with_default(subscriber, || {
            let outer = tracing::info_span!(
                "outer",
                source = "project",
                project = %"outer-project",
                model = %"outer-model"
            );
            let _outer = outer.enter();
            let inner = tracing::info_span!(
                "inner",
                source = "download",
                project = %"inner-project",
                model = %"inner-model"
            );
            let _inner = inner.enter();
            tracing::info!("inherited");
            tracing::info!(
                project = "event-project",
                model = "event-model",
                "overridden"
            );
        });
        let entries = entries.lock().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].source, Source::Download);
        assert_eq!(entries[0].project.as_deref(), Some("inner-project"));
        assert_eq!(entries[0].model.as_deref(), Some("inner-model"));
        assert_eq!(entries[1].project.as_deref(), Some("event-project"));
        assert_eq!(entries[1].model.as_deref(), Some("event-model"));
    }

    #[test]
    fn log_layer_redacts_home_folder_in_messages() {
        ensure_test_subscriber();
        let Some(home) = home_dir() else {
            return;
        };
        let entries = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(LogLayer::new({
            let entries = Arc::clone(&entries);
            move |entry| entries.lock().unwrap().push(entry)
        }));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(source = "app", "could not write {home}/Bedub");
        });
        let entries = entries.lock().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].message, "could not write ~/Bedub");
    }

    #[test]
    fn log_layer_broadcasts_to_live_feed() {
        ensure_test_subscriber();
        let receiver = subscribe();
        let subscriber = tracing_subscriber::registry().with(LogLayer::new(broadcast));
        let (message, expected) = match home_dir() {
            Some(home) => (
                format!("live at {home}/Bedub"),
                "live at ~/Bedub".to_owned(),
            ),
            None => ("live".to_owned(), "live".to_owned()),
        };
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(source = "app", project = "7", "{}", message);
        });
        let entry = receiver.try_recv().unwrap();
        assert_eq!(entry.level, Level::Info);
        assert_eq!(entry.source, Source::App);
        assert_eq!(entry.project.as_deref(), Some("7"));
        assert_eq!(entry.message, expected);
        drop(receiver);
        subscribers().lock().unwrap().clear();
    }

    #[test]
    fn read_recent_parses_tracing_json_and_skips_partial_lines() {
        let dir = temp_dir("read");
        fs::write(
            dir.join("bedub.jsonl"),
            "{\"timestamp\":\"2026-12-16T10:00:00.000Z\",\"level\":\"INFO\",\"message\":\"legacy\",\"source\":\"app\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("bedub.2026-12-17.jsonl"),
            "not json\n{\"timestamp\":\"2026-12-17T10:00:00.000Z\",\"level\":\"INFO\",\"message\":\"first\",\"source\":\"app\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("bedub.2026-12-18.jsonl"),
            "{\"timestamp\":\"2026-12-18T10:00:00.000Z\",\"level\":\"ERROR\",\"message\":\"second\",\"target\":\"bedub\",\"spans\":[{\"name\":\"job\",\"source\":\"synthesis\",\"model\":\"repo\"}]}\n",
        )
        .unwrap();

        let entries = read_recent(&dir, 10);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].message, "first");
        assert_eq!(entries[0].source, Source::App);
        assert_eq!(entries[1].message, "second");
        assert_eq!(entries[1].level, Level::Error);
        assert_eq!(entries[1].source, Source::Synthesis);
        assert_eq!(entries[1].model.as_deref(), Some("repo"));
        assert_eq!(entries[1].time, 1_797_588_000_000);

        let newest = read_recent(&dir, 1);
        assert_eq!(newest.len(), 1);
        assert_eq!(newest[0].message, "second");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_layer_writes_json_lines_read_back_with_span_context_and_redaction() {
        ensure_test_subscriber();
        let dir = temp_dir("file-layer");
        let appender = RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix(PREFIX)
            .filename_suffix(SUFFIX)
            .max_log_files(KEEP_FILES)
            .build(&dir)
            .unwrap();
        let (writer, guard) = NonBlockingBuilder::default().finish(RedactingWriter::with_home(
            appender,
            Some("C:\\Users\\max".to_owned()),
        ));
        let subscriber = tracing_subscriber::registry().with(
            fmt::layer()
                .json()
                .flatten_event(true)
                .with_current_span(false)
                .with_writer(writer)
                .with_filter(Targets::new().with_target("bedub", LevelFilter::INFO)),
        );
        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!(
                "synthesis",
                source = "synthesis",
                model = %"repo"
            );
            let _guard = span.enter();
            tracing::error!("failed in C:\\Users\\max\\Bedub");
        });
        drop(guard);

        let entries = read_recent(&dir, 10);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].level, Level::Error);
        assert_eq!(entries[0].source, Source::Synthesis);
        assert_eq!(entries[0].model.as_deref(), Some("repo"));
        assert_eq!(entries[0].message, "failed in ~\\Bedub");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn home_directory_is_redacted() {
        assert_eq!(
            redact_with(
                "could not write C:\\Users\\max\\Bedub\\logs",
                "C:\\Users\\max"
            ),
            "could not write ~\\Bedub\\logs"
        );
        assert_eq!(
            redact_with("could not open C:/Users/max/Bedub", "C:\\Users\\max"),
            "could not open ~/Bedub"
        );
        assert_eq!(
            redact_serialized(r#"{"message":"C:\\Users\\max\\Bedub"}"#, "C:\\Users\\max"),
            r#"{"message":"~\\Bedub"}"#
        );
    }

    #[test]
    fn search_matches_message_project_and_model() {
        let entry = Entry::new(Level::Info, Source::App, "Download failed")
            .project("1700000000000")
            .model("dialoglk/SinhalaVITS-TTS-M1");
        assert!(entry.matches("download"));
        assert!(entry.matches("1700000"));
        assert!(entry.matches("sinhalavits"));
        assert!(!entry.matches("missing"));
    }
}

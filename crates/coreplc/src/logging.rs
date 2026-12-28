use crate::config::{is_plc_name, LoggingConfig};
use chrono::{Days, Local, NaiveDate};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::future::Future;
use std::io::{self, Write};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::{error_span, info, warn, Instrument, Subscriber};
use tracing_subscriber::fmt::format::{DefaultFields, Format};
use tracing_subscriber::fmt::{self, MakeWriter};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter, Layer};

pub fn init_logging(config: &LoggingConfig, dir: &Path, name: &str) -> io::Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(&config.level));
    let json = config.format == "json";

    let mut layers = Vec::new();
    if config.file {
        let files = Mutex::new(LogFiles::open(dir, name)?);
        layers.push(layer(fmt::layer().with_ansi(false).with_writer(files), json));
    }
    layers.push(layer(fmt::layer(), json));
    tracing_subscriber::registry().with(filter).with(layers).init();
    Ok(())
}

tokio::task_local! {
    static PLC: Arc<str>;
}

pub async fn for_plc<F: Future>(name: Arc<str>, task: F) -> F::Output {
    let span = error_span!("connection", plc = &*name);
    PLC.scope(name, task.instrument(span)).await
}

fn layer<S, W>(layer: fmt::Layer<S, DefaultFields, Format, W>, json: bool) -> Box<dyn Layer<S> + Send + Sync>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    let layer = layer.with_timer(fmt::time::LocalTime::rfc_3339());
    if json {
        layer.json().with_span_list(false).boxed()
    } else {
        layer.boxed()
    }
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn file_name(name: &str, date: NaiveDate) -> String {
    format!("{name}.{date}.log")
}

struct LogFiles {
    dir: PathBuf,
    program: DailyFile,
    plcs: HashMap<Arc<str>, DailyFile>,
}

impl LogFiles {
    fn open(dir: &Path, program: &str) -> io::Result<Self> {
        let program = DailyFile::open(dir, program, today())?;
        Ok(Self { dir: dir.to_path_buf(), program, plcs: HashMap::new() })
    }

    fn file(&mut self, plc: Option<Arc<str>>) -> &mut DailyFile {
        let Some(plc) = plc else {
            return &mut self.program;
        };
        if !self.plcs.contains_key(&plc) {
            let name = format!("{}.{}", self.program.name, plc);
            if let Ok(file) = DailyFile::open(&self.dir, &name, today()) {
                self.plcs.insert(plc.clone(), file);
            }
        }
        self.plcs.get_mut(&plc).unwrap_or(&mut self.program)
    }
}

impl Write for LogFiles {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let plc = PLC.try_with(Arc::clone).ok();
        self.file(plc).write_on(today(), buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct DailyFile {
    dir: PathBuf,
    name: String,
    date: NaiveDate,
    file: File,
}

impl DailyFile {
    fn open(dir: &Path, name: &str, date: NaiveDate) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let file = OpenOptions::new().create(true).append(true).open(dir.join(file_name(name, date)))?;
        Ok(Self { dir: dir.to_path_buf(), name: name.to_string(), date, file })
    }

    fn write_on(&mut self, date: NaiveDate, buf: &[u8]) -> io::Result<usize> {
        if date != self.date {
            if let Ok(next) = Self::open(&self.dir, &self.name, date) {
                *self = next;
            }
        }
        self.file.write(buf)
    }
}

pub fn start_cleanup(dir: PathBuf, name: String, keep_days: NonZeroU32) {
    tokio::spawn(async move {
        let mut every_hour = tokio::time::interval(Duration::from_secs(3600));
        loop {
            every_hour.tick().await;
            let (dir, name) = (dir.clone(), name.clone());
            let _ = tokio::task::spawn_blocking(move || remove_old(&dir, &name, today(), keep_days)).await;
        }
    });
}

fn log_date(file: &str, program: &str) -> Option<NaiveDate> {
    let rest = file.strip_prefix(program)?.strip_prefix('.')?.strip_suffix(".log")?;
    let text = match rest.split_once('.') {
        Some((plc, date)) if is_plc_name(plc) => date,
        _ => rest,
    };
    text.parse().ok().filter(|date: &NaiveDate| date.to_string() == text)
}

fn remove_old(dir: &Path, program: &str, today: NaiveDate, keep_days: NonZeroU32) {
    let Some(oldest) = today.checked_sub_days(Days::new(keep_days.get().into())) else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let date = entry.file_name().to_str().and_then(|file| log_date(file, program));
        let is_old = date.is_some_and(|date| date < oldest);
        if is_old && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            match fs::remove_file(entry.path()) {
                Ok(()) => info!("Deleted old log file: {}", entry.path().display()),
                Err(e) => warn!("Failed to delete old log file {}: {}", entry.path().display(), e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("coreplc-{}-{}", std::process::id(), name));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn files(&self) -> Vec<String> {
            let mut names: Vec<_> =
                fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn writes_one_file_per_day_and_appends_after_restart() {
        let dir = TempDir::new("daily");
        let logs = dir.0.join("logs");
        let mut file = DailyFile::open(&logs, "coreplc-server", day("2026-12-31")).unwrap();
        file.write_on(day("2026-12-31"), b"a\n").unwrap();
        file.write_on(day("2027-01-01"), b"b\n").unwrap();
        file.write_on(day("2027-01-01"), b"c\n").unwrap();
        file.write_on(day("2026-12-31"), b"d\n").unwrap();
        drop(file);
        let mut file = DailyFile::open(&logs, "coreplc-server", day("2027-01-01")).unwrap();
        file.write_on(day("2027-01-01"), b"e\n").unwrap();

        let read = |date: &str| fs::read_to_string(logs.join(format!("coreplc-server.{date}.log"))).unwrap();
        assert_eq!(read("2026-12-31"), "a\nd\n");
        assert_eq!(read("2027-01-01"), "b\nc\ne\n");
        assert_eq!(fs::read_dir(&logs).unwrap().count(), 2);
    }

    #[tokio::test]
    async fn each_plc_has_its_own_file() {
        let dir = TempDir::new("plcs");
        let mut files = LogFiles::open(&dir.0, "coreplc-server").unwrap();
        files.write_all(b"all\n").unwrap();
        for name in ["press1", "line2", "press1"] {
            let line = format!("{name}\n");
            for_plc(name.into(), async { files.write_all(line.as_bytes()).unwrap() }).await;
        }
        fs::create_dir(dir.0.join(format!("coreplc-server.blocked.{}.log", today()))).unwrap();
        for_plc("blocked".into(), async { files.write_all(b"blocked\n").unwrap() }).await;

        let read = |name: &str| fs::read_to_string(dir.0.join(format!("{name}.{}.log", today()))).unwrap();
        assert_eq!(read("coreplc-server"), "all\nblocked\n");
        assert_eq!(read("coreplc-server.press1"), "press1\npress1\n");
        assert_eq!(read("coreplc-server.line2"), "line2\n");
    }

    #[test]
    fn keeps_writing_to_the_old_file_when_a_new_one_cannot_be_created() {
        let dir = TempDir::new("blocked");
        let mut file = DailyFile::open(&dir.0, "coreplc-server", day("2026-12-31")).unwrap();
        fs::create_dir(dir.0.join("coreplc-server.2027-01-01.log")).unwrap();
        file.write_on(day("2027-01-01"), b"a\n").unwrap();
        assert_eq!(fs::read_to_string(dir.0.join("coreplc-server.2026-12-31.log")).unwrap(), "a\n");
    }

    #[test]
    fn deletes_only_its_own_old_files() {
        let dir = TempDir::new("cleanup");
        let old = [
            "coreplc-server.2020-01-01.log",
            "coreplc-server.2026-11-21.log",
            "coreplc-server.press1.2026-11-21.log",
        ];
        let kept = [
            "important.log",
            "plc.2020-01-01.log",
            "coreplc-server.2020-01-01.log.bak",
            "coreplc-server.2020-1-1.log",
            "coreplc-server.2026-11-22.log",
            "coreplc-server.2026-12-22.log",
            "coreplc-server.2030-01-01.log",
            "coreplc-server.Press1.2020-01-01.log",
            "coreplc-server.a.b.2020-01-01.log",
            "coreplc-server.log",
            "coreplc-server.press1.2026-11-22.log",
            "coreplc-server.press1.log",
            "coreplc-server2.2020-01-01.log",
        ];
        for name in old.iter().chain(&kept) {
            fs::write(dir.0.join(name), "x").unwrap();
        }
        fs::create_dir(dir.0.join("coreplc-server.2020-01-02.log")).unwrap();

        remove_old(&dir.0, "coreplc-server", day("2026-12-22"), NonZeroU32::new(30).unwrap());
        let mut expected: Vec<&str> = kept.to_vec();
        expected.push("coreplc-server.2020-01-02.log");
        expected.sort();
        assert_eq!(dir.files(), expected);

        remove_old(&dir.0.join("none"), "coreplc-server", day("2026-12-22"), NonZeroU32::MIN);
        remove_old(&dir.0, "coreplc-server", day("2026-12-22"), NonZeroU32::MAX);
        assert_eq!(dir.files().len(), expected.len());
    }
}

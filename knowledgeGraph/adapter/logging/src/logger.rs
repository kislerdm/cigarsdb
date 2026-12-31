//! The logger and its outputs.

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use serde::Serialize;
use serde_json::Value;
use time::UtcDateTime;

use crate::config::Level;
use crate::{Config, Error};

/// The attributes of a message, logged as `attrs`.
pub type Attrs = HashMap<String, Value>;

/// Logs messages as jsonl: one JSON object per line with `timestamp`, `kind`, `name`, `gitSha`,
/// `runID`, `level`, `msg`, and `attrs` if the caller provides them.
///
/// The `level` of the [`Config`] selects the messages that are logged. The levels are not ordered
/// by severity as in other loggers:
///
/// | `level`          | [`info`](Self::info) | [`debug`](Self::debug) | [`error`](Self::error) |
/// |------------------|----------------------|------------------------|------------------------|
/// | `INFO` (default) | logged               | logged                 | logged                 |
/// | `DEBUG`          | dropped              | logged                 | logged                 |
/// | `ERROR`          | dropped              | dropped                | logged                 |
///
/// `ERROR` lines go to stderr, `INFO` and `DEBUG` lines to stdout. The file at `logPath` gets all
/// logged lines too.
///
/// Logging never fails a call: a line that an output does not take is dropped for that output,
/// and reported on stderr.
///
/// The clones share the outputs, and concurrent calls get whole lines. A call writes before it
/// returns: it blocks while an output does.
#[derive(Clone)]
pub struct Logger(Arc<Mutex<Inner>>);

impl Logger {
    /// A logger that writes to stdout, stderr, and to the file at `logPath` if it is set.
    ///
    /// # Errors
    ///
    /// Fails if an argument is missing or invalid, or if the file at `logPath` cannot be opened.
    pub fn new(config: &Config) -> Result<Self, Error> {
        Self::with_writers(config, io::stdout(), io::stderr(), SystemTime::now)
    }

    /// A logger with the given replacements of stdout, stderr and of the clock, e.g. for tests.
    ///
    /// # Errors
    ///
    /// The same as [`new`](Self::new).
    pub fn with_writers(
        config: &Config,
        stdout: impl Write + Send + 'static,
        stderr: impl Write + Send + 'static,
        now: impl Fn() -> SystemTime + Send + 'static,
    ) -> Result<Self, Error> {
        // validated first: an init that fails creates no file
        let threshold = config.validate()?;
        let file = match &config.log_path {
            Some(path) => {
                let file = open(path).map_err(|cause| Error::LogPath {
                    path: path.clone(),
                    cause,
                })?;
                Some(Output {
                    // e.g. the disk was full in the previous run
                    torn: ends_within_a_line(path).unwrap_or(false),
                    ..Output::new(path.display().to_string(), file)
                })
            }
            None => None,
        };
        Ok(Self(Arc::new(Mutex::new(Inner {
            kind: config.kind.clone(),
            name: config.name.clone(),
            git_sha: config.git_sha.clone(),
            run_id: config.run_id.clone(),
            threshold,
            now: Box::new(now),
            stdout: Output::new("stdout".to_owned(), stdout),
            stderr: Output::new("stderr".to_owned(), stderr),
            file,
        }))))
    }

    /// Logs a message of the level `INFO`.
    pub fn info(&self, msg: &str, attrs: Option<&Attrs>) {
        self.log(Level::Info, msg, attrs);
    }

    /// Logs a message of the level `DEBUG`.
    pub fn debug(&self, msg: &str, attrs: Option<&Attrs>) {
        self.log(Level::Debug, msg, attrs);
    }

    /// Logs a message of the level `ERROR`.
    pub fn error(&self, msg: &str, attrs: Option<&Attrs>) {
        self.log(Level::Error, msg, attrs);
    }

    fn log(&self, level: Level, msg: &str, attrs: Option<&Attrs>) {
        // a writer that panicked in another thread must not stop the logging of this one
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .log(level, msg, attrs);
    }
}

impl fmt::Debug for Logger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Logger").finish_non_exhaustive()
    }
}

fn open(path: &Path) -> io::Result<File> {
    if let Some(directory) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(directory)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

/// Fails if there is no last byte to read: the file is empty, write-only, or a pipe.
fn ends_within_a_line(path: &Path) -> io::Result<bool> {
    let mut file = File::open(path)?;
    let mut last = [0];
    file.seek(SeekFrom::End(-1))?;
    file.read_exact(&mut last)?;
    Ok(last != *b"\n")
}

/// A line of the log, the fields are in the order in which they are written.
#[derive(Serialize)]
struct Line<'a> {
    timestamp: String,
    kind: &'a str,
    name: &'a str,
    #[serde(rename = "gitSha")]
    git_sha: &'a str,
    #[serde(rename = "runID")]
    run_id: &'a str,
    level: Level,
    msg: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    attrs: Option<&'a Attrs>,
}

struct Inner {
    kind: String,
    name: String,
    git_sha: String,
    run_id: String,
    threshold: Level,
    now: Box<dyn Fn() -> SystemTime + Send>,
    stdout: Output,
    stderr: Output,
    file: Option<Output>,
}

impl Inner {
    fn log(&mut self, level: Level, msg: &str, attrs: Option<&Attrs>) {
        if level < self.threshold {
            return;
        }
        let line = self.line(level, msg, attrs);
        let console = match level {
            Level::Error => &mut self.stderr,
            Level::Info | Level::Debug => &mut self.stdout,
        };
        let failures = [
            console.write_line(&line),
            self.file.as_mut().and_then(|file| file.write_line(&line)),
        ];
        for (output, cause) in failures.into_iter().flatten() {
            let attrs = Attrs::from([
                ("output".to_owned(), Value::from(output)),
                ("error".to_owned(), Value::from(cause.to_string())),
            ]);
            let report = self.line(Level::Error, "failed to write a log line", Some(&attrs));
            // if stderr fails too, there is nowhere left to report it
            self.stderr.write_line(&report);
        }
    }

    fn line(&self, level: Level, msg: &str, attrs: Option<&Attrs>) -> Vec<u8> {
        let line = Line {
            timestamp: rfc3339((self.now)()),
            kind: &self.kind,
            name: &self.name,
            git_sha: &self.git_sha,
            run_id: &self.run_id,
            level,
            msg,
            attrs,
        };
        // cannot fail: all keys are strings
        let mut line = serde_json::to_vec(&line).unwrap_or_default();
        line.push(b'\n');
        line
    }
}

/// RFC 3339 in UTC with milliseconds, e.g. `2026-12-31T20:15:04.123Z`.
fn rfc3339(time: SystemTime) -> String {
    let utc = UtcDateTime::from(time);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        utc.year(),
        u8::from(utc.month()),
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second(),
        utc.millisecond()
    )
}

struct Output {
    label: String,
    writer: Box<dyn Write + Send>,
    /// The output ends with the beginning of a line that was not written completely.
    torn: bool,
}

impl Output {
    fn new(label: String, writer: impl Write + Send + 'static) -> Self {
        Self {
            label,
            writer: Box::new(writer),
            torn: false,
        }
    }

    /// Writes the line, and returns the label of the output and the cause if it cannot.
    fn write_line(&mut self, line: &[u8]) -> Option<(String, io::Error)> {
        self.try_write_line(line)
            .err()
            .map(|cause| (self.label.clone(), cause))
    }

    fn try_write_line(&mut self, line: &[u8]) -> io::Result<()> {
        if self.torn {
            // ends the fragment, so that it does not spoil this line
            self.writer.write_all(b"\n")?;
            self.torn = false;
        }
        // not `write_all`: it does not tell whether a part of the line was written
        let mut written = 0;
        while written < line.len() {
            match self.writer.write(&line[written..]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(bytes) => {
                    written += bytes;
                    // set here, not on failure: the writer can also panic
                    self.torn = written < line.len();
                }
                Err(cause) if cause.kind() == io::ErrorKind::Interrupted => {}
                Err(cause) => return Err(cause),
            }
        }
        self.writer.flush()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::VecDeque;
    use std::time::UNIX_EPOCH;

    use super::*;

    /// Takes as many bytes per call as the script says, then everything.
    #[derive(Clone, Default)]
    struct Scripted {
        script: Arc<Mutex<VecDeque<io::Result<usize>>>>,
        written: Arc<Mutex<Vec<u8>>>,
    }

    impl Scripted {
        fn new(script: impl IntoIterator<Item = io::Result<usize>>) -> Self {
            Self {
                script: Arc::new(Mutex::new(script.into_iter().collect())),
                ..Self::default()
            }
        }

        fn lines(&self) -> Vec<String> {
            let written = self.written.lock().unwrap();
            let text = std::str::from_utf8(&written).unwrap();
            text.split_terminator('\n').map(str::to_owned).collect()
        }
    }

    impl Write for Scripted {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let next = self.script.lock().unwrap().pop_front();
            let taken = next.unwrap_or(Ok(bytes.len()))?.min(bytes.len());
            self.written
                .lock()
                .unwrap()
                .extend_from_slice(&bytes[..taken]);
            Ok(taken)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn logger_with_file(file: Scripted) -> (Logger, Scripted, Scripted) {
        let config = Config {
            kind: "api".to_owned(),
            name: "api".to_owned(),
            git_sha: "e19b57c".to_owned(),
            run_id: "run-1".to_owned(),
            ..Config::default()
        };
        let (stdout, stderr) = (Scripted::default(), Scripted::default());
        let logger =
            Logger::with_writers(&config, stdout.clone(), stderr.clone(), || UNIX_EPOCH).unwrap();
        logger.0.lock().unwrap().file = Some(Output::new("run.jsonl".to_owned(), file));
        (logger, stdout, stderr)
    }

    fn msg(line: &str) -> String {
        let line: Value = serde_json::from_str(line).unwrap();
        line["msg"].as_str().unwrap().to_owned()
    }

    #[test]
    fn a_line_that_the_file_does_not_take_is_reported_on_stderr() {
        let file = Scripted::new([Err(io::ErrorKind::StorageFull.into())]);
        let (logger, stdout, stderr) = logger_with_file(file.clone());

        logger.info("lost", None);
        logger.info("kept", None);

        assert_eq!(stdout.lines().len(), 2);
        assert_eq!(file.lines().len(), 1);
        assert_eq!(msg(&file.lines()[0]), "kept");
        let [report] = &stderr.lines()[..] else {
            unreachable!("one report, got {:?}", stderr.lines());
        };
        let report: Value = serde_json::from_str(report).unwrap();
        assert_eq!(report["level"], "ERROR");
        assert_eq!(report["attrs"]["output"], "run.jsonl");
    }

    #[test]
    fn the_line_after_a_torn_one_is_whole() {
        for cause in [Err(io::ErrorKind::StorageFull.into()), Ok(0)] {
            let file = Scripted::new([Ok(5), cause]);
            let (logger, _, stderr) = logger_with_file(file.clone());

            logger.info("torn", None);
            logger.info("whole", None);
            logger.info("next", None);

            let lines = file.lines();
            assert_eq!(lines.len(), 3, "{lines:?}");
            assert_eq!(lines[0], "{\"tim");
            assert_eq!(msg(&lines[1]), "whole");
            assert_eq!(msg(&lines[2]), "next");
            assert_eq!(stderr.lines().len(), 1);
        }
    }

    #[test]
    fn an_interrupted_write_is_resumed() {
        let file = Scripted::new([Ok(5), Err(io::ErrorKind::Interrupted.into())]);
        let (logger, _, stderr) = logger_with_file(file.clone());

        logger.info("m", None);

        assert_eq!(msg(&file.lines()[0]), "m");
        assert_eq!(stderr.lines(), Vec::<String>::new());
    }
}

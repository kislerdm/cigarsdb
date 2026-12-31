//! The behaviour of the section `logging` of `README.md`, read from the injected writers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adapter_logging::{Attrs, Config, Error, Logger, Value};
use serde_json::json;

/// 2026-12-31T20:15:04.123999999Z
fn now() -> SystemTime {
    UNIX_EPOCH + Duration::new(1_798_748_104, 123_999_999)
}

const NOW: &str = "2026-12-31T20:15:04.123Z";

/// A writer whose content the test reads back.
#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Buffer {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }

    fn lines(&self) -> Vec<Value> {
        parse(&self.text())
    }
}

impl Write for Buffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A closed pipe: nothing can be written.
struct Broken;

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn parse(text: &str) -> Vec<Value> {
    assert!(text.is_empty() || text.ends_with('\n'), "{text:?}");
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn config() -> Config {
    Config {
        kind: "extractor".to_owned(),
        name: "cigarfinder".to_owned(),
        git_sha: "e19b57c".to_owned(),
        run_id: "run-1".to_owned(),
        level: None,
        log_path: None,
    }
}

fn logger(config: &Config) -> (Logger, Buffer, Buffer) {
    let (stdout, stderr) = (Buffer::default(), Buffer::default());
    let logger = Logger::with_writers(config, stdout.clone(), stderr.clone(), now).unwrap();
    (logger, stdout, stderr)
}

fn record(level: &str, msg: &str) -> Value {
    json!({
        "timestamp": NOW,
        "kind": "extractor",
        "name": "cigarfinder",
        "gitSha": "e19b57c",
        "runID": "run-1",
        "level": level,
        "msg": msg,
    })
}

fn with_attrs(mut record: Value, attrs: Value) -> Value {
    record["attrs"] = attrs;
    record
}

fn attrs() -> Attrs {
    HashMap::from([
        ("records".to_owned(), json!(15)),
        ("ratio".to_owned(), json!(0.5)),
        ("last".to_owned(), json!(false)),
        ("cursor".to_owned(), json!(null)),
        ("url".to_owned(), json!("https://source.test/1")),
        ("skipped".to_owned(), json!([1, "two"])),
        ("cause".to_owned(), json!({"status": 429})),
    ])
}

fn attrs_json() -> Value {
    json!({
        "records": 15,
        "ratio": 0.5,
        "last": false,
        "cursor": null,
        "url": "https://source.test/1",
        "skipped": [1, "two"],
        "cause": {"status": 429},
    })
}

fn all_methods(logger: &Logger) {
    logger.info("an info", None);
    logger.debug("a debug", None);
    logger.error("an error", None);
}

/// Every method without attributes, with empty ones, and with values of every type.
#[test]
fn each_method_logs_its_level_message_and_attributes() {
    type Method = fn(&Logger, &str, Option<&Attrs>);
    let methods: [(&str, Method); 3] = [
        ("INFO", Logger::info),
        ("DEBUG", Logger::debug),
        ("ERROR", Logger::error),
    ];
    let messages = [
        "read a page",
        "",
        "two\nlines, a \"quote\", a \\ and a\ttab",
        "Partagás Serie D № 4 🚬",
    ];
    for (level, method) in methods {
        for msg in messages {
            for (given, expected) in [
                (None, record(level, msg)),
                (
                    Some(Attrs::new()),
                    with_attrs(record(level, msg), json!({})),
                ),
                (Some(attrs()), with_attrs(record(level, msg), attrs_json())),
            ] {
                let (logger, stdout, stderr) = logger(&config());

                method(&logger, msg, given.as_ref());

                let (used, unused) = match level {
                    "ERROR" => (stderr, stdout),
                    _ => (stdout, stderr),
                };
                assert_eq!(used.lines(), [expected], "{level} {msg:?}");
                assert_eq!(unused.text(), "");
            }
        }
    }
}

#[test]
fn a_line_has_the_attributes_in_the_order_of_the_readme() {
    let (logger, stdout, _) = logger(&config());

    logger.info("m", Some(&Attrs::from([("a".to_owned(), json!(1))])));

    assert_eq!(
        stdout.text(),
        "{\"timestamp\":\"2026-12-31T20:15:04.123Z\",\"kind\":\"extractor\",\
         \"name\":\"cigarfinder\",\"gitSha\":\"e19b57c\",\"runID\":\"run-1\",\
         \"level\":\"INFO\",\"msg\":\"m\",\"attrs\":{\"a\":1}}\n"
    );
}

#[test]
fn the_timestamp_is_the_time_of_the_call_in_utc_with_milliseconds() {
    let times = Mutex::new(
        [
            UNIX_EPOCH - Duration::from_nanos(1),
            UNIX_EPOCH,
            UNIX_EPOCH + Duration::from_millis(5),
            // a leap day, the last millisecond of it
            UNIX_EPOCH + Duration::from_millis(1_709_251_199_999),
        ]
        .into_iter(),
    );
    let stdout = Buffer::default();
    let logger = Logger::with_writers(&config(), stdout.clone(), Broken, move || {
        times.lock().unwrap().next().unwrap()
    })
    .unwrap();

    for _ in 0..4 {
        logger.info("m", None);
    }

    let timestamps: Vec<Value> = stdout
        .lines()
        .iter()
        .map(|line| line["timestamp"].clone())
        .collect();
    assert_eq!(
        timestamps,
        [
            "1969-12-31T23:59:59.999Z",
            "1970-01-01T00:00:00.000Z",
            "1970-01-01T00:00:00.005Z",
            "2024-02-29T23:59:59.999Z",
        ]
    );
}

#[test]
fn the_level_selects_the_messages() {
    let all = ["INFO", "DEBUG", "ERROR"];
    for (level, expected) in [
        (None, &all[..]),
        (Some("INFO"), &all[..]),
        (Some("DEBUG"), &all[1..]),
        (Some("ERROR"), &all[2..]),
    ] {
        let config = Config {
            level: level.map(str::to_owned),
            ..config()
        };
        let (logger, stdout, stderr) = logger(&config);

        all_methods(&logger);

        let levels: Vec<Value> = [stdout.lines(), stderr.lines()]
            .concat()
            .into_iter()
            .map(|mut line| line["level"].take())
            .collect();
        assert_eq!(levels, expected, "level {level:?}");
    }
}

#[test]
fn the_kind_and_the_name_of_every_component_are_logged() {
    for (kind, name) in [
        ("extractor", "cigarfinder"),
        ("extractor", "cigar-coop"),
        ("api", "api"),
        ("merger", "merger"),
    ] {
        let config = Config {
            kind: kind.to_owned(),
            name: name.to_owned(),
            ..config()
        };
        let (logger, stdout, _) = logger(&config);

        logger.info("m", None);

        assert_eq!(stdout.lines()[0]["kind"], kind);
        assert_eq!(stdout.lines()[0]["name"], name);
    }
}

fn init_error(config: &Config) -> Error {
    let (stdout, stderr) = (Buffer::default(), Buffer::default());
    let error = Logger::with_writers(config, stdout.clone(), stderr.clone(), now).unwrap_err();
    assert_eq!(stdout.text() + &stderr.text(), "");
    error
}

#[test]
fn init_fails_without_a_required_argument() {
    for blank in ["", " \t"] {
        for argument in ["kind", "name", "gitSha", "runID"] {
            let mut config = config();
            match argument {
                "kind" => blank.clone_into(&mut config.kind),
                "name" => blank.clone_into(&mut config.name),
                "gitSha" => blank.clone_into(&mut config.git_sha),
                _ => blank.clone_into(&mut config.run_id),
            }

            let error = init_error(&config);

            assert_eq!(error.to_string(), format!("`{argument}` is required"));
            assert!(matches!(error, Error::Missing { argument: a } if a == argument));
        }
    }
    assert!(matches!(
        init_error(&Config::default()),
        Error::Missing { argument: "kind" }
    ));
}

#[test]
fn init_fails_if_the_kind_is_not_in_the_enum() {
    for kind in ["Extractor", "cli", "api "] {
        let error = init_error(&Config {
            kind: kind.to_owned(),
            ..config()
        });

        assert!(error.to_string().contains("extractor, api or merger"));
        assert!(matches!(error, Error::Kind(k) if k == kind));
    }
}

#[test]
fn init_fails_if_the_name_does_not_fit_the_kind() {
    for (kind, name) in [
        ("extractor", "api"),
        ("extractor", "merger"),
        ("api", "merger"),
        ("api", "cigarfinder"),
        ("merger", "api"),
        ("merger", "Merger"),
    ] {
        let error = init_error(&Config {
            kind: kind.to_owned(),
            name: name.to_owned(),
            ..config()
        });

        assert!(error.to_string().contains(name), "{error}");
        assert!(matches!(error, Error::Name { .. }), "{error}");
    }
}

#[test]
fn init_fails_if_the_level_is_not_in_the_enum() {
    for level in ["info", "WARN", "", "ERROR "] {
        let error = init_error(&Config {
            level: Some(level.to_owned()),
            ..config()
        });

        assert!(error.to_string().contains("INFO, DEBUG or ERROR"));
        assert!(matches!(error, Error::Level(l) if l == level));
    }
}

fn to_file(path: &Path) -> Config {
    Config {
        log_path: Some(path.to_owned()),
        ..config()
    }
}

fn read(path: &Path) -> Vec<Value> {
    parse(&fs::read_to_string(path).unwrap())
}

#[test]
fn the_file_gets_the_lines_of_both_streams() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("run.jsonl");
    let (logger, stdout, stderr) = logger(&to_file(&path));

    all_methods(&logger);

    // the logger is still alive: a line is on disk when the call returns
    assert_eq!(
        read(&path),
        [
            record("INFO", "an info"),
            record("DEBUG", "a debug"),
            record("ERROR", "an error"),
        ]
    );
    assert_eq!(stdout.lines().len(), 2);
    assert_eq!(stderr.lines().len(), 1);
}

#[test]
fn the_file_gets_only_the_messages_of_the_level() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("run.jsonl");
    let (logger, _, _) = logger(&Config {
        level: Some("ERROR".to_owned()),
        ..to_file(&path)
    });

    all_methods(&logger);

    assert_eq!(read(&path), [record("ERROR", "an error")]);
}

#[test]
fn the_file_is_appended_to() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("run.jsonl");
    for msg in ["first", "second"] {
        logger(&to_file(&path)).0.info(msg, None);
    }

    assert_eq!(
        read(&path),
        [record("INFO", "first"), record("INFO", "second")]
    );
}

#[test]
fn a_line_is_not_appended_to_an_incomplete_one() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("run.jsonl");
    fs::write(&path, "{\"timestamp\":\"20").unwrap();

    let (logger, _, _) = logger(&to_file(&path));
    logger.info("first", None);
    logger.info("second", None);

    let text = fs::read_to_string(&path).unwrap();
    let (incomplete, lines) = text.split_once('\n').unwrap();
    assert_eq!(incomplete, "{\"timestamp\":\"20");
    assert_eq!(
        parse(lines),
        [record("INFO", "first"), record("INFO", "second")]
    );
}

#[test]
fn the_missing_directories_of_the_file_are_created() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("logs/extractor/run.jsonl");

    logger(&to_file(&path)).0.info("m", None);

    assert_eq!(read(&path), [record("INFO", "m")]);
}

#[test]
fn init_fails_if_the_file_cannot_be_opened() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("file");
    fs::write(&file, "").unwrap();
    for path in [
        directory.path().to_owned(), // a directory
        file.join("run.jsonl"),      // below a file
        PathBuf::new(),
    ] {
        let error = init_error(&to_file(&path));

        assert!(error.to_string().contains("`logPath`"), "{error}");
        assert!(matches!(error, Error::LogPath { path: p, .. } if p == path));
    }
}

#[test]
fn a_failed_init_creates_no_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("logs/run.jsonl");

    init_error(&Config {
        level: Some("WARN".to_owned()),
        ..to_file(&path)
    });

    assert!(!directory.path().join("logs").exists());
}

#[test]
fn a_line_that_stdout_does_not_take_is_reported_on_stderr() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("run.jsonl");
    let stderr = Buffer::default();
    let logger = Logger::with_writers(&to_file(&path), Broken, stderr.clone(), now).unwrap();

    logger.info("lost", None);
    logger.error("kept", None);

    let lines = stderr.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    let cause = io::Error::from(io::ErrorKind::BrokenPipe).to_string();
    assert_eq!(
        lines[0],
        with_attrs(
            record("ERROR", "failed to write a log line"),
            json!({"output": "stdout", "error": cause}),
        )
    );
    assert_eq!(lines[1], record("ERROR", "kept"));
    // the other outputs still get the line
    assert_eq!(
        read(&path),
        [record("INFO", "lost"), record("ERROR", "kept")]
    );
}

#[test]
fn a_broken_stderr_does_not_stop_the_caller() {
    let stdout = Buffer::default();
    let logger = Logger::with_writers(&config(), stdout.clone(), Broken, now).unwrap();

    logger.error("lost", None);
    logger.info("kept", None);

    assert_eq!(stdout.lines(), [record("INFO", "kept")]);
}

/// Takes a few bytes per call, and lets the other threads run in between.
struct Trickle(Buffer);

impl Write for Trickle {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        thread::yield_now();
        self.0.write(&bytes[..bytes.len().min(7)])
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn concurrent_callers_get_whole_lines() {
    const CALLERS: usize = 8;
    const CALLS: usize = 50;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("run.jsonl");
    let (stdout, stderr) = (Buffer::default(), Buffer::default());
    let logger = Logger::with_writers(
        &to_file(&path),
        Trickle(stdout.clone()),
        Trickle(stderr.clone()),
        now,
    )
    .unwrap();

    let callers: Vec<_> = (0..CALLERS)
        .map(|caller| {
            let logger = logger.clone();
            thread::spawn(move || {
                for call in 0..CALLS {
                    let msg = format!("{caller} {call}");
                    logger.info(&msg, Some(&attrs()));
                    logger.error(&msg, None);
                }
            })
        })
        .collect();
    for caller in callers {
        caller.join().unwrap();
    }

    assert_eq!(stdout.lines().len(), CALLERS * CALLS);
    assert_eq!(stderr.lines().len(), CALLERS * CALLS);
    assert_eq!(read(&path).len(), 2 * CALLERS * CALLS);
}

/// Panics after the first bytes of the first line.
struct Panicking(Buffer);

impl Write for Panicking {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self.0.text().len() {
            0 => self.0.write(&bytes[..5]),
            5 if bytes != b"\n" => panic!("the writer is broken"),
            _ => self.0.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_caller_that_panicked_does_not_stop_the_others() {
    let stdout = Buffer::default();
    let logger = Logger::with_writers(&config(), Panicking(stdout.clone()), Broken, now).unwrap();
    let other = logger.clone();

    let panicked = thread::spawn(move || other.info("lost", None)).join();
    logger.info("kept", None);

    assert!(panicked.is_err());
    let text = stdout.text();
    let (_, lines) = text.split_once('\n').unwrap();
    assert_eq!(parse(lines), [record("INFO", "kept")]);
}

#[test]
fn a_line_is_flushed_before_the_call_returns() {
    let stdout = Buffer::default();
    let buffered = BufWriter::new(stdout.clone());
    let logger = Logger::with_writers(&config(), buffered, Broken, now).unwrap();

    logger.info("m", None);

    assert_eq!(stdout.lines(), [record("INFO", "m")]);
}

/// Runs itself in a process of its own, whose streams can be read.
#[test]
fn new_logs_to_the_streams_of_the_process() {
    const CHILD: &str = "ADAPTER_LOGGING_TEST_CHILD";
    if env::var_os(CHILD).is_some() {
        all_methods(&Logger::new(&config()).unwrap());
        return;
    }

    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "new_logs_to_the_streams_of_the_process"])
        .env(CHILD, "1")
        .output()
        .unwrap();

    // the test harness writes to stdout too, also in front of a line
    let levels = |stream: Vec<u8>| -> Vec<Value> {
        String::from_utf8(stream)
            .unwrap()
            .lines()
            .filter_map(|line| line.find('{').map(|start| line[start..].to_owned()))
            .map(|line| serde_json::from_str::<Value>(&line).unwrap()["level"].take())
            .collect()
    };
    assert_eq!(levels(output.stdout), ["INFO", "DEBUG"]);
    assert_eq!(levels(output.stderr), ["ERROR"]);
}

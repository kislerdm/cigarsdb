//! The `Config` that the arguments of the command line, `config` and `configPath` give.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::io;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::time::SystemTime;

use adapter_cli::{Config, Conflict, Error, Kind, LogLevel, Origin};
use adapter_http::BackoffDelayAlgorithm;
use adapter_logging::Logger;
use tempfile::TempDir;
use uuid::Uuid;

/// Every argument of a JSON source, none of the values is a default.
const EVERY_ARGUMENT: &str = r#"{
    "kind": "extractor",
    "name": "cigarfinder",
    "gitSha": "e19b57c",
    "httpBackoffMaxRetries": 3,
    "httpBackoffDelayMsInitial": 200,
    "httpBackoffDelayMsMax": 5000,
    "httpBackoffDelayAlgorithm": "linear",
    "ccLimit": 7,
    "dbPath": "/data/source.rl",
    "runID": "run-1",
    "logLevel": "DEBUG",
    "logPath": "/data/run.log"
}"#;

/// The required arguments on the command line.
const REQUIRED: [&str; 6] = [
    "--kind",
    "extractor",
    "--name",
    "cigarfinder",
    "--gitSha",
    "e19b57c",
];

fn parse(args: &[&str]) -> Result<Config, Error> {
    Config::parse(["extractor_cigarfinder"].iter().chain(args))
}

fn parse_with(args: &[&str]) -> Result<Config, Error> {
    parse(&[&REQUIRED, args].concat())
}

/// A file with the content, removed with the returned directory.
fn file(content: &str) -> (TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    fs::write(&path, content).unwrap();
    let path = path.to_str().unwrap().to_owned();
    (dir, path)
}

fn every_argument() -> Config {
    let http = adapter_http::Config {
        http_backoff_max_retries: 3,
        http_backoff_delay_ms_initial: 200,
        http_backoff_delay_ms_max: Some(5000),
        http_backoff_delay_algorithm: BackoffDelayAlgorithm::Linear,
    };
    Config {
        kind: Kind::Extractor,
        name: "cigarfinder".to_owned(),
        git_sha: "e19b57c".to_owned(),
        run_id: "run-1".to_owned(),
        cc_limit: NonZeroUsize::new(7).unwrap(),
        db_path: "/data/source.rl".to_owned(),
        log_level: Some(LogLevel::Debug),
        log_path: Some(PathBuf::from("/data/run.log")),
        http,
    }
}

#[test]
fn gives_the_defaults_for_what_is_not_provided() {
    let config = parse(&REQUIRED).unwrap();

    let run_id = Uuid::parse_str(&config.run_id).unwrap();
    assert_eq!(run_id.get_version_num(), 7);
    assert_eq!(
        config,
        Config {
            kind: Kind::Extractor,
            name: "cigarfinder".to_owned(),
            git_sha: "e19b57c".to_owned(),
            run_id: config.run_id.clone(),
            cc_limit: NonZeroUsize::new(20).unwrap(),
            db_path: "cigarfinder.rl".to_owned(),
            log_level: None,
            log_path: None,
            http: adapter_http::Config::default(),
        }
    );
}

#[test]
fn gives_a_new_run_id_to_every_run() {
    assert_ne!(
        parse(&REQUIRED).unwrap().run_id,
        parse(&REQUIRED).unwrap().run_id
    );
}

#[test]
fn reads_every_argument_of_the_command_line() {
    let config = parse(&[
        "--kind",
        "extractor",
        "--name=cigarfinder",
        "--gitSha",
        "e19b57c",
        "--httpBackoffMaxRetries",
        "3",
        "--httpBackoffDelayMsInitial",
        "200",
        "--httpBackoffDelayMsMax",
        "5000",
        "--httpBackoffDelayAlgorithm",
        "linear",
        "--ccLimit",
        "7",
        "--dbPath",
        "/data/source.rl",
        "--runID",
        "run-1",
        "--logLevel",
        "DEBUG",
        "--logPath",
        "/data/run.log",
    ])
    .unwrap();

    assert_eq!(config, every_argument());
}

#[test]
fn reads_every_argument_of_config() {
    let config = parse(&["--config", EVERY_ARGUMENT]).unwrap();

    assert_eq!(config, every_argument());
}

#[test]
fn reads_every_argument_of_the_config_file() {
    let (_dir, path) = file(EVERY_ARGUMENT);

    let config = parse(&["--configPath", &path]).unwrap();

    assert_eq!(config, every_argument());
}

#[test]
fn takes_different_arguments_from_different_sources() {
    let (_dir, path) = file(r#"{"logLevel": "ERROR"}"#);

    let config = parse_with(&[
        "--runID",
        "command-line",
        "--configPath",
        &path,
        "--config",
        r#"{"ccLimit": 1}"#,
    ])
    .unwrap();

    assert_eq!(config.run_id, "command-line");
    assert_eq!(config.log_level, Some(LogLevel::Error));
    assert_eq!(config.cc_limit.get(), 1);
}

/// Every argument, with two values as JSON and as the command line have them.
const ARGUMENTS: [(&str, [&str; 2]); 12] = [
    ("kind", ["\"extractor\"", "\"api\""]),
    ("name", ["\"cigarfinder\"", "\"other\""]),
    ("gitSha", ["\"e19b57c\"", "\"af38f0f\""]),
    ("httpBackoffMaxRetries", ["10", "1"]),
    ("httpBackoffDelayMsInitial", ["100", "1"]),
    ("httpBackoffDelayMsMax", ["100", "1"]),
    ("httpBackoffDelayAlgorithm", ["\"exp\"", "\"linear\""]),
    ("ccLimit", ["20", "1"]),
    ("dbPath", ["\"cigarfinder.rl\"", "\"other.rl\""]),
    ("runID", ["\"run-1\"", "\"run-2\""]),
    ("logLevel", ["\"INFO\"", "\"ERROR\""]),
    ("logPath", ["\"a.log\"", "\"b.log\""]),
];

/// The arguments of the command line that set `argument` to the JSON `value` in the source.
fn set_in(origin: &str, argument: &str, value: &str) -> (Option<TempDir>, Vec<String>, Origin) {
    let json = format!("{{\"{argument}\": {value}}}");
    match origin {
        "config" => (None, vec!["--config".to_owned(), json], Origin::Config),
        "configPath" => {
            let (dir, path) = file(&json);
            let args = vec!["--configPath".to_owned(), path.clone()];
            (Some(dir), args, Origin::ConfigPath(path))
        }
        _ => {
            let value = value.trim_matches('"').to_owned();
            let args = vec![format!("--{argument}"), value];
            (None, args, Origin::CommandLine)
        }
    }
}

fn parse_owned(args: &[String]) -> Result<Config, Error> {
    parse(&args.iter().map(String::as_str).collect::<Vec<_>>())
}

fn conflicts(error: Error) -> Vec<Conflict> {
    match error {
        Error::Conflicts(conflicts) => conflicts,
        error => panic!("not a conflict: {error}"),
    }
}

#[test]
fn rejects_an_argument_that_two_sources_set() {
    for [first, second] in [
        ["config", "configPath"],
        ["config", "commandLine"],
        ["configPath", "commandLine"],
    ] {
        for (argument, values) in ARGUMENTS {
            // equal values, and different ones
            for other in values {
                let (_first_dir, mut args, first) = set_in(first, argument, values[0]);
                let (_second_dir, more, second) = set_in(second, argument, other);
                args.extend(more);

                let error = parse_owned(&args).unwrap_err();

                let message = error.to_string();
                for named in [
                    format!("`{argument}`"),
                    first.to_string(),
                    second.to_string(),
                ] {
                    assert!(message.contains(&named), "{named} is missing: {message}");
                }
                assert_eq!(
                    conflicts(error),
                    [Conflict {
                        argument,
                        origins: vec![first, second]
                    }]
                );
            }
        }
    }
}

#[test]
fn names_every_source_and_every_argument_that_is_set_more_than_once() {
    let (_dir, path) = file(r#"{"kind": "extractor", "ccLimit": 5, "logLevel": "INFO"}"#);

    let error = parse_with(&[
        "--ccLimit",
        "5",
        "--configPath",
        &path,
        "--config",
        r#"{"ccLimit": 5, "logLevel": "DEBUG", "runID": "run-1"}"#,
    ])
    .unwrap_err();

    let message = error.to_string();
    for argument in ["`kind`", "`ccLimit`", "`logLevel`"] {
        assert!(message.contains(argument), "{message}");
    }
    assert!(!message.contains("runID"), "{message}");
    let file = Origin::ConfigPath(path.clone());
    assert_eq!(
        conflicts(error),
        [
            Conflict {
                argument: "kind",
                origins: vec![file.clone(), Origin::CommandLine]
            },
            Conflict {
                argument: "ccLimit",
                origins: vec![Origin::Config, file.clone(), Origin::CommandLine]
            },
            Conflict {
                argument: "logLevel",
                origins: vec![Origin::Config, file]
            },
        ]
    );
}

#[test]
fn takes_the_required_arguments_from_any_source() {
    let (_dir, path) = file(r#"{"name": "cigarfinder"}"#);

    let config = parse(&[
        "--gitSha=e19b57c",
        "--config",
        r#"{"kind": "extractor"}"#,
        "--configPath",
        &path,
    ])
    .unwrap();

    assert_eq!(config.kind, Kind::Extractor);
    assert_eq!(config.name, "cigarfinder");
    assert_eq!(config.git_sha, "e19b57c");
    assert_eq!(config.db_path, "cigarfinder.rl");
}

#[test]
fn reads_every_value_of_the_enumerations() {
    for (name, algorithm) in [
        ("constant", BackoffDelayAlgorithm::Constant),
        ("linear", BackoffDelayAlgorithm::Linear),
        ("exp", BackoffDelayAlgorithm::Exp),
    ] {
        let config = parse_with(&["--httpBackoffDelayAlgorithm", name]).unwrap();
        assert_eq!(config.http.http_backoff_delay_algorithm, algorithm);
    }
    for (name, level) in [
        ("INFO", LogLevel::Info),
        ("DEBUG", LogLevel::Debug),
        ("ERROR", LogLevel::Error),
    ] {
        let config = parse_with(&["--logLevel", name]).unwrap();
        assert_eq!(config.log_level, Some(level));
        assert_eq!(level.as_str(), name);
    }
}

#[test]
fn accepts_the_smallest_and_the_largest_values() {
    let config = parse_with(&[
        "--httpBackoffMaxRetries",
        "0",
        "--httpBackoffDelayMsInitial",
        "0",
        "--httpBackoffDelayMsMax",
        "32767",
        "--ccLimit",
        "1",
    ])
    .unwrap();

    assert_eq!(config.http.http_backoff_max_retries, 0);
    assert_eq!(config.http.http_backoff_delay_ms_initial, 0);
    assert_eq!(config.http.http_backoff_delay_ms_max, Some(32767));
    assert_eq!(config.cc_limit.get(), 1);
}

#[test]
fn gives_the_arguments_of_the_logging_adapter() {
    let config = parse(&["--config", EVERY_ARGUMENT]).unwrap();

    assert_eq!(
        config.logging(),
        adapter_logging::Config {
            kind: "extractor".to_owned(),
            name: "cigarfinder".to_owned(),
            git_sha: "e19b57c".to_owned(),
            run_id: "run-1".to_owned(),
            level: Some("DEBUG".to_owned()),
            log_path: Some(PathBuf::from("/data/run.log")),
        }
    );
    // the default of `logging` is not repeated
    let config = parse(&REQUIRED).unwrap().logging();
    assert_eq!((config.level, config.log_path), (None, None));
}

#[test]
fn gives_arguments_that_the_logging_adapter_accepts() {
    for (kind, name, level) in [
        ("extractor", "cigarfinder", None),
        ("api", "api", Some("INFO")),
        ("merger", "merger", Some("DEBUG")),
        ("extractor", "cigarfinder", Some("ERROR")),
    ] {
        let mut args = vec!["--kind", kind, "--name", name, "--gitSha", "e19b57c"];
        args.extend(level.iter().flat_map(|level| ["--logLevel", level]));
        let config = parse(&args).unwrap().logging();

        let logger = Logger::with_writers(&config, io::sink(), io::sink(), SystemTime::now);

        assert!(logger.is_ok(), "{args:?}: {logger:?}");
    }
}

#[test]
fn accepts_api_and_merger_with_their_own_kind() {
    for (name, kind) in [("api", Kind::Api), ("merger", Kind::Merger)] {
        let config = parse(&["--kind", name, "--name", name, "--gitSha", "e19b57c"]).unwrap();

        assert_eq!(config.kind, kind);
        assert_eq!(config.name, name);
        assert_eq!(kind.as_str(), name);
    }
    assert_eq!(Kind::Extractor.as_str(), "extractor");
}

#[test]
fn rejects_a_name_that_does_not_fit_the_kind() {
    for (kind, name, expected) in [
        ("extractor", "api", "the name of a source"),
        ("extractor", "merger", "the name of a source"),
        ("api", "merger", "api"),
        ("api", "cigarfinder", "api"),
        ("merger", "api", "merger"),
        ("merger", "cigarfinder", "merger"),
    ] {
        let error = parse(&["--kind", kind, "--name", name, "--gitSha", "e19b57c"]).unwrap_err();

        assert!(matches!(error, Error::KindName { .. }), "{error}");
        assert_eq!(
            error.to_string(),
            format!("`name` must be {expected} with `kind` {kind}, got {name:?}")
        );
    }
}

#[test]
fn rejects_a_missing_required_argument() {
    for (args, missing) in [
        (["--name", "cigarfinder", "--gitSha", "e19b57c"], "kind"),
        (["--kind", "extractor", "--gitSha", "e19b57c"], "name"),
        (["--kind", "extractor", "--name", "cigarfinder"], "gitSha"),
    ] {
        let error = parse(&args).unwrap_err();

        assert!(
            matches!(error, Error::Missing { argument } if argument == missing),
            "{error}"
        );
        assert!(
            error.to_string().contains(&format!("`{missing}`")),
            "{error}"
        );
    }
}

#[test]
fn returns_the_help() {
    for flag in ["--help", "-h"] {
        let Err(Error::Help(help)) = parse(&[flag]) else {
            panic!("{flag} gives no help");
        };

        for argument in [
            "--kind",
            "--name",
            "--gitSha",
            "--httpBackoffMaxRetries",
            "--httpBackoffDelayMsInitial",
            "--httpBackoffDelayMsMax",
            "--httpBackoffDelayAlgorithm",
            "--ccLimit",
            "--dbPath",
            "--runID",
            "--logLevel",
            "--logPath",
            "--configPath",
            "--config",
        ] {
            assert!(help.contains(argument), "{argument} is missing in {help}");
        }
    }
}

#[test]
fn rejects_an_invalid_command_line() {
    for (args, argument) in [
        (&["--unknown", "1"][..], "--unknown"),
        (&["--cc-limit", "1"], "--cc-limit"),
        (&["run"], "run"),
        (&["--ccLimit"], "--ccLimit"),
        (&["--ccLimit", "1", "--ccLimit", "2"], "--ccLimit"),
        (&["--ccLimit", "1", "--ccLimit", "1"], "--ccLimit"),
        (&["--config", "{}", "--config", "{}"], "--config"),
        (&["--configPath", "a", "--configPath", "b"], "--configPath"),
        (&["--ccLimit", "0"], "--ccLimit"),
        (&["--ccLimit", "-1"], "--ccLimit"),
        (&["--ccLimit", "many"], "--ccLimit"),
        (
            &["--httpBackoffMaxRetries", "128"],
            "--httpBackoffMaxRetries",
        ),
        (
            &["--httpBackoffDelayMsInitial", "32768"],
            "--httpBackoffDelayMsInitial",
        ),
        (
            &["--httpBackoffDelayMsMax", "1.5"],
            "--httpBackoffDelayMsMax",
        ),
        (
            &["--httpBackoffDelayAlgorithm", "Exp"],
            "--httpBackoffDelayAlgorithm",
        ),
        (&["--logLevel", "info"], "--logLevel"),
    ] {
        let error = parse_with(args).unwrap_err();

        assert!(matches!(error, Error::CommandLine(_)), "{error}");
        let message = error.to_string();
        assert!(message.starts_with("command line: "), "{message}");
        assert!(!message.contains("error: "), "{message}");
        assert!(message.contains(argument), "{message}");
    }
    let error = parse(&["--kind", "other", "--name", "cigarfinder"]).unwrap_err();
    assert!(error.to_string().contains("--kind"), "{error}");
}

#[test]
fn rejects_a_value_of_the_command_line_out_of_range() {
    for (argument, value) in [
        ("httpBackoffMaxRetries", "-1"),
        ("httpBackoffDelayMsInitial", "-1"),
        ("httpBackoffDelayMsMax", "-1"),
        ("name", ""),
        ("name", " "),
        ("gitSha", ""),
        ("gitSha", " \t"),
        ("dbPath", ""),
        ("runID", ""),
        ("runID", "\t"),
        ("logPath", ""),
        // the default `dbPath` would not be in the current directory
        ("name", "../cigarfinder"),
        ("name", "/cigarfinder"),
    ] {
        let flag = format!("--{argument}");
        // the value replaces the one of a required argument
        let mut args: Vec<&str> = REQUIRED
            .chunks(2)
            .filter(|required| required[0] != flag)
            .flatten()
            .copied()
            .collect();
        args.extend([&flag, value]);

        let error = parse(&args).unwrap_err();

        assert!(
            matches!(
                &error,
                Error::Argument { origin: Origin::CommandLine, argument: named, .. }
                    if named == argument
            ),
            "{error}"
        );
    }
}

/// Values that no JSON source can have, with the argument that the error names.
const INVALID_JSON_VALUES: [(&str, &str); 31] = [
    (r#"{"kind": "other"}"#, "kind"),
    (r#"{"kind": 1}"#, "kind"),
    (r#"{"kind": {"extractor": null}}"#, "kind"),
    (r#"{"name": 1}"#, "name"),
    (r#"{"name": ""}"#, "name"),
    (r#"{"name": "a/b"}"#, "name"),
    (r#"{"gitSha": ""}"#, "gitSha"),
    (r#"{"gitSha": " "}"#, "gitSha"),
    (r#"{"gitSha": 1957}"#, "gitSha"),
    (r#"{"gitSha": null}"#, "gitSha"),
    (r#"{"httpBackoffMaxRetries": 128}"#, "httpBackoffMaxRetries"),
    (r#"{"httpBackoffMaxRetries": -1}"#, "httpBackoffMaxRetries"),
    (r#"{"httpBackoffMaxRetries": "1"}"#, "httpBackoffMaxRetries"),
    (
        r#"{"httpBackoffDelayMsInitial": 32768}"#,
        "httpBackoffDelayMsInitial",
    ),
    (
        r#"{"httpBackoffDelayMsInitial": 1.5}"#,
        "httpBackoffDelayMsInitial",
    ),
    (r#"{"httpBackoffDelayMsMax": -1}"#, "httpBackoffDelayMsMax"),
    (
        r#"{"httpBackoffDelayMsMax": null}"#,
        "httpBackoffDelayMsMax",
    ),
    (
        r#"{"httpBackoffDelayAlgorithm": "other"}"#,
        "httpBackoffDelayAlgorithm",
    ),
    (
        r#"{"httpBackoffDelayAlgorithm": 1}"#,
        "httpBackoffDelayAlgorithm",
    ),
    (r#"{"ccLimit": 0}"#, "ccLimit"),
    (r#"{"ccLimit": "20"}"#, "ccLimit"),
    (r#"{"dbPath": ""}"#, "dbPath"),
    (r#"{"runID": ""}"#, "runID"),
    (r#"{"runID": 1}"#, "runID"),
    (r#"{"logLevel": "info"}"#, "logLevel"),
    (r#"{"logLevel": {"INFO": null}}"#, "logLevel"),
    (r#"{"logPath": ["a"]}"#, "logPath"),
    // the keys that are not arguments of a JSON source
    (r#"{"cclimit": 1}"#, "cclimit"),
    (r#"{"unknown": null}"#, "unknown"),
    (r#"{"config": "{}"}"#, "config"),
    (r#"{"configPath": "config.json"}"#, "configPath"),
];

#[test]
fn rejects_an_invalid_argument_of_config_and_names_it() {
    for (json, argument) in INVALID_JSON_VALUES {
        let error = parse_with(&["--config", json]).unwrap_err();

        assert!(
            matches!(
                &error,
                Error::Argument { origin: Origin::Config, argument: named, .. }
                    if named == argument
            ),
            "{json}: {error}"
        );
        let message = error.to_string();
        assert!(message.starts_with("`config`: "), "{message}");
        assert!(message.contains(&format!("`{argument}`")), "{message}");
    }
}

#[test]
fn rejects_an_invalid_argument_of_the_config_file_and_names_both() {
    for (json, argument) in INVALID_JSON_VALUES {
        let (_dir, path) = file(json);

        let error = parse_with(&["--configPath", &path]).unwrap_err();

        assert!(
            matches!(
                &error,
                Error::Argument { origin: Origin::ConfigPath(from), argument: named, .. }
                    if *from == path && named == argument
            ),
            "{json}: {error}"
        );
        assert!(error.to_string().contains(&path), "{error}");
    }
}

#[test]
fn rejects_a_repeated_key() {
    let error = parse_with(&["--config", r#"{"ccLimit": 1, "ccLimit": 2}"#]).unwrap_err();

    assert!(
        matches!(
            &error,
            Error::Json {
                origin: Origin::Config,
                ..
            }
        ),
        "{error}"
    );
    assert!(error.to_string().contains("`ccLimit`"), "{error}");
}

#[test]
fn rejects_a_config_that_is_not_a_json_object() {
    for json in ["", "{", "ccLimit: 1", "[]", "1", "null", "{} {}"] {
        let error = parse_with(&["--config", json]).unwrap_err();

        assert!(
            matches!(
                &error,
                Error::Json {
                    origin: Origin::Config,
                    ..
                }
            ),
            "{json}: {error}"
        );
        assert!(error.to_string().starts_with("`config`: "), "{error}");
    }
}

#[test]
fn does_not_print_the_content_of_a_config_that_is_not_a_json_object() {
    for json in [r#""s3cret""#, r#"["s3cret"]"#, "s3cret"] {
        let message = parse_with(&["--config", json]).unwrap_err().to_string();

        assert!(!message.contains("s3cret"), "{message}");
    }
}

#[test]
fn rejects_a_config_file_that_is_not_a_json_object() {
    for content in ["", "{", "[]", "{} {}"] {
        let (_dir, path) = file(content);

        let error = parse_with(&["--configPath", &path]).unwrap_err();

        assert!(
            matches!(
                &error,
                Error::Json {
                    origin: Origin::ConfigPath(_),
                    ..
                }
            ),
            "{content}: {error}"
        );
        assert!(error.to_string().contains(&path), "{error}");
    }
}

fn assert_unreadable(path: &str) {
    let error = parse_with(&["--configPath", path]).unwrap_err();

    assert!(
        matches!(&error, Error::ConfigFile { path: named, .. } if named == path),
        "{error}"
    );
    assert!(error.to_string().contains("`configPath`"), "{error}");
}

#[test]
fn rejects_a_config_file_that_does_not_exist() {
    let dir = tempfile::tempdir().unwrap();

    assert_unreadable(dir.path().join("missing.json").to_str().unwrap());
    assert_unreadable("");
}

#[test]
fn rejects_a_config_file_that_is_a_directory() {
    let dir = tempfile::tempdir().unwrap();

    assert_unreadable(dir.path().to_str().unwrap());
}

#[test]
fn rejects_a_config_file_that_is_not_utf_8() {
    let (_dir, path) = file("");
    fs::write(&path, b"{\"name\": \"\xff\"}").unwrap();

    assert_unreadable(&path);
}

#[cfg(unix)]
#[test]
fn rejects_a_config_file_without_the_permission_to_read_it() {
    use std::os::unix::fs::PermissionsExt;

    let (_dir, path) = file("{}");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    // the superuser reads it nevertheless
    if fs::read(&path).is_ok() {
        return;
    }

    assert_unreadable(&path);
}

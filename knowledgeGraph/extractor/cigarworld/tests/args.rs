//! The arguments: the ones of `adapter_cli`, and the limits of this extractor, in the JSON of
//! `--config`, or in the file of `--configPath`.

#![allow(clippy::unwrap_used)]

use std::fs;

use adapter_cli::{Config, Error};
use extractor_cigarworld::arguments;
use tempfile::TempDir;

const REQUIRED: [&str; 3] = ["--kind=extractor", "--name=cigarworld", "--gitSha=e19b57c"];

/// The `Config`, and `ccSeriesLimit` and `ccCigarLimit`.
fn parse(more: &[&str]) -> Result<(Config, (usize, usize)), Error> {
    let args = ["extractor_cigarworld"].iter().chain(&REQUIRED).chain(more);
    arguments(args).map(|(config, limits)| (config, (limits.series.get(), limits.cigars.get())))
}

fn limits(more: &[&str]) -> (usize, usize) {
    parse(more).unwrap().1
}

fn message(more: &[&str]) -> String {
    parse(more).unwrap_err().to_string()
}

/// The file of `configPath`.
struct File {
    _directory: TempDir,
    path: String,
}

impl File {
    fn new(json: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        fs::write(&path, json).unwrap();
        Self {
            path: path.to_str().unwrap().to_owned(),
            _directory: directory,
        }
    }

    /// The error of `configPath` and `more`, which has to name the file of the user.
    fn message(&self, more: &[&str]) -> String {
        message(&[&["--configPath", &self.path], more].concat())
    }

    /// How the errors name the file.
    fn origin(&self) -> String {
        format!("`configPath` file {:?}", self.path)
    }
}

#[test]
fn takes_5_series_and_10_cigars_at_once_unless_config_tells_otherwise() {
    assert_eq!(limits(&[]), (5, 10));
    assert_eq!(limits(&["--config", "{}"]), (5, 10));
    assert_eq!(limits(&["--config", r#"{"ccSeriesLimit": 1}"#]), (1, 10));
    assert_eq!(limits(&["--config", r#"{"ccCigarLimit": 25}"#]), (5, 25));
    assert_eq!(
        limits(&[r#"--config={"ccSeriesLimit": 2, "ccCigarLimit": 3}"#]),
        (2, 3)
    );
}

#[test]
fn the_other_keys_of_config_are_read_as_before() {
    let (config, limits) = parse(&[
        "--config",
        r#"{"runID": "a \"b\"", "ccSeriesLimit": 2, "dbPath": "a.rl", "ccLimit": 7}"#,
    ])
    .unwrap();

    assert_eq!(limits, (2, 10));
    assert_eq!(config.run_id, r#"a "b""#);
    assert_eq!(config.db_path, "a.rl");
    assert_eq!(config.cc_limit.get(), 7);
}

#[test]
fn a_limit_is_a_whole_number_of_at_least_1() {
    for name in ["ccSeriesLimit", "ccCigarLimit"] {
        for value in ["0", "-1", "1.5", r#""5""#, "null", "true", "[]", "{}"] {
            let json = format!(r#"{{"{name}": {value}}}"#);

            assert_eq!(
                message(&["--config", &json]),
                format!("`config`: invalid argument `{name}`: must be an integer of at least 1"),
                "{value}"
            );
        }
    }
}

#[test]
fn a_repeated_limit_is_rejected() {
    let message = message(&["--config", r#"{"ccCigarLimit": 1, "ccCigarLimit": 1}"#]);

    assert_eq!(
        message,
        "`config`: invalid argument `ccCigarLimit`: is set more than once"
    );
}

/// Taking the limits out must not repair what `adapter_cli` rejects.
#[test]
fn what_is_wrong_besides_the_limits_still_fails() {
    for json in [
        r#"{"ccSeriesLimit": 1, "runID": "a", "runID": "a"}"#,
        r#"{"ccSeriesLimit": 1,}"#,
        r#"{"ccSeriesLimit": 1} {}"#,
        r#"{"ccSeriesLimit": 1"#,
        r#"[{"ccSeriesLimit": 1}]"#,
        "ccSeriesLimit",
        "",
    ] {
        let error = parse(&["--config", json]).unwrap_err();

        assert!(matches!(error, Error::Json { .. }), "{json}: {error}");
    }
    for (json, argument) in [
        (r#"{"ccSeriesLimit": 1, "unknown": 1}"#, "unknown"),
        (r#"{"ccSeriesLimit": 1, "runID": null}"#, "runID"),
        (r#"{"ccSeriesLimit": 1, "ccLimit": 0}"#, "ccLimit"),
        (r#"{"ccserieslimit": 1}"#, "ccserieslimit"),
    ] {
        let message = message(&["--config", json]);

        assert!(message.contains(&format!("`{argument}`")), "{message}");
    }
}

#[test]
fn a_repeated_config_is_rejected() {
    let limit = r#"{"ccSeriesLimit": 1}"#;

    let error = parse(&["--config", limit, "--config", limit]).unwrap_err();

    assert!(matches!(error, Error::CommandLine(_)), "{error}");
}

#[test]
fn an_argument_of_config_and_of_the_command_line_still_conflicts() {
    let json = r#"{"ccSeriesLimit": 1, "runID": "a"}"#;

    let error = parse(&["--config", json, "--runID=a"]).unwrap_err();

    assert!(matches!(error, Error::Conflicts(_)), "{error}");
}

/// The place that an error names is the one of the JSON as it was given.
#[test]
fn an_error_of_adapter_cli_names_the_line_and_the_column_of_the_user() {
    let json = "{\"ccSeriesLimit\": 1,\n  \"runID\": \"a\", \"ccCigarLimit\": 2, \"runID\": \"a\"}";
    let without = "{\n  \"runID\": \"a\",                    \"runID\": \"a\"}";

    let error = message(&["--config", json]);

    assert!(error.contains("line 2 column"), "{error}");
    assert_eq!(error, message(&["--config", without]));
    let file = File::new(json);
    assert_eq!(file.message(&[]), error.replace("`config`", &file.origin()));
}

#[test]
fn the_limits_are_no_arguments_of_the_command_line() {
    let flag = message(&["--ccSeriesLimit", "1"]);

    assert!(flag.contains("--ccSeriesLimit"), "{flag}");
}

#[test]
fn the_file_of_config_path_sets_the_limits_and_stays_as_it_is() {
    let json = "{\n  \"ccSeriesLimit\": 2,\n  \"runID\": \"ä\",\n  \"ccCigarLimit\": 3\n}\n";
    let file = File::new(json);
    let joined = format!("--configPath={}", file.path);

    for args in [
        vec!["--configPath", file.path.as_str()],
        vec![joined.as_str()],
    ] {
        let (config, limits) = parse(&args).unwrap();

        assert_eq!(limits, (2, 3));
        assert_eq!(config.run_id, "ä");
        assert_eq!(fs::read_to_string(&file.path).unwrap(), json);
    }
}

#[test]
fn config_and_the_file_of_config_path_can_be_given_together() {
    for (config, file, expected) in [
        (r#"{"ccSeriesLimit": 2}"#, r#"{"ccCigarLimit": 3}"#, (2, 3)),
        (
            r#"{"runID": "a"}"#,
            r#"{"ccCigarLimit": 3, "ccSeriesLimit": 2}"#,
            (2, 3),
        ),
        (
            r#"{"ccCigarLimit": 3, "runID": "a"}"#,
            r#"{"dbPath": "a.rl"}"#,
            (5, 3),
        ),
    ] {
        let file = File::new(file);

        assert_eq!(
            limits(&["--config", config, "--configPath", &file.path]),
            expected
        );
    }
}

/// As for every argument, there is no precedence, also if the values are equal.
#[test]
fn a_limit_in_config_and_in_the_file_is_a_conflict() {
    let file = File::new(r#"{"ccCigarLimit": 1, "ccSeriesLimit": 1, "runID": "a"}"#);
    let origin = file.origin();

    assert_eq!(
        file.message(&["--config", r#"{"ccCigarLimit": 1}"#]),
        format!(
            "every argument can be set in one source only, got: `ccCigarLimit` in `config` and \
             {origin}"
        )
    );
    // together with the conflicts that `adapter_cli` finds
    let all = file.message(&[
        "--config",
        r#"{"ccCigarLimit": 1, "ccSeriesLimit": 2}"#,
        "--runID=a",
    ]);
    assert_eq!(
        all,
        format!(
            "every argument can be set in one source only, got: `runID` in {origin} and command \
             line; `ccSeriesLimit` in `config` and {origin}; `ccCigarLimit` in `config` and {origin}"
        )
    );
}

#[test]
fn an_error_of_a_limit_in_the_file_names_the_file() {
    for (json, reason) in [
        (r#"{"ccCigarLimit": 0}"#, "must be an integer of at least 1"),
        (
            r#"{"ccCigarLimit": 1, "ccCigarLimit": 1}"#,
            "is set more than once",
        ),
    ] {
        let file = File::new(json);

        assert_eq!(
            file.message(&[]),
            format!(
                "{}: invalid argument `ccCigarLimit`: {reason}",
                file.origin()
            )
        );
    }
}

/// `adapter_cli` reads a copy, which the errors must not name.
#[test]
fn an_error_of_adapter_cli_about_the_file_names_the_file_of_the_user() {
    for (json, reason) in [
        (r#"{"ccSeriesLimit": 1, "unknown": 1}"#, "`unknown`"),
        (r#"{"ccSeriesLimit": 1, "ccLimit": 0}"#, "`ccLimit`"),
        (
            r#"{"ccSeriesLimit": 1, "dbPath": " "}"#,
            "must not be blank",
        ),
        (
            r#"{"ccSeriesLimit": 1, "runID": "a", "runID": "a"}"#,
            "duplicate field `runID`",
        ),
        (r#"{"ccSeriesLimit": 1,}"#, "trailing comma"),
        (r#"[{"ccSeriesLimit": 1}]"#, "must be a JSON object"),
        ("", "EOF"),
    ] {
        let file = File::new(json);

        let message = file.message(&[]);

        assert!(message.starts_with(&file.origin()), "{message}");
        assert!(message.contains(reason), "{message}");
    }
}

#[test]
fn a_file_that_cannot_be_read_is_reported_by_adapter_cli() {
    let file = File::new("{}");
    fs::remove_file(&file.path).unwrap();

    let error = parse(&["--configPath", &file.path]).unwrap_err();

    assert!(
        matches!(&error, Error::ConfigFile { path, .. } if *path == file.path),
        "{error}"
    );
}

/// E.g. `--configPath <(jq . a.json)`: what is read from a pipe is gone.
#[cfg(unix)]
#[test]
fn the_file_can_be_a_pipe() {
    use std::io::Write as _;
    use std::os::fd::AsRawFd as _;

    for (json, expected) in [
        (r#"{"ccSeriesLimit": 2, "runID": "a"}"#, (2, 10)),
        (r#"{"runID": "a"}"#, (5, 10)),
    ] {
        let (reader, mut writer) = std::io::pipe().unwrap();
        writer.write_all(json.as_bytes()).unwrap();
        drop(writer);

        let path = format!("/dev/fd/{}", reader.as_raw_fd());
        let (config, limits) = parse(&["--configPath", &path]).unwrap();

        assert_eq!(limits, expected);
        assert_eq!(config.run_id, "a");
    }
}

/// Reading the limits must not turn a command line that `adapter_cli` rejects into a valid one.
#[test]
fn a_wrong_command_line_still_fails() {
    let limit = r#"{"ccSeriesLimit": 1}"#;
    let file = File::new(limit);
    let config = format!("--config={limit}");
    let path = format!("--configPath={}", file.path);
    for args in [
        vec!["--config"],
        vec!["--config", "--config", limit],
        vec!["--config", &config],
        vec!["--config", limit, limit],
        vec!["--runID", "--config", limit],
        vec!["--", "--config", limit],
        vec!["--", &config],
        vec!["--configPath"],
        vec!["--configPath", "--configPath", &file.path],
        vec!["--configPath", &path],
        vec!["--configPath", &file.path, "--configPath", &file.path],
        vec!["--configPath", &file.path, &file.path],
        vec!["--runID", "--configPath", &file.path],
        vec!["--", "--configPath", &file.path],
        vec!["--", &path],
    ] {
        let error = parse(&args).unwrap_err();

        assert!(matches!(error, Error::CommandLine(_)), "{args:?}: {error}");
        // neither blanked out JSON nor the path of a copy
        let message = error.to_string();
        if args[0] == "--" {
            assert!(message.contains(args[1]), "{message}");
        }
    }
}

#[test]
fn the_help_is_the_one_of_adapter_cli() {
    let error = parse(&["--help", "--config", r#"{"ccSeriesLimit": 0}"#]).unwrap_err();

    assert!(matches!(error, Error::Help(_)), "{error}");
}

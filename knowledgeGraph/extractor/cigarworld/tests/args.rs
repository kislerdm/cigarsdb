//! The arguments: the ones of `adapter_cli`, and the limits of this extractor in `--config`.

#![allow(clippy::unwrap_used)]

use std::fs;

use adapter_cli::{Config, Error};
use extractor_cigarworld::{ArgumentError, arguments};

const REQUIRED: [&str; 3] = ["--kind=extractor", "--name=cigarworld", "--gitSha=e19b57c"];

/// The `Config`, and `ccSeriesLimit` and `ccCigarLimit`.
fn parse(more: &[&str]) -> Result<(Config, (usize, usize)), ArgumentError> {
    let args = ["extractor_cigarworld"].iter().chain(&REQUIRED).chain(more);
    arguments(args).map(|(config, limits)| (config, (limits.series.get(), limits.cigars.get())))
}

fn limits(more: &[&str]) -> (usize, usize) {
    parse(more).unwrap().1
}

fn message(more: &[&str]) -> String {
    parse(more).unwrap_err().to_string()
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

        assert!(
            matches!(error, ArgumentError::Cli(Error::Json { .. })),
            "{json}: {error}"
        );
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

    assert!(
        matches!(error, ArgumentError::Cli(Error::CommandLine(_))),
        "{error}"
    );
}

#[test]
fn an_argument_of_config_and_of_the_command_line_still_conflicts() {
    let json = r#"{"ccSeriesLimit": 1, "runID": "a"}"#;

    let error = parse(&["--config", json, "--runID=a"]).unwrap_err();

    assert!(
        matches!(error, ArgumentError::Cli(Error::Conflicts(_))),
        "{error}"
    );
}

#[test]
fn the_limits_come_with_config_only() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    fs::write(&path, r#"{"ccSeriesLimit": 1}"#).unwrap();

    let flag = message(&["--ccSeriesLimit", "1"]);
    let file = message(&["--configPath", path.to_str().unwrap()]);

    assert!(flag.contains("--ccSeriesLimit"), "{flag}");
    assert!(file.contains("`ccSeriesLimit`"), "{file}");
    assert!(file.contains("config.json"), "{file}");
}

#[test]
fn the_help_is_the_one_of_adapter_cli() {
    let error = parse(&["--help", "--config", r#"{"ccSeriesLimit": 0}"#]).unwrap_err();

    assert!(
        matches!(error, ArgumentError::Cli(Error::Help(_))),
        "{error}"
    );
}

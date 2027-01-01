//! Runs the extractor of the data from cigarworld.de.

use std::error::Error;
use std::io::Write as _;
use std::process::ExitCode;
use std::sync::Arc;

use adapter_cli::{Config, Kind};
use adapter_http::{Client, TokioTimer};
use adapter_logging::{Attrs, Logger, Value};
use adapter_repo_graph::GraphRepository;
use extractor_cigarworld::{ArgumentError, RunError, arguments, run};

/// The `name` of this extractor.
const NAME: &str = "cigarworld";

#[tokio::main]
async fn main() -> ExitCode {
    let (config, limits) = match arguments(std::env::args_os()) {
        Ok(arguments) => arguments,
        Err(ArgumentError::Cli(adapter_cli::Error::Help(help))) => {
            return match std::io::stdout().write_all(help.as_bytes()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            };
        }
        Err(error) => return fail(&error),
    };
    if let Err(error) = check(&config) {
        return fail(&error);
    }
    let logger = match Logger::new(&config.logging()) {
        Ok(logger) => logger,
        Err(error) => return fail(&error),
    };
    let (client, database) = match open(&config) {
        Ok(opened) => opened,
        Err(error) => {
            let line = Attrs::from([("error".to_owned(), Value::from(error.to_string()))]);
            logger.error("cannot start the extraction", Some(&line));
            return ExitCode::FAILURE;
        }
    };

    let repository: Arc<dyn GraphRepository> = Arc::new(database);
    let result = run(&client, &repository, limits, &logger, &TokioTimer).await;
    // closes the database
    drop(repository);
    status(&result)
}

/// The exit status of a run, which has logged its error. Also a run that has stored all but one
/// page fails.
fn status(result: &Result<(), RunError>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// Reports an error that happens before there is a logger.
fn fail(error: &dyn std::fmt::Display) -> ExitCode {
    eprintln!("error: {error}");
    ExitCode::FAILURE
}

/// The arguments of another component must not start this one.
fn check(config: &Config) -> Result<(), String> {
    if config.kind == Kind::Extractor && config.name == NAME {
        return Ok(());
    }
    Err(format!(
        "`kind` must be extractor and `name` {NAME}, got `kind` {} and `name` {:?}",
        config.kind.as_str(),
        config.name
    ))
}

/// Opens the client and the database before the first request.
fn open(config: &Config) -> Result<(Client, adapter_repo_graph::Client), Box<dyn Error>> {
    let client = Client::new(config.http)?;
    let database =
        adapter_repo_graph::Client::open(&config.db_path, &config.run_id, &config.git_sha)?;
    Ok((client, database))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn config(kind: &str, name: &str) -> Config {
        let arguments = [
            "extractor",
            &format!("--kind={kind}"),
            &format!("--name={name}"),
            "--gitSha=e19b57c",
        ];
        Config::parse(arguments).unwrap()
    }

    #[test]
    fn runs_as_the_extractor_cigarworld_only() {
        assert_eq!(check(&config("extractor", "cigarworld")), Ok(()));
        for (kind, name) in [("extractor", "cigarfinder"), ("api", "api")] {
            let error = check(&config(kind, name)).unwrap_err();

            assert!(error.contains(name), "{error}");
        }
    }

    #[test]
    fn fails_if_the_run_failed() {
        let exit = |result| format!("{:?}", status(&result));
        let failure = format!("{:?}", ExitCode::FAILURE);

        assert_eq!(exit(Ok(())), format!("{:?}", ExitCode::SUCCESS));
        assert_eq!(exit(Err(RunError::Lost { lost: 1 })), failure);
        assert_eq!(exit(Err(RunError::NothingStored)), failure);
    }

    /// Both are texts: swapped, every `Commit` would be wrong without an error.
    #[test]
    fn opens_the_database_with_the_run_and_the_version() {
        let config = Config {
            db_path: ":memory:".to_owned(),
            run_id: "run-1".to_owned(),
            ..config("extractor", "cigarworld")
        };

        let (_, database) = open(&config).unwrap();

        assert_eq!(
            format!("{database:?}"),
            r#"Client { run_id: "run-1", git_sha: "e19b57c", .. }"#
        );
    }

    /// The tests of the binary rely on it: it ends the binary before the first request.
    #[test]
    fn a_database_under_a_device_cannot_be_opened() {
        let config = Config {
            db_path: "/dev/null/none.rl".to_owned(),
            ..config("extractor", "cigarworld")
        };

        assert!(open(&config).is_err());
    }
}

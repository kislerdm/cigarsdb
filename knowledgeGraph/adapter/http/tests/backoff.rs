//! Delays between the attempts: the configured back-off and `Retry-After`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use adapter_http::{BackoffDelayAlgorithm, Client, Config, Error, StatusCode};
use support::{Stub, StubTimer, URL, client, get, response, retries, retry_after};

/// The delays of a call that fails until the retries are used up.
async fn delays(config: Config) -> Vec<u128> {
    let stub = Stub::new(|_, _| Ok(response(503)));
    let (client, timer) = client(config, &stub);
    let error = client.send(get(URL)).await.err().unwrap();
    assert!(matches!(error, Error::RetriesExhausted { .. }), "{error:?}");
    timer.sleeps_ms()
}

fn config(algorithm: BackoffDelayAlgorithm, max_ms: Option<i16>) -> Config {
    Config {
        http_backoff_max_retries: 5,
        http_backoff_delay_ms_initial: 10,
        http_backoff_delay_ms_max: max_ms,
        http_backoff_delay_algorithm: algorithm,
    }
}

#[test]
fn has_the_defaults_of_the_readme() {
    assert_eq!(
        Config::default(),
        Config {
            http_backoff_max_retries: 10,
            http_backoff_delay_ms_initial: 100,
            http_backoff_delay_ms_max: None,
            http_backoff_delay_algorithm: BackoffDelayAlgorithm::Exp,
        }
    );
}

#[test]
fn reads_the_name_of_an_algorithm() {
    for (name, algorithm) in [
        ("constant", BackoffDelayAlgorithm::Constant),
        ("linear", BackoffDelayAlgorithm::Linear),
        ("exp", BackoffDelayAlgorithm::Exp),
    ] {
        assert_eq!(name.parse::<BackoffDelayAlgorithm>().unwrap(), algorithm);
    }
    let error = "random".parse::<BackoffDelayAlgorithm>().unwrap_err();
    assert!(error.to_string().contains("random"), "{error}");
}

#[tokio::test]
async fn follows_the_algorithm() {
    use BackoffDelayAlgorithm::{Constant, Exp, Linear};

    assert_eq!(delays(config(Constant, None)).await, [10, 10, 10, 10, 10]);
    assert_eq!(delays(config(Linear, None)).await, [10, 20, 30, 40, 50]);
    assert_eq!(delays(config(Exp, None)).await, [10, 20, 40, 80, 160]);
}

#[tokio::test]
async fn caps_the_delay() {
    use BackoffDelayAlgorithm::{Constant, Exp, Linear};

    assert_eq!(delays(config(Constant, Some(5))).await, [5, 5, 5, 5, 5]);
    assert_eq!(delays(config(Linear, Some(25))).await, [10, 20, 25, 25, 25]);
    assert_eq!(delays(config(Exp, Some(25))).await, [10, 20, 25, 25, 25]);
    assert_eq!(delays(config(Exp, Some(0))).await, [0, 0, 0, 0, 0]);
}

#[tokio::test]
async fn does_not_overflow_with_the_largest_arguments() {
    let largest = |algorithm| Config {
        http_backoff_max_retries: i8::MAX,
        http_backoff_delay_ms_initial: i16::MAX,
        http_backoff_delay_ms_max: None,
        http_backoff_delay_algorithm: algorithm,
    };

    let linear = delays(largest(BackoffDelayAlgorithm::Linear)).await;
    assert_eq!(linear.len(), 127);
    assert_eq!(linear[126], 127 * 32_767);

    let exp = delays(largest(BackoffDelayAlgorithm::Exp)).await;
    assert_eq!(exp.len(), 127);
    assert!(exp.is_sorted());
    assert_eq!(exp[126], u128::from(u64::MAX));

    let capped = delays(Config {
        http_backoff_delay_ms_max: Some(i16::MAX),
        ..largest(BackoffDelayAlgorithm::Exp)
    })
    .await;
    assert!(capped.iter().all(|&ms| ms == 32_767));
}

#[test]
fn rejects_negative_arguments() {
    let cases = [
        (retries(-1), "httpBackoffMaxRetries"),
        (
            Config {
                http_backoff_delay_ms_initial: -1,
                ..Config::default()
            },
            "httpBackoffDelayMsInitial",
        ),
        (
            Config {
                http_backoff_delay_ms_max: Some(-1),
                ..Config::default()
            },
            "httpBackoffDelayMsMax",
        ),
    ];
    for (config, name) in cases {
        let stub = Stub::new(|_, _| Ok(response(200)));
        let timer = Arc::new(StubTimer::default());

        let error = Client::with_transport(config, stub, timer).err().unwrap();

        assert_eq!(
            error.to_string(),
            format!("`{name}` must not be negative, got -1")
        );
    }
}

/// The delays of a call that succeeds after one reply with `Retry-After`.
async fn delay_after(value: &'static str) -> Vec<u128> {
    let stub = Stub::new(move |_, earlier| {
        Ok(if earlier == 0 {
            retry_after(429, value)
        } else {
            response(200)
        })
    });
    let (client, timer) = client(config(BackoffDelayAlgorithm::Constant, Some(5)), &stub);
    let reply = client.send(get(URL)).await.unwrap();
    assert_eq!(reply.status, StatusCode::OK);
    timer.sleeps_ms()
}

#[tokio::test]
async fn ignores_the_config_if_retry_after_is_present() {
    assert_eq!(delay_after("0").await, [0]);
    assert_eq!(delay_after("7").await, [7_000]);
    assert_eq!(delay_after("120").await, [120_000]);
}

#[tokio::test]
async fn waits_until_the_date_of_retry_after() {
    // the three forms of RFC 9110, 30 s after the time of the stub
    assert_eq!(delay_after("Sun, 06 Nov 1994 08:50:07 GMT").await, [30_000]);
    assert_eq!(
        delay_after("Sunday, 06-Nov-94 08:50:07 GMT").await,
        [30_000]
    );
    assert_eq!(delay_after("Sun Nov  6 08:50:07 1994").await, [30_000]);
}

#[tokio::test]
async fn follows_the_config_if_the_date_of_retry_after_is_over() {
    let stub = Stub::new(|_, _| Ok(retry_after(503, "Sun, 06 Nov 1994 08:49:36 GMT")));
    let (client, timer) = client(config(BackoffDelayAlgorithm::Exp, None), &stub);

    assert!(client.send(get(URL)).await.is_err());

    assert_eq!(timer.sleeps_ms(), [10, 20, 40, 80, 160]);
}

#[tokio::test]
async fn follows_the_config_if_retry_after_cannot_be_read() {
    for value in ["", "soon", "-1", "1.5"] {
        assert_eq!(delay_after(value).await, [5], "{value:?}");
    }
}

#[tokio::test]
async fn gives_up_if_retry_after_is_too_long() {
    for (value, seconds) in [
        ("121", 121),
        ("Sun, 06 Nov 1994 09:49:37 GMT", 3_600),
        ("99999999999999999999999", u64::MAX),
    ] {
        let stub = Stub::new(move |_, _| Ok(retry_after(503, value)));
        let (client, timer) = client(Config::default(), &stub);

        let error = client.send(get(URL)).await.err().unwrap();

        assert!(
            matches!(
                &error,
                Error::RetryAfterTooLong {
                    url,
                    attempts: 1,
                    status: StatusCode::SERVICE_UNAVAILABLE,
                    delay,
                } if url == URL && *delay == Duration::from_secs(seconds)
            ),
            "{error:?}"
        );
        assert!(error.to_string().contains(URL), "{error}");
        assert_eq!(timer.sleeps_ms(), [] as [u128; 0]);
        assert_eq!(stub.calls(), 1);
    }
}

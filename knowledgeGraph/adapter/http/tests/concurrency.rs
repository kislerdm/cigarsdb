//! Calls that share a client do not interfere with each other.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use adapter_http::{
    Body, Client, Config, Response, Timer, Transport, TransportError, TransportRequest,
};
use async_trait::async_trait;
use support::{Stub, get, now, response, retries};
use tokio::sync::{Barrier, Notify};

const CALLS: usize = 20;

/// Holds every attempt until all the calls have one in flight.
struct Together {
    stub: Arc<Stub>,
    barrier: Barrier,
}

#[async_trait]
impl Transport for Together {
    async fn send(&self, request: TransportRequest) -> Result<Response, TransportError> {
        self.barrier.wait().await;
        self.stub.send(request).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_calls_get_their_own_response_and_back_off() {
    // every call fails twice: the odd ones with a delay of their own given by `Retry-After`,
    // the even ones with the delays of the config
    let stub = Stub::new(|request, earlier| {
        let call: usize = request.url.rsplit('/').next().unwrap().parse().unwrap();
        Ok(match (earlier, call % 2) {
            (0 | 1, 0) => response(429),
            (0 | 1, _) => support::retry_after(429, &call.to_string()),
            _ => {
                let mut reply = response(200);
                reply.body = Body::from(request.url.clone());
                reply
            }
        })
    });
    let transport = Arc::new(Together {
        stub: stub.clone(),
        barrier: Barrier::new(CALLS),
    });
    let timer = Arc::new(support::StubTimer::default());
    let client = Client::with_transport(Config::default(), transport, timer.clone()).unwrap();

    let calls: Vec<_> = (0..CALLS)
        .map(|call| {
            let client = client.clone();
            tokio::spawn(async move {
                let url = format!("https://source.test/{call}");
                let reply = client.fetch(get(&url)).await.unwrap();
                assert_eq!(reply.body, url);
            })
        })
        .collect();
    for call in calls {
        call.await.unwrap();
    }

    assert_eq!(stub.calls(), 3 * CALLS);
    let mut sleeps = timer.sleeps_ms();
    sleeps.sort_unstable();
    let mut expected: Vec<u128> = (0..CALLS as u128)
        .flat_map(|call| match call % 2 {
            0 => [100, 200],
            _ => [1_000 * call; 2],
        })
        .collect();
    expected.sort_unstable();
    assert_eq!(sleeps, expected);
}

/// A timer that never wakes up, and tells that somebody waits for it.
#[derive(Default)]
struct Never {
    waiting: Notify,
}

#[async_trait]
impl Timer for Never {
    fn now(&self) -> SystemTime {
        now()
    }

    async fn sleep(&self, _: Duration) {
        self.waiting.notify_one();
        std::future::pending::<()>().await;
    }
}

#[tokio::test]
async fn a_call_that_backs_off_does_not_hold_up_another_one() {
    let stub = Stub::new(|request, _| {
        Ok(response(if request.url.ends_with("/failing") {
            503
        } else {
            200
        }))
    });
    let timer = Arc::new(Never::default());
    let client = Client::with_transport(retries(1), stub, timer.clone()).unwrap();

    let mut failing = tokio::spawn({
        let client = client.clone();
        async move { client.send(get("https://source.test/failing")).await }
    });
    tokio::select! {
        () = timer.waiting.notified() => {}
        reply = &mut failing => panic!("the call did not back off: {reply:?}"),
    }
    let reply = client.send(get("https://source.test/working")).await;

    assert_eq!(reply.unwrap().status.as_u16(), 200);
    assert!(!failing.is_finished());
    failing.abort();
}

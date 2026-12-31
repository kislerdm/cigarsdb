//! Smoke test of the real transport against a server on 127.0.0.1.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use adapter_http::{
    Cause, Client, Config, Error, HeaderValue, HttpTransport, Method, Request, StatusCode,
    TransportError, header,
};
use support::{StubTimer, get, retries};

/// Serves one reply per connection, and returns the requests it has read.
fn serve(
    replies: Vec<&'static str>,
    body_of_request: &'static str,
) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        replies
            .into_iter()
            .map(|reply| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 1024];
                loop {
                    let read = stream.read(&mut buffer).unwrap();
                    request.extend_from_slice(&buffer[..read]);
                    let text = String::from_utf8_lossy(&request);
                    if read == 0 || text.contains("\r\n\r\n") && text.ends_with(body_of_request) {
                        break;
                    }
                }
                stream.write_all(reply.as_bytes()).unwrap();
                String::from_utf8(request).unwrap()
            })
            .collect()
    });
    (url, server)
}

fn real_client(config: Config) -> (Client, Arc<StubTimer>) {
    let transport = Arc::new(HttpTransport::new().unwrap());
    let timer = Arc::new(StubTimer::default());
    let client = Client::with_transport(config, transport, timer.clone()).unwrap();
    (client, timer)
}

#[tokio::test]
async fn sends_and_receives_over_http() {
    let (url, server) = serve(
        vec![
            "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 2\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            "HTTP/1.1 200 OK\r\nx-page: 1\r\ncontent-length: 4\r\nconnection: close\r\n\r\ndata",
        ],
        "query",
    );
    let (client, timer) = real_client(retries(1));
    let mut request = Request::new(Method::POST, format!("{url}/products?page=1"));
    request
        .headers
        .insert(header::ACCEPT, HeaderValue::from_static("application/json"));
    request.body = "query".into();

    let reply = client.send(request).await.unwrap();

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.headers["x-page"], "1");
    assert_eq!(reply.body.bytes().await.unwrap(), "data");
    assert_eq!(timer.sleeps_ms(), [2_000]);
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 2);
    for request in requests {
        let request = request.to_lowercase();
        assert!(
            request.starts_with("post /products?page=1 http/1.1\r\n"),
            "{request}"
        );
        assert!(
            request.contains("\r\naccept: application/json\r\n"),
            "{request}"
        );
        assert!(
            request.contains("\r\nuser-agent: http-client\r\n"),
            "{request}"
        );
        assert!(request.ends_with("\r\n\r\nquery"), "{request}");
    }
}

#[tokio::test]
async fn retries_a_connection_that_is_closed_without_a_reply() {
    let (url, server) = serve(vec!["", ""], "");
    let (client, _) = real_client(retries(1));

    let error = client.send(get(&url)).await.err().unwrap();

    assert!(
        matches!(
            error,
            Error::RetriesExhausted {
                attempts: 2,
                cause: Cause::Transport(TransportError::Transient(_)),
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(server.join().unwrap().len(), 2);
}

#[tokio::test]
async fn retries_a_refused_connection() {
    let address = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap(); // the listener is closed again
    let (client, timer) = real_client(retries(2));

    let error = client
        .send(get(&format!("http://{address}/")))
        .await
        .err()
        .unwrap();

    assert!(
        matches!(error, Error::RetriesExhausted { attempts: 3, .. }),
        "{error:?}"
    );
    // the cause of the transport is not lost
    assert!(
        error.to_string().to_lowercase().contains("refused"),
        "{error}"
    );
    assert_eq!(timer.sleeps_ms(), [100, 200]);
}

#[tokio::test]
async fn does_not_retry_a_url_that_cannot_be_requested() {
    for url in ["not a url", "ftp://source.test/file"] {
        let (client, timer) = real_client(Config::default());

        let error = client.send(get(url)).await.err().unwrap();

        assert!(
            matches!(
                error,
                Error::Request {
                    attempts: 1,
                    cause: TransportError::Permanent(_),
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(timer.sleeps_ms(), [] as [u128; 0]);
    }
}

#[test]
fn builds_the_client_with_the_real_transport() {
    assert!(Client::new(Config::default()).is_ok());
}

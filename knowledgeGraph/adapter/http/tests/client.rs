//! Propagation of the requests and responses, retries and errors.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use adapter_http::{
    Body, BodyError, Bytes, Cause, Error, HeaderMap, HeaderValue, Method, Request, StatusCode,
    TransportError, header,
};
use futures_util::{StreamExt, stream};
use support::{Stub, URL, client, get, response, retries};

fn chunks(chunks: Vec<Result<&'static str, BodyError>>) -> Body {
    Body::stream(stream::iter(chunks.into_iter().map(|c| c.map(Bytes::from))))
}

fn transient(reason: &str) -> TransportError {
    TransportError::Transient(reason.to_owned())
}

#[tokio::test]
async fn propagates_the_request_attributes() {
    let stub = Stub::new(|_, _| Ok(response(200)));
    let (client, _) = client(retries(0), &stub);
    let mut headers = HeaderMap::new();
    headers.insert(header::USER_AGENT, HeaderValue::from_static("custom"));
    headers.append(header::ACCEPT, HeaderValue::from_static("application/json"));
    headers.append(header::ACCEPT, HeaderValue::from_static("text/html"));

    client
        .send(Request {
            method: Method::POST,
            url: URL.to_owned(),
            headers: headers.clone(),
            body: chunks(vec![Ok("{\"page\""), Ok(":1}")]),
        })
        .await
        .unwrap();

    let sent = stub.requests.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].method, Method::POST);
    assert_eq!(sent[0].url, URL);
    assert_eq!(sent[0].headers, headers);
    assert_eq!(sent[0].body, "{\"page\":1}");
}

#[tokio::test]
async fn sends_a_generic_user_agent_if_the_request_has_none() {
    let stub = Stub::new(|_, _| Ok(response(200)));
    let (client, _) = client(retries(0), &stub);

    client.send(get(URL)).await.unwrap();

    let sent = stub.requests.lock().unwrap();
    assert_eq!(sent[0].headers[header::USER_AGENT], "http-client");
    assert_eq!(sent[0].headers.len(), 1);
    assert!(sent[0].body.is_empty());
}

#[tokio::test]
async fn sends_the_same_request_on_every_attempt() {
    let stub = Stub::new(|_, earlier| Ok(response(if earlier < 2 { 503 } else { 200 })));
    let (client, _) = client(retries(2), &stub);
    let mut request = Request::new(Method::PUT, URL);
    request.body = chunks(vec![Ok("a"), Ok("b")]);

    client.send(request).await.unwrap();

    let sent = stub.requests.lock().unwrap();
    assert_eq!(sent.len(), 3);
    for attempt in sent.iter() {
        assert_eq!(attempt.method, Method::PUT);
        assert_eq!(attempt.headers, sent[0].headers);
        assert_eq!(attempt.body, "ab");
    }
}

#[tokio::test]
async fn fails_without_an_attempt_if_the_request_body_cannot_be_read() {
    let stub = Stub::new(|_, _| Ok(response(200)));
    let (client, _) = client(retries(2), &stub);
    let mut request = get(URL);
    request.body = chunks(vec![Ok("a"), Err(BodyError::new("disk gone"))]);

    let error = client.send(request).await.err().unwrap();

    assert!(matches!(error, Error::RequestBody { .. }), "{error:?}");
    assert!(error.to_string().contains(URL), "{error}");
    assert!(error.to_string().contains("disk gone"), "{error}");
    assert_eq!(stub.calls(), 0);
}

#[tokio::test]
async fn propagates_the_response_attributes() {
    let stub = Stub::new(|_, _| {
        let mut reply = response(201);
        reply
            .headers
            .append(header::SET_COOKIE, HeaderValue::from_static("a=1"));
        reply
            .headers
            .append(header::SET_COOKIE, HeaderValue::from_static("b=2"));
        reply.body = chunks(vec![Ok("first"), Ok("second")]);
        Ok(reply)
    });
    let (client, _) = client(retries(0), &stub);

    let mut reply = client.send(get(URL)).await.unwrap();

    assert_eq!(reply.status, StatusCode::CREATED);
    let cookies: Vec<_> = reply.headers.get_all(header::SET_COOKIE).iter().collect();
    assert_eq!(cookies, ["a=1", "b=2"]);
    assert_eq!(reply.body.next().await.unwrap().unwrap(), "first");
    assert_eq!(reply.body.next().await.unwrap().unwrap(), "second");
    assert!(reply.body.next().await.is_none());
}

#[tokio::test]
async fn returns_a_failure_of_the_response_body_without_a_retry() {
    let stub = Stub::new(|_, _| {
        let mut reply = response(200);
        reply.body = chunks(vec![Ok("half"), Err(BodyError::new("connection reset"))]);
        Ok(reply)
    });
    let (client, _) = client(retries(2), &stub);

    let reply = client.send(get(URL)).await.unwrap();
    let error = reply.body.bytes().await.unwrap_err();

    assert_eq!(
        error.to_string(),
        "failed to read the body: connection reset"
    );
    assert_eq!(stub.calls(), 1);
}

#[tokio::test]
async fn fetches_again_if_the_response_body_cannot_be_read() {
    let stub = Stub::new(|_, earlier| {
        let mut reply = response(200);
        reply.body = match earlier {
            0 => return Ok(response(503)),
            1 => chunks(vec![Ok("half"), Err(BodyError::new("connection reset"))]),
            _ => chunks(vec![Ok("the "), Ok("whole")]),
        };
        reply
            .headers
            .insert(header::ETAG, HeaderValue::from_static("page"));
        Ok(reply)
    });
    let (client, timer) = client(retries(2), &stub);

    let reply = client.fetch(get(URL)).await.unwrap();

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.headers[header::ETAG], "page");
    assert_eq!(reply.body, "the whole");
    // the failures of both kinds share the retries and the back-off
    assert_eq!(timer.sleeps_ms(), [100, 200]);
    assert_eq!(stub.calls(), 3);
}

#[tokio::test]
async fn gives_up_to_fetch_with_the_failure_of_the_response_body() {
    let stub = Stub::new(|_, _| {
        let mut reply = response(200);
        reply.body = chunks(vec![Ok("half"), Err(BodyError::new("connection reset"))]);
        Ok(reply)
    });
    let (client, _) = client(retries(1), &stub);

    let error = client.fetch(get(URL)).await.unwrap_err();

    assert!(
        matches!(
            &error,
            Error::RetriesExhausted {
                attempts: 2,
                cause: Cause::Body(_),
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!(
            "request to {URL} failed, no retries left after 2 attempt(s): failed to read the \
             body: connection reset"
        )
    );
}

#[tokio::test]
async fn retries_the_statuses_that_can_succeed_later() {
    for status in [408, 429, 500, 502, 503, 504, 507, 520, 524, 599] {
        let stub =
            Stub::new(move |_, earlier| Ok(response(if earlier == 0 { status } else { 200 })));
        let (client, timer) = client(retries(1), &stub);

        let reply = client.send(get(URL)).await.unwrap();

        assert_eq!(reply.status, StatusCode::OK, "{status}");
        assert_eq!(stub.calls(), 2, "{status}");
        assert_eq!(timer.sleeps_ms(), [100], "{status}");
    }
}

#[tokio::test]
async fn returns_the_other_statuses_as_responses() {
    for status in [
        200, 204, 304, 400, 401, 403, 404, 410, 425, 501, 505, 506, 508, 510, 511,
    ] {
        let stub = Stub::new(move |_, _| Ok(response(status)));
        let (client, timer) = client(retries(2), &stub);

        let reply = client.send(get(URL)).await.unwrap();

        assert_eq!(reply.status.as_u16(), status);
        assert_eq!(stub.calls(), 1, "{status}");
        assert_eq!(timer.sleeps_ms(), [] as [u128; 0], "{status}");
    }
}

#[tokio::test]
async fn retries_transient_transport_errors() {
    let stub = Stub::new(|_, earlier| {
        if earlier == 0 {
            Err(transient("connection refused"))
        } else {
            Ok(response(200))
        }
    });
    let (client, timer) = client(retries(1), &stub);

    let reply = client.send(get(URL)).await.unwrap();

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(timer.sleeps_ms(), [100]);
}

#[tokio::test]
async fn does_not_retry_permanent_transport_errors() {
    let stub = Stub::new(|_, _| Err(TransportError::Permanent("unsupported scheme".into())));
    let (client, timer) = client(retries(2), &stub);

    let error = client.send(get(URL)).await.err().unwrap();

    assert!(
        matches!(
            &error,
            Error::Request { url, attempts: 1, cause: TransportError::Permanent(_) } if url == URL
        ),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!("request to {URL} failed after 1 attempt(s): unsupported scheme")
    );
    assert_eq!(timer.sleeps_ms(), [] as [u128; 0]);
}

#[tokio::test]
async fn gives_up_with_the_last_status() {
    let stub = Stub::new(|_, earlier| Ok(response(if earlier < 2 { 500 } else { 429 })));
    let (client, timer) = client(retries(2), &stub);

    let error = client.send(get(URL)).await.err().unwrap();

    assert!(
        matches!(
            &error,
            Error::RetriesExhausted {
                url,
                attempts: 3,
                cause: Cause::Status(StatusCode::TOO_MANY_REQUESTS),
            } if url == URL
        ),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!(
            "request to {URL} failed, no retries left after 3 attempt(s): status 429 Too Many Requests"
        )
    );
    assert_eq!(timer.sleeps_ms(), [100, 200]);
}

#[tokio::test]
async fn gives_up_with_the_last_transport_error() {
    let stub = Stub::new(|_, earlier| Err(transient(&format!("timeout {earlier}"))));
    let (client, _) = client(retries(2), &stub);

    let error = client.send(get(URL)).await.err().unwrap();

    assert!(
        matches!(
            &error,
            Error::RetriesExhausted { attempts: 3, cause: Cause::Transport(cause), .. }
                if *cause == transient("timeout 2")
        ),
        "{error:?}"
    );
    assert!(error.to_string().contains("timeout 2"), "{error}");
}

#[tokio::test]
async fn does_not_retry_if_no_retries_are_allowed() {
    let stub = Stub::new(|_, _| Ok(response(503)));
    let (client, timer) = client(retries(0), &stub);

    let error = client.send(get(URL)).await.err().unwrap();

    assert!(
        matches!(error, Error::RetriesExhausted { attempts: 1, .. }),
        "{error:?}"
    );
    assert_eq!(timer.sleeps_ms(), [] as [u128; 0]);
}

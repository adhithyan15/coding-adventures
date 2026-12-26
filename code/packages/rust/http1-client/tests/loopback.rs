//! `HttpClient` over real sockets on the loopback interface. They live here,
//! outside the library, so that the manifest declares only what the library
//! itself does.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::let_underscore_must_use,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division_remainder_used
)]

use http1_client::*;
use http_core::BodyKind;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tcp_client::ConnectOptions;

fn serve(responses: Vec<Vec<u8>>) -> (String, Receiver<Vec<u8>>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (request_tx, request_rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&mut stream);
            let _ = request_tx.send(request);
            stream.write_all(&response).unwrap();
            stream.flush().unwrap();
        }
    });
    (format!("http://{address}"), request_rx, handle)
}

fn read_request(stream: &mut TcpStream) -> Vec<u8> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut request = Vec::new();
    let mut byte = [0_u8; 1];
    while !request.ends_with(b"\r\n\r\n") {
        let count = stream.read(&mut byte).unwrap();
        if count == 0 {
            break;
        }
        request.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&request);
    let content_length = head
        .lines()
        .find_map(|line| {
            line.strip_prefix("Content-Length: ")
                .and_then(|value| value.parse::<usize>().ok())
        })
        .unwrap_or(0);
    let mut body = vec![0; content_length];
    stream.read_exact(&mut body).unwrap();
    request.extend(body);
    request
}

fn test_client() -> HttpClient {
    HttpClient {
        connect_options: ConnectOptions {
            connect_timeout: Duration::from_secs(5),
            read_timeout: Some(Duration::from_secs(5)),
            write_timeout: Some(Duration::from_secs(5)),
            buffer_size: 1024,
        },
        ..HttpClient::default()
    }
}

#[test]
fn gets_content_length_response() {
    let response = b"HTTP/1.0 200 OK\r\n\
                     Content-Length: 5\r\n\
                     Content-Type: text/html; charset=utf-8\r\n\
                     \r\n\
                     hello"
        .to_vec();
    let (origin, requests, server) = serve(vec![response]);
    let url = format!("{origin}/docs/index.html?q=venture#top");

    let result = test_client().get(&url).unwrap();

    assert_eq!(result.head.status, 200);
    assert_eq!(result.body, b"hello");
    assert_eq!(result.final_url, url);
    assert_eq!(
        result.head.content_type(),
        Some(("text/html".to_string(), Some("utf-8".to_string())))
    );
    let request = String::from_utf8(requests.recv().unwrap()).unwrap();
    assert!(request.starts_with("GET /docs/index.html?q=venture HTTP/1.0\r\n"));
    assert!(request.contains("\r\nUser-Agent: Venture/0.1\r\n"));
    assert!(request.contains("\r\nConnection: close\r\n"));
    server.join().unwrap();
}

#[test]
fn posts_urlencoded_body_with_explicit_length() {
    let response = b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec();
    let (origin, requests, server) = serve(vec![response]);

    let result = test_client()
        .post_form(&format!("{origin}/submit"), b"q=rust+language")
        .unwrap();

    assert_eq!(result.body, b"ok");
    let request = String::from_utf8(requests.recv().unwrap()).unwrap();
    assert!(request.starts_with("POST /submit HTTP/1.0\r\n"));
    assert!(request.contains("Content-Type: application/x-www-form-urlencoded\r\n"));
    assert!(request.contains("Content-Length: 15\r\n"));
    assert!(request.ends_with("\r\n\r\nq=rust+language"));
    server.join().unwrap();
}

#[test]
fn reads_binary_body_until_eof() {
    let mut response = b"HTTP/1.0 200 OK\r\nContent-Type: image/gif\r\n\r\n".to_vec();
    response.extend_from_slice(b"a\0b");
    let (origin, _, server) = serve(vec![response]);

    let result = test_client().get(&format!("{origin}/image.gif")).unwrap();

    assert_eq!(result.body, b"a\0b");
    server.join().unwrap();
}

#[test]
fn follows_relative_redirect() {
    let first =
        b"HTTP/1.0 302 Found\r\nLocation: /target\r\nContent-Length: 0\r\n\r\n".to_vec();
    let second = b"HTTP/1.0 200 OK\r\nContent-Length: 4\r\n\r\ndone".to_vec();
    let (origin, requests, server) = serve(vec![first, second]);

    let result = test_client().get(&format!("{origin}/start")).unwrap();

    assert_eq!(result.head.status, 200);
    assert_eq!(result.body, b"done");
    assert_eq!(result.final_url, format!("{origin}/target"));
    assert!(String::from_utf8(requests.recv().unwrap())
        .unwrap()
        .starts_with("GET /start HTTP/1.0\r\n"));
    assert!(String::from_utf8(requests.recv().unwrap())
        .unwrap()
        .starts_with("GET /target HTTP/1.0\r\n"));
    server.join().unwrap();
}

#[test]
fn enforces_redirect_limit() {
    let redirect =
        b"HTTP/1.0 302 Found\r\nLocation: /again\r\nContent-Length: 0\r\n\r\n".to_vec();
    let (origin, _, server) = serve(vec![redirect.clone(), redirect.clone(), redirect]);
    let mut client = test_client();
    client.max_redirects = 2;

    let error = client.get(&format!("{origin}/start")).unwrap_err();

    assert!(matches!(
        error,
        HttpClientError::TooManyRedirects { limit: 2 }
    ));
    server.join().unwrap();
}

#[test]
fn rejects_oversized_declared_body_before_allocating() {
    let response = b"HTTP/1.0 200 OK\r\nContent-Length: 6\r\n\r\nabcdef".to_vec();
    let (origin, _, server) = serve(vec![response]);
    let mut client = test_client();
    client.max_body_bytes = 5;

    let error = client.get(&origin).unwrap_err();

    assert!(matches!(
        error,
        HttpClientError::ResponseBodyTooLarge { limit: 5 }
    ));
    server.join().unwrap();
}

#[test]
fn rejects_oversized_eof_body() {
    let response = b"HTTP/1.0 200 OK\r\n\r\nabcdef".to_vec();
    let (origin, _, server) = serve(vec![response]);
    let mut client = test_client();
    client.max_body_bytes = 5;

    let error = client.get(&origin).unwrap_err();

    assert!(matches!(
        error,
        HttpClientError::ResponseBodyTooLarge { limit: 5 }
    ));
    server.join().unwrap();
}

#[test]
fn rejects_chunked_http11_response() {
    let response =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ntest\r\n0\r\n\r\n".to_vec();
    let (origin, _, server) = serve(vec![response]);

    let error = test_client().get(&origin).unwrap_err();

    assert!(matches!(
        error,
        HttpClientError::UnsupportedBodyFraming(BodyKind::Chunked)
    ));
    server.join().unwrap();
}

#[test]
fn rejects_incomplete_response_head() {
    let response = b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\n".to_vec();
    let (origin, _, server) = serve(vec![response]);

    let error = test_client().get(&origin).unwrap_err();

    assert!(matches!(error, HttpClientError::IncompleteResponseHead));
    server.join().unwrap();
}

#[test]
fn rejects_response_head_line_over_limit() {
    let response = b"HTTP/1.0 200 This-reason-is-too-long\r\n\r\n".to_vec();
    let (origin, _, server) = serve(vec![response]);
    let mut client = test_client();
    client.max_head_bytes = 16;

    let error = client.get(&origin).unwrap_err();

    assert!(matches!(
        error,
        HttpClientError::ResponseHeadTooLarge { limit: 16 }
    ));
    server.join().unwrap();
}

#[test]
fn validates_scheme_credentials_and_request_metadata_before_connecting() {
    assert!(matches!(
        test_client().get("https://example.test/"),
        Err(HttpClientError::UnsupportedScheme(scheme)) if scheme == "https"
    ));
    assert!(matches!(
        test_client().get("http://user@example.test/"),
        Err(HttpClientError::UnsupportedCredentials)
    ));
    assert!(matches!(
        test_client().get("http:///missing"),
        Err(HttpClientError::MissingHost)
    ));

    let mut client = test_client();
    client.user_agent = "Venture\r\nInjected: yes".to_string();
    assert!(matches!(
        client.get("http://example.test/"),
        Err(HttpClientError::InvalidHeaderValue { name: "User-Agent" })
    ));
    assert!(matches!(
        test_client().get("http://example.test/bad path"),
        Err(HttpClientError::InvalidRequestTarget)
    ));
    assert!(matches!(
        test_client().get("http://bad\nhost/"),
        Err(HttpClientError::InvalidHeaderValue { name: "Host" })
    ));
}

/// Many servers (async Node, uvicorn, Go handlers watching the request
/// context) treat read-EOF before their response as the client going away.
/// This one does the same: having read the whole request, it looks for
/// EOF and, if it finds it, closes without answering.
///
/// EOF from a half-close is already queued when the request has been read,
/// while a correct client sends nothing more, so the peek ends in a
/// timeout. The timeout only bounds how long the server looks for the
/// abort; a slow machine cannot make a correct client fail here.
#[test]
fn does_not_half_close_before_reading_the_response() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_request(&mut stream);
        stream
            .set_read_timeout(Some(Duration::from_millis(500)))
            .unwrap();
        if matches!(stream.read(&mut [0_u8; 1]), Ok(0)) {
            return true; // client abort: close without responding
        }
        stream
            .write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .unwrap();
        false
    });

    let result = test_client().get(&format!("http://{address}/"));

    let saw_abort = server.join().unwrap();
    assert!(!saw_abort, "client half-closed before the response");
    assert_eq!(result.unwrap().body, b"ok");
}

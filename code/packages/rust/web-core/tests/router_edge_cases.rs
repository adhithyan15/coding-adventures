//! C5-2: conduit router edge pins (web-core).
//!
//! The main suite pins static/params/404/405/first-wins/case-fold.
//! This file pins normalization edges (trailing slashes, `//`
//! collapse, root, dup registration) plus two probed behaviors.
//! Spec: `/tmp/c5-router-edges-spec.md`. Tests only; no src changes.

use std::net::SocketAddr;

use embeddable_http_server::HttpRequest;
use http_core::{Header, HttpVersion, RequestHead};
use tcp_runtime::{ConnectionId, TcpConnectionInfo};
use web_core::router::{RouteLookupResult, Router};
use web_core::{WebApp, WebResponse};

fn make_http_request(method: &str, target: &str) -> HttpRequest {
    HttpRequest {
        connection: TcpConnectionInfo {
            id: ConnectionId(0),
            peer_addr: SocketAddr::from(([127, 0, 0, 1], 1024)),
            local_addr: SocketAddr::from(([127, 0, 0, 1], 3000)),
        },
        head: RequestHead {
            method: method.to_string(),
            target: target.to_string(),
            version: HttpVersion { major: 1, minor: 1 },
            headers: vec![Header {
                name: "Host".into(),
                value: "localhost".into(),
            }],
        },
        body: Vec::new(),
    }
}

#[test]
fn trailing_slash_matches_both_directions() {
    let mut router = Router::new();
    router.get("/hello", |_| WebResponse::text("hi"));
    assert!(matches!(
        router.lookup("GET", "/hello/"),
        RouteLookupResult::Matched(_)
    ));

    let mut slash_pattern = Router::new();
    slash_pattern.get("/hello/", |_| WebResponse::text("hi"));
    assert!(matches!(
        slash_pattern.lookup("GET", "/hello"),
        RouteLookupResult::Matched(_)
    ));
}

#[test]
fn duplicate_registration_first_handler_wins() {
    let mut app = WebApp::new();
    app.get("/dup", |_| WebResponse::text("first"));
    app.get("/dup", |_| WebResponse::text("second"));
    let resp = app.handle(make_http_request("GET", "/dup"));
    assert_eq!(resp.body, b"first");
}

#[test]
fn same_pattern_two_methods_each_match() {
    let mut app = WebApp::new();
    app.get("/items", |_| WebResponse::text("get-items"));
    app.post("/items", |_| WebResponse::text("post-items"));
    let get = app.handle(make_http_request("GET", "/items"));
    assert_eq!(get.body, b"get-items");
    let post = app.handle(make_http_request("POST", "/items"));
    assert_eq!(post.body, b"post-items");

    // Same pattern, third method: 405, not 404.
    let mut router = Router::new();
    router.get("/items", |_| WebResponse::text("get-items"));
    router.post("/items", |_| WebResponse::text("post-items"));
    assert!(matches!(
        router.lookup("PUT", "/items"),
        RouteLookupResult::MethodNotAllowed
    ));
}

#[test]
fn double_slash_collapses() {
    let mut router = Router::new();
    router.get("/a/b", |_| WebResponse::text("ab"));
    assert!(matches!(
        router.lookup("GET", "/a//b"),
        RouteLookupResult::Matched(_)
    ));
}

#[test]
fn root_pattern_matches_root() {
    let mut router = Router::new();
    router.get("/", |_| WebResponse::text("root"));
    assert!(matches!(
        router.lookup("GET", "/"),
        RouteLookupResult::Matched(_)
    ));
}

#[test]
fn method_mismatch_under_normalization_is_405_not_404() {
    let mut router = Router::new();
    router.get("/a", |_| WebResponse::text("a"));
    assert!(matches!(
        router.lookup("POST", "/a/"),
        RouteLookupResult::MethodNotAllowed
    ));
}

#[test]
fn lookup_does_not_strip_queries_itself() {
    // Doc-vs-code note: the router module doc says path matching
    // strips the query string, but that happens in the caller
    // (`WebApp::handle` splits the target before `lookup`). Direct
    // `lookup` with a query misses. Pinning the direct behavior; a
    // lookup-level strip would be a separate behavior change.
    let mut router = Router::new();
    router.get("/hello", |_| WebResponse::text("hi"));
    assert!(matches!(
        router.lookup("GET", "/hello?x=1"),
        RouteLookupResult::NotFound
    ));
}

#[test]
fn empty_pattern_matches_root() {
    let mut router = Router::new();
    router.add("GET", "", |_| WebResponse::text("empty"));
    assert!(matches!(
        router.lookup("GET", "/"),
        RouteLookupResult::Matched(_)
    ));
}

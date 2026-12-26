//! The fake server side of a connection, a fake clock and a seeded generator,
//! shared by the test binaries.

#![allow(
    dead_code,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::integer_division_remainder_used
)]

use http1_client::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;
use tcp_client::{ConnectOptions, TcpError};

// ── Fake transport ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Connect,
    Write,
    Flush,
    Read,
}

#[derive(Default)]
pub struct Script {
    pub responses: VecDeque<Vec<u8>>,
    pub ops: Vec<Op>,
    /// Largest piece one read hands out; 0 means no cap.
    pub segment: usize,
    /// Time that passes during each operation.
    pub tick: Duration,
    pub now: Duration,
    /// Extra bytes a read returns beyond what was asked (a broken transport).
    pub overrun: usize,
    pub requested_reads: Vec<usize>,
    pub requests: Vec<Vec<u8>>,
    pub hosts: Vec<(String, u16)>,
    pub options: Vec<ConnectOptions>,
}

impl Script {
    fn step(&mut self, op: Op) -> Result<(), TcpError> {
        self.ops.push(op);
        self.now += self.tick;
        Ok(())
    }
}

#[derive(Clone, Default)]
pub struct Fake(pub Rc<RefCell<Script>>);

impl Fake {
    pub fn serving(responses: &[&[u8]]) -> Self {
        let fake = Self::default();
        fake.0.borrow_mut().responses = responses.iter().map(|r| r.to_vec()).collect();
        fake
    }

    pub fn get(&self, client: &HttpClient) -> Result<HttpResponse, HttpClientError> {
        client.get_with(self, self, "http://example.test/page")
    }

    pub fn ops(&self) -> Vec<Op> {
        self.0.borrow().ops.clone()
    }
}

impl Clock for Fake {
    fn now(&self) -> Duration {
        self.0.borrow().now
    }
}

impl Connector for Fake {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        let mut script = self.0.borrow_mut();
        script.hosts.push((host.to_string(), port));
        script.options.push(options.clone());
        script.step(Op::Connect)?;
        script.requests.push(Vec::new());
        Ok(Box::new(Stream {
            script: self.0.clone(),
            input: script.responses.pop_front().unwrap_or_default().into(),
        }))
    }
}

pub struct Stream {
    script: Rc<RefCell<Script>>,
    input: VecDeque<u8>,
}

impl Connection for Stream {
    fn write_all(&mut self, data: &[u8]) -> Result<(), TcpError> {
        let mut script = self.script.borrow_mut();
        script.step(Op::Write)?;
        script.requests.last_mut().unwrap().extend_from_slice(data);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), TcpError> {
        self.script.borrow_mut().step(Op::Flush)
    }

    fn read_chunk(&mut self, max_bytes: usize) -> Result<Vec<u8>, TcpError> {
        let mut script = self.script.borrow_mut();
        script.step(Op::Read)?;
        script.requested_reads.push(max_bytes);
        if script.overrun > 0 {
            return Ok(vec![b'x'; max_bytes + script.overrun]);
        }
        let cap = match script.segment {
            0 => usize::MAX,
            n => n,
        };
        let count = max_bytes.min(cap).min(self.input.len());
        Ok(self.input.drain(..count).collect())
    }
}

pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    pub fn text(&mut self, alphabet: &[u8], max: usize) -> String {
        (0..self.below(max + 1))
            .map(|_| alphabet[self.below(alphabet.len())] as char)
            .collect()
    }
}

pub const OK: &[u8] = b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok";
pub const INTERIM: &[u8] = b"HTTP/1.1 103 Early Hints\r\nLink: </a.css>\r\n\r\n";

pub fn client() -> HttpClient {
    HttpClient::new()
}

pub fn fails_with(response: &[u8], client: &HttpClient) -> HttpClientError {
    Fake::serving(&[response]).get(client).unwrap_err()
}

pub fn response(headers: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = format!("HTTP/1.0 200 OK\r\n{headers}\r\n").into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

pub const URL: &str = "http://example.test/page";

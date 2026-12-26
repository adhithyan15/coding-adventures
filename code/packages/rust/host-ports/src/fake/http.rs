//! Port 2: a server in memory, behind a wire that fails.
//!
//! The "server" is a closure the test supplies, so the test can see whether a
//! request reached it. That matters: several faults look the same to the
//! caller and differ only in what the server did.
//!
//! | [`HttpEffect`] | server acts | caller sees |
//! |----------------|-------------|-------------|
//! | `Fail(e)`      | no          | `Err(e)` |
//! | `ReplyLost(e)` | yes         | `Err(e)` |
//! | `Status`       | no          | that status |
//! | `Truncate`     | yes         | a cut body |
//! | `Oversized`    | yes         | `TooLarge` |
//! | `NotJson`      | yes         | an HTML page |
//! | `Duplicate`    | twice       | the second reply |
//! | `Slow`         | yes         | the reply, or `Timeout` |

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::time::Duration;

use fault_plan::FaultPlan;
use mono_clock::{MonoClock, SimClock, Wait};

use crate::{HttpError, HttpRequest, HttpResponse, HttpTransport};

/// The one operation a plan can be aimed at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HttpOp;

/// What goes wrong with one exchange. See the module table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HttpEffect {
    Fail(HttpError),
    ReplyLost(HttpError),
    Status {
        status: u16,
        retry_after_s: Option<u32>,
    },
    Truncate {
        keep: usize,
    },
    Oversized,
    NotJson,
    Duplicate,
    Slow(Duration),
}

/// What the far end does with a request that reaches it.
pub type Server = Box<dyn FnMut(&HttpRequest) -> HttpResponse>;

/// The HTTP fake.
pub struct FakeHttp {
    clock: SimClock,
    server: Server,
    plan: FaultPlan<HttpOp, HttpEffect>,
    received: Vec<HttpRequest>,
}

/// The most requests remembered.
const MAX_RECEIVED: usize = 4096;

impl FakeHttp {
    pub fn new(clock: SimClock, server: Server) -> Self {
        FakeHttp {
            clock,
            server,
            plan: FaultPlan::new(),
            received: Vec::new(),
        }
    }

    pub fn inject(&mut self, effect: HttpEffect) {
        self.plan.queue(HttpOp, effect);
    }

    /// Every request that reached the server, in order.
    pub fn received(&self) -> &[HttpRequest] {
        &self.received
    }

    fn serve(&mut self, request: &HttpRequest) -> HttpResponse {
        if self.received.len() < MAX_RECEIVED {
            self.received.push(request.clone());
        }
        (self.server)(request)
    }
}

/// The last word on a reply: it must fit what the caller allowed.
fn bounded(reply: HttpResponse, max: usize) -> Result<HttpResponse, HttpError> {
    if reply.body.len() > max && !flawed!(reply_limit_ignored) {
        Err(HttpError::TooLarge)
    } else {
        Ok(reply)
    }
}

impl HttpTransport for FakeHttp {
    fn send(&mut self, request: &HttpRequest, wait: Wait) -> Result<HttpResponse, HttpError> {
        if wait.is_expired(self.clock.now()) {
            return Err(HttpError::Timeout);
        }
        let max = request.max_response;
        let reply = match self.plan.next(HttpOp) {
            Some(HttpEffect::Fail(error)) => return Err(error),
            Some(HttpEffect::ReplyLost(error)) => {
                self.serve(request);
                return Err(error);
            }
            Some(HttpEffect::Status {
                status,
                retry_after_s,
            }) => HttpResponse {
                status,
                retry_after_s,
                body: Vec::new(),
            },
            Some(HttpEffect::Truncate { keep }) => {
                let mut reply = self.serve(request);
                reply.body.truncate(keep);
                reply
            }
            Some(HttpEffect::Oversized) => {
                self.serve(request);
                return Err(HttpError::TooLarge);
            }
            Some(HttpEffect::NotJson) => {
                let mut reply = self.serve(request);
                reply.body = b"<html>".to_vec();
                reply
            }
            Some(HttpEffect::Duplicate) => {
                self.serve(request);
                self.serve(request)
            }
            Some(HttpEffect::Slow(by)) => {
                let reply = self.serve(request);
                self.clock.advance(by);
                if wait == Wait::NoWait || wait.is_expired(self.clock.now()) {
                    return Err(HttpError::Timeout);
                }
                reply
            }
            None => self.serve(request),
        };
        bounded(reply, max)
    }
}

//! # stream-reactor
//!
//! Generic byte-stream reactor built on top of `transport-platform`.
//!
//! This crate owns listener acceptance, per-stream state, queued writes, and
//! neutral byte-stream handler progression without committing to one protocol.

use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use transport_platform::{
    AdoptableFd, BindAddress, CloseKind, ListenerId, ListenerOptions, PlatformError, PlatformEvent,
    ReadOutcome, StreamId, StreamInterest, StreamOptions, TransportPlatform, WakeHandle,
    WriteOutcome,
};

const DEFAULT_MAX_CONNECTIONS: usize = 1_024;
const DEFAULT_MAX_PENDING_WRITE_BYTES: usize = 64 * 1024;
const DEFAULT_READ_BUFFER_SIZE: usize = 4096;
const DEFAULT_POLL_TIMEOUT_MS: u64 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConnectionId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamConnectionInfo {
    /// The address the peer connected to (the listener's address where the
    /// platform cannot say).
    pub local_addr: SocketAddr,
    pub id: ConnectionId,
    pub peer_addr: SocketAddr,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StreamHandlerResult {
    pub write: Vec<u8>,
    pub close: bool,
    pub defer_read: bool,
}

impl StreamHandlerResult {
    pub fn write(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            write: bytes.into(),
            close: false,
            defer_read: false,
        }
    }

    pub const fn close() -> Self {
        Self {
            write: Vec::new(),
            close: true,
            defer_read: false,
        }
    }

    pub const fn defer_read() -> Self {
        Self {
            write: Vec::new(),
            close: false,
            defer_read: true,
        }
    }

    pub fn write_and_close(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            write: bytes.into(),
            close: true,
            defer_read: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StreamReactorOptions {
    pub listener: ListenerOptions,
    pub stream: StreamOptions,
    /// This reactor's shard index within a sharded runtime (0 for a lone reactor).
    /// It is baked into the low bits of every [`ConnectionId`] this reactor hands
    /// out, so a mailbox can route a write to the one reactor that owns the
    /// connection using pure arithmetic — no shared registry.  See [`StreamReactor`].
    pub shard_index: u64,
    /// Number of low bits reserved for the shard index: `ceil(log2(worker_count))`.
    /// `0` for a single reactor, which makes [`ConnectionId`]s identical to the
    /// original unsharded scheme (a sequence counter starting at 1).
    pub shard_bits: u32,
    /// Whether this reactor accepts new connections on its own listener (`true`,
    /// the default).  A fan-out *worker* sets this `false`: it still binds a
    /// listener (the constructor requires one) but switches its accept interest
    /// off and ignores its accept readiness, so it serves only connections
    /// handed to it by adoption — direct connects to its throwaway port are
    /// never served, closing an otherwise-open ingress.
    pub accept_connections: bool,
    pub read_buffer_size: usize,
    pub max_connections: usize,
    pub max_pending_write_bytes: usize,
    pub poll_timeout: Duration,
}

impl Default for StreamReactorOptions {
    fn default() -> Self {
        Self {
            listener: ListenerOptions::default(),
            stream: StreamOptions::default(),
            shard_index: 0,
            shard_bits: 0,
            accept_connections: true,
            read_buffer_size: DEFAULT_READ_BUFFER_SIZE,
            max_connections: DEFAULT_MAX_CONNECTIONS,
            max_pending_write_bytes: DEFAULT_MAX_PENDING_WRITE_BYTES,
            poll_timeout: Duration::from_millis(DEFAULT_POLL_TIMEOUT_MS),
        }
    }
}

impl PartialEq for StreamReactorOptions {
    fn eq(&self, other: &Self) -> bool {
        self.listener == other.listener
            && self.stream == other.stream
            && self.shard_index == other.shard_index
            && self.shard_bits == other.shard_bits
            && self.accept_connections == other.accept_connections
            && self.read_buffer_size == other.read_buffer_size
            && self.max_connections == other.max_connections
            && self.max_pending_write_bytes == other.max_pending_write_bytes
            && self.poll_timeout == other.poll_timeout
    }
}

impl Eq for StreamReactorOptions {}

/// Limits a server facing an untrusted network needs, all off by default.
///
/// ```text
///  accept ──► too many in all?      ──► server_full_reply, close
///         └─► too many from this IP? ─► peer_full_reply, close
///  open   ──► not answered within request_deadline ─► timeout_reply, close
///  output ──► not drained within write_deadline    ─► drop
/// ```
///
/// `request_deadline` counts from accept until the handler asks for the
/// connection to close, so it suits one-request-per-connection protocols: it
/// defeats a client that sends its request a byte at a time, which no
/// idle timeout does. Leave it `None` for long-lived connections. When it is
/// set and `write_deadline` is not, it bounds queued output too: otherwise a
/// client that asks and never reads keeps its place for ever.
///
/// The per-peer cap counts one exact IP address. An IPv6 client usually holds
/// a whole /64 and can use a new address for each connection, so against such
/// a client only `max_connections` holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionPolicy {
    /// Open connections one peer IP address may hold.
    pub max_connections_per_peer: Option<usize>,
    pub request_deadline: Option<Duration>,
    /// Longest queued output may wait for the peer to take all of it.
    pub write_deadline: Option<Duration>,
    /// Sent (best effort) when `request_deadline` passes.
    pub timeout_reply: Vec<u8>,
    /// Sent (best effort) instead of silently closing at `max_connections`.
    pub server_full_reply: Vec<u8>,
    /// Likewise at `max_connections_per_peer`.
    pub peer_full_reply: Vec<u8>,
}

/// The first and the longest pause after a failed `accept`. Each failure in a
/// row doubles it: 10, 20, 40 ... 640 ms, then a second.
const ACCEPT_RETRY_PAUSE: Duration = Duration::from_millis(10);
const ACCEPT_RETRY_PAUSE_MAX: Duration = Duration::from_secs(1);

/// Failures in a row, about a minute of them, after which a listener with no
/// connection left to free anything up is given up on.
const ACCEPT_GIVE_UP: u32 = 64;

fn accept_pause(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    (ACCEPT_RETRY_PAUSE * (1 << doublings)).min(ACCEPT_RETRY_PAUSE_MAX)
}

#[derive(Clone)]
pub struct StopHandle(Arc<AtomicBool>);

impl StopHandle {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[derive(Clone, Default)]
pub struct StreamMailbox {
    commands: Arc<Mutex<VecDeque<StreamMailboxCommand>>>,
    /// Optional cross-thread trigger that interrupts the owning reactor's `poll`
    /// the instant a command is enqueued, so an off-reactor write flushes without
    /// waiting for the poll timeout.  `None` on platforms whose wakeup primitive
    /// can't be shared across threads (the reactor then drains on its next poll).
    wake: Option<WakeHandle>,
}

impl StreamMailbox {
    pub fn send(&self, connection_id: ConnectionId, bytes: impl Into<Vec<u8>>) {
        self.push(StreamMailboxCommand::Write {
            connection_id,
            bytes: bytes.into(),
            close: false,
        });
    }

    pub fn send_and_close(&self, connection_id: ConnectionId, bytes: impl Into<Vec<u8>>) {
        self.push(StreamMailboxCommand::Write {
            connection_id,
            bytes: bytes.into(),
            close: true,
        });
    }

    pub fn close(&self, connection_id: ConnectionId) {
        self.push(StreamMailboxCommand::Close { connection_id });
    }

    pub fn pause_reads(&self, connection_id: ConnectionId) {
        self.push(StreamMailboxCommand::PauseReads { connection_id });
    }

    pub fn resume_reads(&self, connection_id: ConnectionId) {
        self.push(StreamMailboxCommand::ResumeReads { connection_id });
    }

    pub fn resume_all_reads(&self) {
        self.push(StreamMailboxCommand::ResumeAllReads);
    }

    /// Hand a freshly-accepted socket to *this* reactor to own and serve.
    ///
    /// This is the receiving end of an **accept fan-out**: an acceptor thread
    /// accepts connections on a single listener (needed where `SO_REUSEPORT`
    /// doesn't load-balance, e.g. macOS/BSD) and round-robins each accepted socket
    /// to a worker reactor's mailbox.  Ownership of `fd` transfers to the reactor,
    /// which adopts it via [`TransportPlatform::adopt_stream`] and then drives it
    /// like any connection it accepted itself.  The enqueue wakes the reactor (if
    /// it has a wake handle), so the connection is adopted promptly rather than at
    /// the next poll timeout.
    pub fn adopt_connection(&self, fd: AdoptableFd, peer_addr: SocketAddr) {
        self.push(StreamMailboxCommand::AdoptConnection { fd, peer_addr });
    }

    fn push(&self, command: StreamMailboxCommand) {
        // Enqueue *first*, then wake: the reactor, once interrupted, must already
        // see the command in the queue.  (`serve` drains at both the top and
        // bottom of every poll cycle, so a wake that races mid-cycle is still
        // caught.)
        self.commands
            .lock()
            .expect("stream mailbox mutex poisoned")
            .push_back(command);
        if let Some(wake) = &self.wake {
            // Best-effort: a failed wake just means the reactor flushes on its
            // next poll timeout instead of immediately — never a lost command.
            let _ = wake.wake();
        }
    }

    fn drain(&self) -> Vec<StreamMailboxCommand> {
        self.commands
            .lock()
            .expect("stream mailbox mutex poisoned")
            .drain(..)
            .collect()
    }
}

#[derive(Debug)]
enum StreamMailboxCommand {
    Write {
        connection_id: ConnectionId,
        bytes: Vec<u8>,
        close: bool,
    },
    Close {
        connection_id: ConnectionId,
    },
    PauseReads {
        connection_id: ConnectionId,
    },
    ResumeReads {
        connection_id: ConnectionId,
    },
    ResumeAllReads,
    /// Adopt an externally-accepted socket (the fan-out receiving path).  Unlike
    /// the other commands this carries no `ConnectionId` — the reactor mints one
    /// when it adopts the socket — so it is handled in `drain_mailbox` directly.
    AdoptConnection {
        fd: AdoptableFd,
        peer_addr: SocketAddr,
    },
}

type StateInit<S> = Arc<dyn Fn(StreamConnectionInfo) -> S + Send + Sync + 'static>;
type StatefulHandler<S> =
    Arc<dyn Fn(StreamConnectionInfo, &mut S, &[u8]) -> StreamHandlerResult + Send + Sync + 'static>;
type CloseHandler<S> = Arc<dyn Fn(StreamConnectionInfo, S) + Send + Sync + 'static>;

struct ConnectionState<S> {
    info: StreamConnectionInfo,
    app_state: S,
    pending_write: Vec<u8>,
    deferred_reads: VecDeque<Vec<u8>>,
    peer_closed: bool,
    read_paused: bool,
    close_when_flushed: bool,
    /// When the connection was accepted, for `request_deadline`.
    opened: Instant,
    /// Since when output has been waiting, for `write_deadline`.
    write_since: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadChunkOutcome {
    Applied,
    Deferred,
    CloseNow,
}

pub struct StreamReactor<P, S = ()> {
    platform: P,
    listener: ListenerId,
    listener_addr: SocketAddr,
    connections: BTreeMap<StreamId, ConnectionState<S>>,
    connection_index: BTreeMap<ConnectionId, StreamId>,
    next_connection_id: u64,
    /// Low bits stamped into every `ConnectionId` to identify this reactor as the
    /// owning shard; `shard_bits` is how many low bits are reserved for it.
    shard_index: u64,
    shard_bits: u32,
    stop_flag: Arc<AtomicBool>,
    mailbox: StreamMailbox,
    read_buffer_size: usize,
    max_connections: usize,
    max_pending_write_bytes: usize,
    poll_timeout: Duration,
    /// `false` for a fan-out worker: its own listener must never be served.
    accept_connections: bool,
    stream_options: StreamOptions,
    policy: ConnectionPolicy,
    /// When to try `accept` again after it failed. Until then the listener
    /// is not watched, so a platform that keeps reporting it cannot spin us.
    accept_retry_at: Option<Instant>,
    /// Failed `accept` calls since the last one that worked.
    accept_failures: u32,
    /// Test-only defect: let a failed adoption end `serve`, as it once did.
    #[cfg(test)]
    adopt_errors_are_fatal: bool,
    state_init: StateInit<S>,
    handler: StatefulHandler<S>,
    on_close: CloseHandler<S>,
}

impl<P: TransportPlatform> StreamReactor<P, ()> {
    pub fn bind<F>(
        platform: P,
        address: BindAddress,
        options: StreamReactorOptions,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        F: Fn(StreamConnectionInfo, &[u8]) -> StreamHandlerResult + Send + Sync + 'static,
    {
        StreamReactor::bind_with_state(
            platform,
            address,
            options,
            |_| (),
            move |info, _, bytes| handler(info, bytes),
            |_, _| {},
        )
    }
}

impl<P: TransportPlatform, S: Send + 'static> StreamReactor<P, S> {
    pub fn bind_with_state<I, F, C>(
        mut platform: P,
        address: BindAddress,
        options: StreamReactorOptions,
        init: I,
        handler: F,
        on_close: C,
    ) -> Result<Self, PlatformError>
    where
        I: Fn(StreamConnectionInfo) -> S + Send + Sync + 'static,
        F: Fn(StreamConnectionInfo, &mut S, &[u8]) -> StreamHandlerResult + Send + Sync + 'static,
        C: Fn(StreamConnectionInfo, S) + Send + Sync + 'static,
    {
        let listener = platform
            .bind_listener(address, options.listener)
            .map_err(|error| {
                PlatformError::ProviderFault(format!("bind listener resource: {error}"))
            })?;
        let listener_addr = platform.local_addr(listener).map_err(|error| {
            PlatformError::ProviderFault(format!("read listener address: {error}"))
        })?;
        // A fan-out worker (`accept_connections == false`) binds a listener but
        // must never accept on its own port — it serves only adopted
        // connections.  "Never enable interest" is not enough on its own: the
        // kqueue and IOCP providers arm a new listener at bind (IOCP even posts
        // AcceptEx operations), so interest is switched *off* explicitly, and
        // `serve` also ignores accept readiness from such a listener.  A direct
        // connect to the throwaway port is therefore never served, which closes
        // it as an ingress around the acceptor.
        platform
            .set_listener_interest(listener, options.accept_connections)
            .map_err(|error| {
                PlatformError::ProviderFault(format!("set listener interest: {error}"))
            })?;

        // Register a wakeup and grab a cross-thread handle for the mailbox, so an
        // off-reactor write can interrupt `poll` and flush at once instead of
        // waiting out the poll timeout.  Best-effort: if the platform can't create
        // a wakeup or can't share it across threads (the default `wake_handle`
        // returns `Unsupported`, e.g. on Windows), the mailbox just has no handle
        // and the reactor drains on its next poll timeout exactly as before.
        let wake = match platform.create_wakeup() {
            Ok(wakeup) => platform.wake_handle(wakeup).ok(),
            Err(_) => None,
        };
        let mailbox = StreamMailbox {
            commands: Arc::new(Mutex::new(VecDeque::new())),
            wake,
        };

        Ok(Self {
            platform,
            listener,
            listener_addr,
            connections: BTreeMap::new(),
            connection_index: BTreeMap::new(),
            next_connection_id: 1,
            shard_index: options.shard_index,
            shard_bits: options.shard_bits,
            stop_flag: Arc::new(AtomicBool::new(false)),
            mailbox,
            read_buffer_size: options.read_buffer_size.max(1),
            max_connections: options.max_connections.max(1),
            max_pending_write_bytes: options.max_pending_write_bytes.max(1),
            poll_timeout: options.poll_timeout,
            accept_connections: options.accept_connections,
            stream_options: options.stream,
            policy: ConnectionPolicy::default(),
            accept_retry_at: None,
            accept_failures: 0,
            #[cfg(test)]
            adopt_errors_are_fatal: false,
            state_init: Arc::new(init),
            handler: Arc::new(handler),
            on_close: Arc::new(on_close),
        })
    }

    /// Set the limits for connections accepted from now on.
    pub fn set_connection_policy(&mut self, policy: ConnectionPolicy) {
        self.policy = policy;
    }

    pub fn set_max_connections(&mut self, max_connections: usize) {
        self.max_connections = max_connections.max(1);
    }

    pub fn set_max_pending_write_bytes(&mut self, max_pending_write_bytes: usize) {
        self.max_pending_write_bytes = max_pending_write_bytes.max(1);
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.listener_addr
    }

    pub fn stop_handle(&self) -> StopHandle {
        StopHandle(Arc::clone(&self.stop_flag))
    }

    pub fn mailbox(&self) -> StreamMailbox {
        self.mailbox.clone()
    }

    pub fn serve(&mut self) -> Result<(), PlatformError> {
        // NOTE: we deliberately do NOT reset `stop_flag` here.  The flag starts
        // `false` at construction, so a reset would be redundant on first serve —
        // but it would also create a race: a `stop()` that arrives after the
        // serve thread is spawned but before this loop begins would be silently
        // erased, leaving the loop running forever (observed via JNI, where the
        // caller can request stop before the background serve thread starts).
        // A `stop()` must never be lost, so the flag is honoured as-is.
        let mut events = Vec::new();
        while !self.stop_flag.load(Ordering::SeqCst) {
            self.drain_mailbox()?;
            let wait = match self.accept_retry_at {
                Some(at) => self
                    .poll_timeout
                    .min(at.saturating_duration_since(Instant::now())),
                None => self.poll_timeout,
            };
            match self.platform.poll(Some(wait), &mut events) {
                Ok(()) => {}
                Err(PlatformError::Interrupted) => continue,
                Err(error) => return Err(error),
            }
            for event in &events {
                match event {
                    PlatformEvent::ListenerAcceptReady { listener }
                        if *listener == self.listener
                            && self.accept_connections
                            && self.accept_retry_at.is_none() =>
                    {
                        self.accept_ready()?;
                    }
                    PlatformEvent::StreamReadable { stream } => {
                        self.read_ready(*stream)?;
                    }
                    PlatformEvent::StreamWritable { stream } => {
                        self.write_ready(*stream)?;
                    }
                    PlatformEvent::StreamClosed { stream, kind } => {
                        self.stream_closed(*stream, *kind)?;
                    }
                    PlatformEvent::Error { resource, error } => match resource {
                        transport_platform::ResourceId::Listener(listener)
                            if *listener == self.listener =>
                        {
                            return Err(error.clone());
                        }
                        transport_platform::ResourceId::Stream(stream) => {
                            self.close_connection(*stream)?;
                        }
                        _ => {}
                    },
                    // A mailbox wakeup: its only job is to break us out of `poll`.
                    // The mailbox drain at the bottom of this loop iteration does
                    // the actual work, so there is nothing to handle here.
                    PlatformEvent::Wakeup { .. } => {}
                    _ => {}
                }
            }
            self.drain_mailbox()?;
            // Readiness is reported once (edge-triggered) on some platforms,
            // so ask again rather than wait to be told.
            if self.accept_retry_at.is_some_and(|at| Instant::now() >= at) {
                self.accept_retry_at = None;
                self.platform.set_listener_interest(self.listener, true)?;
                self.accept_ready()?;
            }
            self.enforce_deadlines()?;
        }
        self.shutdown_all()
    }

    fn accept_ready(&mut self) -> Result<(), PlatformError> {
        loop {
            // A failed accept (the peer already reset, no descriptors left) is
            // about one connection, not about the server: keep serving.
            let accepted = match self.platform.accept(self.listener) {
                Ok(Some(accepted)) => {
                    self.accept_failures = 0;
                    accepted
                }
                Ok(None) => {
                    self.accept_failures = 0;
                    return Ok(());
                }
                // `Interrupted` (EINTR) means a signal cut the system call short
                // before it took a connection off the backlog, so nothing is
                // lost by asking again at once.
                Err(PlatformError::Interrupted) => continue,
                // The listener itself is gone: no later call can work.
                Err(
                    error @ (PlatformError::InvalidResource
                    | PlatformError::ResourceClosed
                    | PlatformError::Unsupported(_)),
                ) => return Err(error),
                Err(error) => {
                    self.accept_failures = self.accept_failures.saturating_add(1);
                    // While connections are open, closing one may free what
                    // is short (descriptors), so they are never abandoned.
                    if self.accept_failures >= ACCEPT_GIVE_UP && self.connections.is_empty() {
                        return Err(error);
                    }
                    self.platform.set_listener_interest(self.listener, false)?;
                    self.accept_retry_at =
                        Some(Instant::now() + accept_pause(self.accept_failures));
                    return Ok(());
                }
            };
            if let Some(reply) = self.refusal(accepted.peer_addr) {
                self.refuse(accepted.stream, &reply)?;
            } else if self
                .register_connection(accepted.stream, accepted.peer_addr)
                .is_err()
            {
                self.close_stream_raw(accepted.stream)?;
            }
        }
    }

    /// `Some(reply)` if a new connection from `peer` must be turned away.
    fn refusal(&self, peer: SocketAddr) -> Option<Vec<u8>> {
        if self.connections.len() >= self.max_connections {
            return Some(self.policy.server_full_reply.clone());
        }
        let limit = self.policy.max_connections_per_peer?;
        let held = self
            .connections
            .values()
            .filter(|state| state.info.peer_addr.ip() == peer.ip())
            .count();
        (held >= limit).then(|| self.policy.peer_full_reply.clone())
    }

    /// One non-blocking write of a short reply, then close. A peer that
    /// cannot take it is not waited for.
    fn refuse(&mut self, stream: StreamId, reply: &[u8]) -> Result<(), PlatformError> {
        if !reply.is_empty() {
            let _ = self.platform.write(stream, reply);
        }
        self.close_stream_raw(stream)
    }

    /// Close connections that have run out of time (see [`ConnectionPolicy`]).
    /// Runs every turn of the loop, so deadlines are kept to within
    /// `poll_timeout`.
    fn enforce_deadlines(&mut self) -> Result<(), PlatformError> {
        let request = self.policy.request_deadline;
        let write = self.policy.write_deadline.or(request);
        if request.is_none() && write.is_none() {
            return Ok(());
        }
        let now = Instant::now();
        let (mut drop_now, mut late) = (Vec::new(), Vec::new());
        for (stream, state) in &mut self.connections {
            if state.pending_write.is_empty() {
                state.write_since = None;
            } else {
                let since = *state.write_since.get_or_insert(now);
                if write.is_some_and(|d| now.duration_since(since) >= d) {
                    drop_now.push(*stream);
                    continue;
                }
            }
            if !state.close_when_flushed
                && !state.peer_closed
                && request.is_some_and(|d| now.duration_since(state.opened) >= d)
            {
                late.push(*stream);
            }
        }
        for stream in drop_now {
            self.close_connection(stream)?;
        }
        for stream in late {
            let Some(mut state) = self.connections.remove(&stream) else {
                continue;
            };
            state
                .pending_write
                .extend_from_slice(&self.policy.timeout_reply);
            state.close_when_flushed = true;
            if self.should_close_after_io(&state) {
                self.close_connection_with_state(stream, state)?;
            } else {
                self.platform
                    .set_stream_interest(stream, self.interest_for(&state))?;
                self.connections.insert(stream, state);
            }
        }
        Ok(())
    }

    fn register_connection(
        &mut self,
        stream: StreamId,
        peer_addr: SocketAddr,
    ) -> Result<(), PlatformError> {
        self.platform
            .configure_stream(stream, self.stream_options)?;
        self.platform
            .set_stream_interest(stream, StreamInterest::readable())?;

        // Every ConnectionId encodes its owning shard in the low bits:
        //
        //     id = (sequence << shard_bits) | shard_index
        //
        // so a `TcpMailbox` can route a write to the one reactor that owns the
        // connection with pure arithmetic — no shared registry and no cross-shard
        // atomic on the accept hot path.  Uniqueness holds because the low
        // `shard_bits` distinguish the shard and the high bits carry this
        // reactor's own monotonic sequence.  For a lone reactor (`shard_bits == 0`,
        // `shard_index == 0`) the id is just `sequence`, byte-identical to the
        // original unsharded scheme.
        let sequence = self.next_connection_id;
        self.next_connection_id += 1;
        let connection_id = ConnectionId((sequence << self.shard_bits) | self.shard_index);
        let info = StreamConnectionInfo {
            local_addr: self
                .platform
                .stream_local_addr(stream)
                .unwrap_or(self.listener_addr),
            id: connection_id,
            peer_addr,
        };
        self.connection_index.insert(connection_id, stream);
        self.connections.insert(
            stream,
            ConnectionState {
                info,
                app_state: (self.state_init)(info),
                pending_write: Vec::new(),
                deferred_reads: VecDeque::new(),
                peer_closed: false,
                read_paused: false,
                close_when_flushed: false,
                opened: Instant::now(),
                write_since: None,
            },
        );
        Ok(())
    }

    /// Adopt a socket handed in by a fan-out acceptor (the receiving half of the
    /// accept fan-out).  The platform `adopt_stream` primitive does no admission
    /// control, so the connection cap is enforced here: if the reactor is full the
    /// `fd` is dropped (closing the socket) rather than admitted.  A failed adopt
    /// drops just this one connection — `adopt_stream` already consumed/closed the
    /// `fd` — instead of tearing down the reactor.  So does a failure to set the
    /// adopted stream up (the client may have reset it meanwhile): it is closed,
    /// as `accept_ready` closes one of its own.
    fn adopt_connection(
        &mut self,
        fd: AdoptableFd,
        peer_addr: SocketAddr,
    ) -> Result<(), PlatformError> {
        match self.platform.adopt_stream(fd) {
            Ok(stream) => match self.refusal(peer_addr) {
                Some(reply) => self.refuse(stream, &reply),
                None => {
                    if let Err(_error) = self.register_connection(stream, peer_addr) {
                        #[cfg(test)]
                        if self.adopt_errors_are_fatal {
                            return Err(_error);
                        }
                        self.close_stream_raw(stream)?;
                    }
                    Ok(())
                }
            },
            Err(_) => Ok(()),
        }
    }

    fn drain_mailbox(&mut self) -> Result<(), PlatformError> {
        for command in self.mailbox.drain() {
            match command {
                StreamMailboxCommand::ResumeAllReads => self.resume_all_reads()?,
                // Adoption mints a fresh connection, so it bypasses the
                // ConnectionId-keyed `apply_mailbox_command` path entirely.
                StreamMailboxCommand::AdoptConnection { fd, peer_addr } => {
                    self.adopt_connection(fd, peer_addr)?
                }
                other => self.apply_mailbox_command(other)?,
            }
        }
        Ok(())
    }

    fn apply_mailbox_command(
        &mut self,
        command: StreamMailboxCommand,
    ) -> Result<(), PlatformError> {
        let connection_id = match &command {
            StreamMailboxCommand::Write { connection_id, .. } => *connection_id,
            StreamMailboxCommand::Close { connection_id } => *connection_id,
            StreamMailboxCommand::PauseReads { connection_id } => *connection_id,
            StreamMailboxCommand::ResumeReads { connection_id } => *connection_id,
            StreamMailboxCommand::ResumeAllReads => return self.resume_all_reads(),
            // Both of these are handled in `drain_mailbox` before reaching here;
            // the arms keep the match exhaustive.
            StreamMailboxCommand::AdoptConnection { .. } => return Ok(()),
        };

        let Some(stream) = self.connection_index.get(&connection_id).copied() else {
            return Ok(());
        };
        let Some(mut state) = self.connections.remove(&stream) else {
            self.connection_index.remove(&connection_id);
            return Ok(());
        };

        let mut close_now = false;
        match command {
            StreamMailboxCommand::Write { bytes, close, .. } => {
                if !bytes.is_empty() {
                    if state.pending_write.len().saturating_add(bytes.len())
                        > self.max_pending_write_bytes
                    {
                        close_now = true;
                    } else {
                        state.pending_write.extend_from_slice(&bytes);
                    }
                }
                if close {
                    state.close_when_flushed = true;
                }
            }
            StreamMailboxCommand::Close { .. } => {
                state.close_when_flushed = true;
            }
            StreamMailboxCommand::PauseReads { .. } => {
                state.read_paused = true;
            }
            StreamMailboxCommand::ResumeReads { .. } => {
                state.read_paused = false;
                return self.progress_reads_with_state(stream, state);
            }
            StreamMailboxCommand::ResumeAllReads | StreamMailboxCommand::AdoptConnection { .. } => {
                unreachable!("handled before dispatch")
            }
        }

        if close_now || self.should_close_after_io(&state) {
            self.close_connection_with_state(stream, state)
        } else {
            self.platform
                .set_stream_interest(stream, self.interest_for(&state))?;
            self.connections.insert(stream, state);
            Ok(())
        }
    }

    fn read_ready(&mut self, stream: StreamId) -> Result<(), PlatformError> {
        let Some(state) = self.connections.remove(&stream) else {
            return Ok(());
        };

        if state.read_paused {
            self.platform
                .set_stream_interest(stream, self.interest_for(&state))?;
            self.connections.insert(stream, state);
            return Ok(());
        }

        self.progress_reads_with_state(stream, state)
    }

    fn progress_reads_with_state(
        &mut self,
        stream: StreamId,
        mut state: ConnectionState<S>,
    ) -> Result<(), PlatformError> {
        if state.pending_write.len() >= self.max_pending_write_bytes {
            self.platform
                .set_stream_interest(stream, self.interest_for(&state))?;
            self.connections.insert(stream, state);
            return Ok(());
        }

        let mut close_now = false;
        let mut buffer = vec![0u8; self.read_buffer_size];

        while let Some(chunk) = state.deferred_reads.pop_front() {
            match self.apply_read_chunk(&mut state, &chunk) {
                ReadChunkOutcome::Applied => {}
                ReadChunkOutcome::Deferred => {
                    state.deferred_reads.push_front(chunk);
                    state.read_paused = true;
                    break;
                }
                ReadChunkOutcome::CloseNow => {
                    close_now = true;
                    break;
                }
            }

            if self.should_close_after_io(&state) {
                break;
            }
        }

        loop {
            if close_now || state.read_paused || state.close_when_flushed || state.peer_closed {
                break;
            }
            match self.platform.read(stream, &mut buffer) {
                Ok(ReadOutcome::Read(n)) => {
                    let chunk = &buffer[..n];
                    match self.apply_read_chunk(&mut state, chunk) {
                        ReadChunkOutcome::Applied => {}
                        ReadChunkOutcome::Deferred => {
                            state.deferred_reads.push_back(chunk.to_vec());
                            state.read_paused = true;
                            break;
                        }
                        ReadChunkOutcome::CloseNow => {
                            close_now = true;
                            break;
                        }
                    }
                    if n < buffer.len() {
                        break;
                    }
                }
                Ok(ReadOutcome::WouldBlock) => break,
                Ok(ReadOutcome::Closed) => {
                    state.peer_closed = true;
                    break;
                }
                // EINTR: the call was cut short before any byte moved. The
                // connection is healthy, so ask again. The socket is
                // non-blocking, so the retry cannot stall the loop; it ends in
                // data, `WouldBlock`, end of stream or a real error. This arm
                // must stay above the catch-all below.
                Err(PlatformError::Interrupted) => continue,
                // A per-connection read error (e.g. ECONNRESET from a client that
                // vanished) must close ONLY this connection and run its close
                // callback — never propagate out of `serve` and tear down the
                // whole event loop. Otherwise a single hostile or crashed client
                // would take every other connection down with it.
                Err(_) => {
                    close_now = true;
                    break;
                }
            }
        }

        if close_now || self.should_close_after_io(&state) {
            self.close_connection_with_state(stream, state)
        } else {
            self.platform
                .set_stream_interest(stream, self.interest_for(&state))?;
            self.connections.insert(stream, state);
            Ok(())
        }
    }

    fn apply_read_chunk(&self, state: &mut ConnectionState<S>, bytes: &[u8]) -> ReadChunkOutcome {
        let result = (self.handler)(state.info, &mut state.app_state, bytes);
        if result.defer_read {
            return ReadChunkOutcome::Deferred;
        }
        if !result.write.is_empty() {
            if state.pending_write.len().saturating_add(result.write.len())
                > self.max_pending_write_bytes
            {
                return ReadChunkOutcome::CloseNow;
            }
            state.pending_write.extend_from_slice(&result.write);
        }
        if result.close {
            state.close_when_flushed = true;
        }
        ReadChunkOutcome::Applied
    }

    fn write_ready(&mut self, stream: StreamId) -> Result<(), PlatformError> {
        let Some(mut state) = self.connections.remove(&stream) else {
            return Ok(());
        };

        let mut close_now = false;
        while !state.pending_write.is_empty() {
            match self.platform.write(stream, &state.pending_write) {
                Ok(WriteOutcome::Wrote(n)) => {
                    state.pending_write.drain(..n);
                }
                Ok(WriteOutcome::WouldBlock) => break,
                Ok(WriteOutcome::Closed) => {
                    close_now = true;
                    break;
                }
                // EINTR: no byte was accepted, so `pending_write` is still exactly
                // what the peer has not been sent. Offering it again neither loses
                // nor duplicates data.
                Err(PlatformError::Interrupted) => continue,
                // A per-connection write error (e.g. broken pipe to a client that
                // vanished) closes ONLY this connection — like the read path, it
                // must never tear down the event loop for everyone else.
                Err(_) => {
                    close_now = true;
                    break;
                }
            }
        }

        if close_now || self.should_close_after_io(&state) {
            self.close_connection_with_state(stream, state)
        } else {
            self.platform
                .set_stream_interest(stream, self.interest_for(&state))?;
            self.connections.insert(stream, state);
            Ok(())
        }
    }

    fn stream_closed(&mut self, stream: StreamId, kind: CloseKind) -> Result<(), PlatformError> {
        let Some(mut state) = self.connections.remove(&stream) else {
            return Ok(());
        };

        match kind {
            CloseKind::ReadClosed => {
                state.peer_closed = true;
                if self.should_close_after_io(&state) {
                    self.close_connection_with_state(stream, state)
                } else {
                    self.platform
                        .set_stream_interest(stream, self.interest_for(&state))?;
                    self.connections.insert(stream, state);
                    Ok(())
                }
            }
            CloseKind::WriteClosed | CloseKind::FullyClosed | CloseKind::Reset => {
                self.close_connection_with_state(stream, state)
            }
        }
    }

    fn interest_for(&self, state: &ConnectionState<S>) -> StreamInterest {
        if state.pending_write.is_empty() {
            if state.read_paused || state.peer_closed || state.close_when_flushed {
                StreamInterest::none()
            } else {
                StreamInterest::readable()
            }
        } else if state.read_paused || state.peer_closed || state.close_when_flushed {
            StreamInterest {
                readable: false,
                writable: true,
            }
        } else {
            StreamInterest::readable_writable()
        }
    }

    fn should_close_after_io(&self, state: &ConnectionState<S>) -> bool {
        state.pending_write.is_empty() && (state.peer_closed || state.close_when_flushed)
    }

    fn resume_all_reads(&mut self) -> Result<(), PlatformError> {
        let streams = self
            .connections
            .iter()
            .filter_map(|(stream, state)| state.read_paused.then_some(*stream))
            .collect::<Vec<_>>();
        for stream in streams {
            let Some(mut state) = self.connections.remove(&stream) else {
                continue;
            };
            state.read_paused = false;
            self.progress_reads_with_state(stream, state)?;
        }
        Ok(())
    }

    fn close_connection(&mut self, stream: StreamId) -> Result<(), PlatformError> {
        if let Some(state) = self.connections.remove(&stream) {
            self.close_connection_with_state(stream, state)
        } else {
            self.close_stream_raw(stream)
        }
    }

    fn close_connection_with_state(
        &mut self,
        stream: StreamId,
        state: ConnectionState<S>,
    ) -> Result<(), PlatformError> {
        self.connection_index.remove(&state.info.id);
        (self.on_close)(state.info, state.app_state);
        self.close_stream_raw(stream)
    }

    fn close_stream_raw(&mut self, stream: StreamId) -> Result<(), PlatformError> {
        match self.platform.close_stream(stream) {
            Ok(()) => Ok(()),
            Err(PlatformError::InvalidResource | PlatformError::ResourceClosed) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn shutdown_all(&mut self) -> Result<(), PlatformError> {
        let streams = self.connections.keys().copied().collect::<Vec<_>>();
        for stream in streams {
            self.close_connection(stream)?;
        }
        self.connection_index.clear();
        match self.platform.close_listener(self.listener) {
            Ok(()) => Ok(()),
            Err(PlatformError::InvalidResource | PlatformError::ResourceClosed) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
impl StreamReactor<transport_platform::bsd::KqueueTransportPlatform, ()> {
    pub fn bind_kqueue<A, F>(addr: A, handler: F) -> Result<Self, PlatformError>
    where
        A: std::net::ToSocketAddrs,
        F: Fn(StreamConnectionInfo, &[u8]) -> StreamHandlerResult + Send + Sync + 'static,
    {
        let address = addr
            .to_socket_addrs()
            .map_err(PlatformError::from)?
            .next()
            .ok_or_else(|| PlatformError::Io("no socket addresses resolved".into()))?;
        let platform = transport_platform::bsd::KqueueTransportPlatform::new()?;
        Self::bind(
            platform,
            BindAddress::Ip(address),
            StreamReactorOptions::default(),
            handler,
        )
    }
}

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
impl<S: Send + 'static> StreamReactor<transport_platform::bsd::KqueueTransportPlatform, S> {
    pub fn bind_kqueue_with_state<A, I, F, C>(
        addr: A,
        options: StreamReactorOptions,
        init: I,
        handler: F,
        on_close: C,
    ) -> Result<Self, PlatformError>
    where
        A: std::net::ToSocketAddrs,
        I: Fn(StreamConnectionInfo) -> S + Send + Sync + 'static,
        F: Fn(StreamConnectionInfo, &mut S, &[u8]) -> StreamHandlerResult + Send + Sync + 'static,
        C: Fn(StreamConnectionInfo, S) + Send + Sync + 'static,
    {
        let address = addr
            .to_socket_addrs()
            .map_err(PlatformError::from)?
            .next()
            .ok_or_else(|| PlatformError::Io("no socket addresses resolved".into()))?;
        let platform = transport_platform::bsd::KqueueTransportPlatform::new()?;
        Self::bind_with_state(
            platform,
            BindAddress::Ip(address),
            options,
            init,
            handler,
            on_close,
        )
    }
}

#[cfg(all(
    test,
    any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )
))]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpStream};
    use std::sync::{Arc, Barrier, Mutex};
    use std::thread;

    #[test]
    fn serves_many_concurrent_echo_clients_without_crashing() {
        let mut reactor = StreamReactor::bind_kqueue(("127.0.0.1", 0), |_, bytes| {
            StreamHandlerResult::write(bytes.to_vec())
        })
        .expect("bind");
        let addr = reactor.local_addr();
        let stop = reactor.stop_handle();

        let server = thread::spawn(move || reactor.serve());

        let client_count = 24usize;
        let barrier = Arc::new(Barrier::new(client_count));
        let mut clients = Vec::new();

        for i in 0..client_count {
            let barrier = Arc::clone(&barrier);
            clients.push(thread::spawn(move || -> Result<Vec<u8>, String> {
                barrier.wait();
                let mut stream = TcpStream::connect(addr).map_err(|e| e.to_string())?;
                let payload = format!("client-{i}-payload").into_bytes();
                stream.write_all(&payload).map_err(|e| e.to_string())?;
                stream
                    .shutdown(Shutdown::Write)
                    .map_err(|e| e.to_string())?;

                let mut echoed = Vec::new();
                stream.read_to_end(&mut echoed).map_err(|e| e.to_string())?;
                Ok(echoed)
            }));
        }

        for (i, client) in clients.into_iter().enumerate() {
            let echoed = client.join().expect("client thread").expect("client io");
            assert_eq!(echoed, format!("client-{i}-payload").into_bytes());
        }

        stop.stop();
        let result = server.join().expect("server thread");
        assert!(result.is_ok(), "server should exit cleanly: {result:?}");
    }

    #[test]
    fn connection_ids_encode_the_shard_index_in_their_low_bits() {
        // Stand a lone reactor up as if it were shard 1 of a 4-shard runtime
        // (shard_bits = 2).  Every ConnectionId it allocates must carry `1` in its
        // low two bits and a non-zero sequence in the high bits, so a routed
        // mailbox can send a write back to exactly this reactor.
        let seen = Arc::new(Mutex::new(Vec::<u64>::new()));
        let seen_in_handler = Arc::clone(&seen);
        let options = StreamReactorOptions {
            shard_index: 1,
            shard_bits: 2,
            ..StreamReactorOptions::default()
        };
        let mut reactor = StreamReactor::bind_kqueue_with_state(
            ("127.0.0.1", 0),
            options,
            |_| (),
            move |info, _, bytes| {
                seen_in_handler
                    .lock()
                    .expect("seen mutex poisoned")
                    .push(info.id.0);
                StreamHandlerResult::write(bytes.to_vec())
            },
            |_, _| {},
        )
        .expect("bind");
        let addr = reactor.local_addr();
        let stop = reactor.stop_handle();
        let server = thread::spawn(move || reactor.serve());

        for _ in 0..3 {
            let mut stream = TcpStream::connect(addr).expect("connect");
            stream.write_all(b"x").expect("write");
            stream.shutdown(Shutdown::Write).expect("shutdown");
            let mut echoed = Vec::new();
            stream.read_to_end(&mut echoed).expect("read echo");
            assert_eq!(echoed, b"x");
        }

        stop.stop();
        server.join().expect("server thread").expect("serve");

        let ids = seen.lock().expect("seen mutex poisoned").clone();
        assert_eq!(ids.len(), 3, "every connection should be observed");
        for id in ids {
            assert_eq!(id & 0b11, 1, "shard index must occupy the low 2 bits: {id}");
            assert!(
                id >> 2 >= 1,
                "the sequence (high bits) must start at 1: {id}"
            );
        }
    }

    #[test]
    fn off_reactor_mailbox_write_wakes_the_reactor_immediately() {
        // Give the reactor a deliberately huge poll timeout (30s).  Without a
        // cross-thread wakeup, a mailbox write enqueued from another thread would
        // sit until the next socket event or that timeout — so the client's 3s
        // read would fail.  The wake handle interrupts `poll` at once, so the
        // write flushes in milliseconds.  A regression that drops the wake makes
        // this test fail (the read times out), not merely run slow.
        let seen = Arc::new(Mutex::new(Vec::<ConnectionId>::new()));
        let seen_in_handler = Arc::clone(&seen);
        let options = StreamReactorOptions {
            poll_timeout: Duration::from_secs(30),
            ..StreamReactorOptions::default()
        };
        let mut reactor = StreamReactor::bind_kqueue_with_state(
            ("127.0.0.1", 0),
            options,
            |_| (),
            move |info, _, _| {
                seen_in_handler
                    .lock()
                    .expect("seen mutex poisoned")
                    .push(info.id);
                StreamHandlerResult::default() // do not reply from the handler
            },
            |_, _| {},
        )
        .expect("bind");
        let addr = reactor.local_addr();
        let mailbox = reactor.mailbox();
        let stop = reactor.stop_handle();
        let server = thread::spawn(move || reactor.serve());

        let mut client = TcpStream::connect(addr).expect("connect");
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("read timeout");
        client.write_all(b"ping").expect("write");

        let mut id = None;
        for _ in 0..300 {
            if let Some(first) = seen.lock().expect("seen mutex poisoned").first().copied() {
                id = Some(first);
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let id = id.expect("handler should observe the connection");

        let start = std::time::Instant::now();
        mailbox.send(id, b"pong".to_vec());
        let mut buf = [0u8; 4];
        client
            .read_exact(&mut buf)
            .expect("off-reactor write should arrive promptly");
        assert_eq!(&buf, b"pong");
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "wake should flush in ms, took {:?}",
            start.elapsed()
        );

        stop.stop();
        // The reactor is back in its 30s poll; wake it so it sees the stop flag.
        mailbox.resume_all_reads();
        server.join().expect("server thread").expect("serve");
    }

    #[test]
    fn concurrent_off_reactor_wakes_do_not_corrupt_the_reactor() {
        // Hammer the cross-thread wake from many threads while the reactor serves
        // real clients.  This exercises the duplicated-fd wake handle for data
        // races / use-after-free and is the test to run under ThreadSanitizer.
        let mut reactor = StreamReactor::bind_kqueue(("127.0.0.1", 0), |_, bytes| {
            StreamHandlerResult::write(bytes.to_vec())
        })
        .expect("bind");
        let addr = reactor.local_addr();
        let mailbox = reactor.mailbox();
        let stop = reactor.stop_handle();
        let server = thread::spawn(move || reactor.serve());

        // 8 threads each firing thousands of wakes (resume_all_reads enqueues a
        // command and wakes; send targets mostly-unknown ids, drained and dropped).
        let wakers: Vec<_> = (0..8)
            .map(|_| {
                let mailbox = mailbox.clone();
                thread::spawn(move || {
                    for n in 0..2000u64 {
                        mailbox.resume_all_reads();
                        // Target ids far above any real connection's sequence so a
                        // speculative send is always dropped (id miss) rather than
                        // injecting bytes into a live client's stream.
                        mailbox.send(ConnectionId(1_000_000 + n), b"x".to_vec());
                    }
                })
            })
            .collect();

        // Meanwhile real clients must still echo correctly.
        for i in 0..12 {
            let mut stream = TcpStream::connect(addr).expect("connect");
            let payload = format!("client-{i}").into_bytes();
            stream.write_all(&payload).expect("write");
            stream.shutdown(Shutdown::Write).expect("shutdown");
            let mut echoed = Vec::new();
            stream.read_to_end(&mut echoed).expect("read echo");
            assert_eq!(echoed, payload);
        }

        for waker in wakers {
            waker.join().expect("waker thread");
        }
        stop.stop();
        mailbox.resume_all_reads(); // break the final poll
        server.join().expect("server thread").expect("serve");
    }

    #[test]
    fn adopts_an_externally_accepted_connection_via_the_mailbox() {
        // The reactor has its own (unused) listener; we hand it a connection that
        // a SEPARATE "acceptor" listener accepted, via the `adopt_connection`
        // mailbox command — the receiving half of the accept fan-out.  The reactor
        // must then serve the adopted connection (echo) exactly as if it had
        // accepted the socket itself.
        use std::os::fd::OwnedFd;

        let mut reactor = StreamReactor::bind_kqueue(("127.0.0.1", 0), |_, bytes| {
            StreamHandlerResult::write(bytes.to_vec())
        })
        .expect("bind reactor");
        let mailbox = reactor.mailbox();
        let stop = reactor.stop_handle();
        let server = thread::spawn(move || reactor.serve());

        // A separate listener stands in for the fan-out acceptor thread.
        let acceptor = std::net::TcpListener::bind("127.0.0.1:0").expect("bind acceptor");
        let acc_addr = acceptor.local_addr().expect("acceptor addr");
        let mut client = TcpStream::connect(acc_addr).expect("connect to acceptor");
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        let (accepted, peer) = acceptor.accept().expect("acceptor accept");

        // Hand the accepted socket to the reactor (ownership transfers).
        mailbox.adopt_connection(OwnedFd::from(accepted), peer);

        // The reactor now owns and echoes the adopted connection.
        client.write_all(b"adopted").expect("client write");
        let mut buffer = [0u8; 7];
        client.read_exact(&mut buffer).expect("client read echo");
        assert_eq!(&buffer, b"adopted");

        stop.stop();
        mailbox.resume_all_reads(); // wake the reactor so it sees the stop flag
        server.join().expect("server thread").expect("serve");
    }

    #[test]
    fn rejects_connections_above_the_configured_cap() {
        let mut reactor = StreamReactor::bind_kqueue(("127.0.0.1", 0), |_, bytes| {
            StreamHandlerResult::write(bytes.to_vec())
        })
        .expect("bind");
        reactor.set_max_connections(2);
        let addr = reactor.local_addr();

        let client_a = TcpStream::connect(addr).expect("connect a");
        let client_b = TcpStream::connect(addr).expect("connect b");
        for _ in 0..8 {
            reactor.accept_ready().expect("accept first batch");
            if reactor.connections.len() == 2 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            reactor.connections.len(),
            2,
            "two clients should be admitted"
        );

        let client_c = TcpStream::connect(addr).expect("connect c");
        reactor.accept_ready().expect("reject over-limit client");
        assert_eq!(
            reactor.connections.len(),
            2,
            "reactor should refuse connections past the configured cap"
        );

        drop(client_a);
        drop(client_b);
        drop(client_c);
    }

    #[test]
    fn closes_connections_that_exceed_the_pending_write_budget() {
        let mut reactor = StreamReactor::bind_kqueue(("127.0.0.1", 0), |_, _| {
            StreamHandlerResult::write(vec![1u8; 64])
        })
        .expect("bind");
        reactor.set_max_pending_write_bytes(32);
        let addr = reactor.local_addr();

        let mut client = TcpStream::connect(addr).expect("connect");
        client.write_all(b"trigger").expect("write request");
        for _ in 0..8 {
            reactor.accept_ready().expect("accept client");
            if reactor.connections.len() == 1 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let stream = *reactor
            .connections
            .keys()
            .next()
            .expect("accepted connection stream");
        for _ in 0..20 {
            reactor
                .read_ready(stream)
                .expect("overflowing write budget should close cleanly");
            if !reactor.connections.contains_key(&stream) {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !reactor.connections.contains_key(&stream),
            "reactor should drop streams whose queued output exceeds the limit"
        );
    }

    #[test]
    fn preserves_connection_state_across_multiple_reads() {
        let mut reactor = StreamReactor::bind_kqueue_with_state(
            ("127.0.0.1", 0),
            StreamReactorOptions::default(),
            |_| Vec::<u8>::new(),
            |_, state, bytes| {
                state.extend_from_slice(bytes);
                if state.ends_with(b"\n") {
                    StreamHandlerResult::write(state.clone())
                } else {
                    StreamHandlerResult::default()
                }
            },
            |_, _| {},
        )
        .expect("bind");
        let addr = reactor.local_addr();

        let mut client = TcpStream::connect(addr).expect("connect");
        client.write_all(b"hel").expect("write first fragment");
        for _ in 0..8 {
            reactor.accept_ready().expect("accept client");
            if reactor.connections.len() == 1 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let stream = *reactor
            .connections
            .keys()
            .next()
            .expect("accepted connection stream");
        reactor.read_ready(stream).expect("first partial read");

        let mut probe = [0u8; 16];
        client
            .set_read_timeout(Some(Duration::from_millis(50)))
            .expect("read timeout");
        let err = client.read(&mut probe).expect_err("no response yet");
        assert!(
            matches!(
                err.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
            "expected no response before newline, got {err}"
        );

        client.write_all(b"lo\n").expect("write second fragment");
        for _ in 0..8 {
            reactor.read_ready(stream).expect("second read");
            reactor.write_ready(stream).expect("flush response");
            if reactor
                .connections
                .get(&stream)
                .map(|state| state.pending_write.is_empty())
                .unwrap_or(true)
            {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let mut echoed = [0u8; 6];
        let mut saw_echo = false;
        for _ in 0..8 {
            if reactor.connections.contains_key(&stream) {
                reactor.read_ready(stream).expect("progress readable state");
                if reactor.connections.contains_key(&stream) {
                    reactor
                        .write_ready(stream)
                        .expect("progress writable state");
                }
            }
            match client.read_exact(&mut echoed) {
                Ok(()) => {
                    saw_echo = true;
                    break;
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(err) => panic!("read echoed frame: {err}"),
            }
        }
        assert!(
            saw_echo,
            "client should eventually observe the echoed frame"
        );
        assert_eq!(&echoed, b"hello\n");
    }

    #[test]
    fn invokes_close_callback_once_with_final_state() {
        let closed = Arc::new(Mutex::new(Vec::<(ConnectionId, Vec<u8>)>::new()));
        let closed_observer = Arc::clone(&closed);
        let mut reactor = StreamReactor::bind_kqueue_with_state(
            ("127.0.0.1", 0),
            StreamReactorOptions::default(),
            |_| Vec::<u8>::new(),
            |_, state, bytes| {
                state.extend_from_slice(bytes);
                StreamHandlerResult::close()
            },
            move |info, state| {
                closed_observer
                    .lock()
                    .expect("close observer mutex poisoned")
                    .push((info.id, state));
            },
        )
        .expect("bind");
        let addr = reactor.local_addr();

        let mut client = TcpStream::connect(addr).expect("connect");
        client.write_all(b"bye").expect("write request");
        for _ in 0..8 {
            reactor.accept_ready().expect("accept client");
            if reactor.connections.len() == 1 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let stream = *reactor
            .connections
            .keys()
            .next()
            .expect("accepted connection stream");
        for _ in 0..8 {
            if !reactor.connections.contains_key(&stream) {
                break;
            }
            reactor.read_ready(stream).expect("read request");
            thread::sleep(Duration::from_millis(5));
        }

        let observed = closed.lock().expect("close observer mutex poisoned");
        assert_eq!(observed.len(), 1, "close callback should run exactly once");
        assert_eq!(observed[0].1, b"bye".to_vec());
    }

    #[test]
    fn mailbox_can_queue_delayed_writes_after_read_handler_returns() {
        let seen = Arc::new(Mutex::new(Vec::<ConnectionId>::new()));
        let seen_in_handler = Arc::clone(&seen);
        let mut reactor = StreamReactor::bind_kqueue_with_state(
            ("127.0.0.1", 0),
            StreamReactorOptions::default(),
            |_| (),
            move |info, _, _| {
                seen_in_handler
                    .lock()
                    .expect("seen mutex poisoned")
                    .push(info.id);
                StreamHandlerResult::default()
            },
            |_, _| {},
        )
        .expect("bind");
        let mailbox = reactor.mailbox();
        let addr = reactor.local_addr();

        let mut client = TcpStream::connect(addr).expect("connect");
        client.write_all(b"request").expect("write request");
        for _ in 0..8 {
            reactor.accept_ready().expect("accept client");
            if reactor.connections.len() == 1 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let stream = *reactor
            .connections
            .keys()
            .next()
            .expect("accepted connection stream");
        let mut connection_id = None;
        for _ in 0..20 {
            reactor.read_ready(stream).expect("read request");
            if let Some(id) = seen.lock().expect("seen mutex poisoned").first().copied() {
                connection_id = Some(id);
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let connection_id = connection_id.expect("handler should observe the request");

        mailbox.send(connection_id, b"delayed-response".to_vec());
        reactor.drain_mailbox().expect("drain mailbox");
        reactor.write_ready(stream).expect("flush delayed response");

        let mut response = [0u8; 16];
        client
            .read_exact(&mut response)
            .expect("read delayed response");
        assert_eq!(&response, b"delayed-response");
    }

    #[test]
    fn mailbox_resume_replays_deferred_reads_without_losing_bytes() {
        let accepting = Arc::new(AtomicBool::new(false));
        let accepting_in_handler = Arc::clone(&accepting);
        let mut reactor = StreamReactor::bind_kqueue(("127.0.0.1", 0), move |_, bytes| {
            if accepting_in_handler.load(Ordering::SeqCst) {
                StreamHandlerResult::write(bytes.to_vec())
            } else {
                StreamHandlerResult::defer_read()
            }
        })
        .expect("bind");
        let mailbox = reactor.mailbox();
        let addr = reactor.local_addr();

        let mut client = TcpStream::connect(addr).expect("connect");
        client
            .set_read_timeout(Some(Duration::from_millis(50)))
            .expect("read timeout");
        client.write_all(b"queued").expect("write request");
        for _ in 0..8 {
            reactor.accept_ready().expect("accept client");
            if reactor.connections.len() == 1 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let stream = *reactor
            .connections
            .keys()
            .next()
            .expect("accepted connection stream");
        for _ in 0..20 {
            reactor.read_ready(stream).expect("defer first read");
            let Some(state) = reactor.connections.get(&stream) else {
                panic!("connection should remain open while read is deferred");
            };
            if state.read_paused {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let state = reactor
            .connections
            .get(&stream)
            .expect("connection should remain open while read is deferred");
        assert!(state.read_paused, "deferred read should pause readability");
        assert_eq!(state.deferred_reads.len(), 1);

        let mut probe = [0u8; 16];
        let err = client
            .read(&mut probe)
            .expect_err("no response while paused");
        assert!(
            matches!(
                err.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
            "expected no response while read is paused, got {err}"
        );

        accepting.store(true, Ordering::SeqCst);
        mailbox.resume_all_reads();
        reactor.drain_mailbox().expect("resume deferred reads");
        reactor
            .write_ready(stream)
            .expect("flush replayed response");

        let mut response = [0u8; 6];
        client
            .read_exact(&mut response)
            .expect("read replayed response");
        assert_eq!(&response, b"queued");
    }

    #[test]
    fn mailbox_can_write_and_close_after_flush() {
        let seen = Arc::new(Mutex::new(Vec::<ConnectionId>::new()));
        let seen_in_handler = Arc::clone(&seen);
        let closed = Arc::new(Mutex::new(Vec::<ConnectionId>::new()));
        let closed_observer = Arc::clone(&closed);
        let mut reactor = StreamReactor::bind_kqueue_with_state(
            ("127.0.0.1", 0),
            StreamReactorOptions::default(),
            |_| (),
            move |info, _, _| {
                seen_in_handler
                    .lock()
                    .expect("seen mutex poisoned")
                    .push(info.id);
                StreamHandlerResult::default()
            },
            move |info, _| {
                closed_observer
                    .lock()
                    .expect("closed mutex poisoned")
                    .push(info.id);
            },
        )
        .expect("bind");
        let mailbox = reactor.mailbox();
        let addr = reactor.local_addr();

        let mut client = TcpStream::connect(addr).expect("connect");
        client.write_all(b"request").expect("write request");
        for _ in 0..8 {
            reactor.accept_ready().expect("accept client");
            if reactor.connections.len() == 1 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let stream = *reactor
            .connections
            .keys()
            .next()
            .expect("accepted connection stream");
        let mut connection_id = None;
        for _ in 0..20 {
            reactor.read_ready(stream).expect("read request");
            if let Some(id) = seen.lock().expect("seen mutex poisoned").first().copied() {
                connection_id = Some(id);
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let connection_id = connection_id.expect("handler should observe the request");

        mailbox.send_and_close(connection_id, b"last".to_vec());
        reactor.drain_mailbox().expect("drain mailbox");
        reactor.write_ready(stream).expect("flush and close");

        let mut response = Vec::new();
        client.read_to_end(&mut response).expect("read to eof");
        assert_eq!(response, b"last");
        assert_eq!(
            closed.lock().expect("closed mutex poisoned").as_slice(),
            &[connection_id]
        );
    }

    #[test]
    fn mailbox_ignores_unknown_or_stale_connection_ids() {
        let mut reactor = StreamReactor::bind_kqueue(("127.0.0.1", 0), |_, bytes| {
            StreamHandlerResult::write(bytes.to_vec())
        })
        .expect("bind");
        let mailbox = reactor.mailbox();

        mailbox.send(ConnectionId(999_999), b"nobody".to_vec());
        mailbox.close(ConnectionId(999_999));
        reactor
            .drain_mailbox()
            .expect("stale mailbox commands should be harmless");
        assert!(reactor.connections.is_empty());
    }

    #[test]
    fn stop_handle_shuts_down_the_server() {
        let mut reactor = StreamReactor::bind_kqueue(("127.0.0.1", 0), |_, bytes| {
            StreamHandlerResult::write(bytes.to_vec())
        })
        .expect("bind");
        let stop = reactor.stop_handle();

        let server = thread::spawn(move || reactor.serve());
        thread::sleep(Duration::from_millis(20));
        stop.stop();

        let result = server.join().expect("server thread");
        assert!(result.is_ok(), "server should exit cleanly: {result:?}");
    }
}

/// Tests that run on every backend with a real provider.
#[cfg(all(
    test,
    any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )
))]
mod worker_listener_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::atomic::AtomicUsize;
    use std::thread;

    #[cfg(target_os = "linux")]
    fn new_platform() -> transport_platform::linux::EpollTransportPlatform {
        transport_platform::linux::EpollTransportPlatform::new().expect("create platform")
    }

    #[cfg(target_os = "windows")]
    fn new_platform() -> transport_platform::windows::WindowsTransportPlatform {
        transport_platform::windows::WindowsTransportPlatform::new().expect("create platform")
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    fn new_platform() -> transport_platform::bsd::KqueueTransportPlatform {
        transport_platform::bsd::KqueueTransportPlatform::new().expect("create platform")
    }

    /// A fan-out worker (`accept_connections: false`) must never serve a
    /// connection made straight to its own throwaway listener: only the
    /// acceptor decides what reaches a worker.  The kernel may still complete
    /// the TCP handshake (the backlog, or an AcceptEx the IOCP provider posted
    /// at bind), so the connect itself can succeed; what must not happen is
    /// the handler running or an echo coming back.
    #[test]
    fn a_worker_reactor_never_serves_its_own_listener() {
        let served = Arc::new(AtomicUsize::new(0));
        let served_in_handler = Arc::clone(&served);
        let options = StreamReactorOptions {
            accept_connections: false,
            ..StreamReactorOptions::default()
        };
        let mut reactor = StreamReactor::bind(
            new_platform(),
            BindAddress::Ip("127.0.0.1:0".parse().expect("loopback addr")),
            options,
            move |_, bytes| {
                served_in_handler.fetch_add(1, Ordering::SeqCst);
                StreamHandlerResult::write(bytes.to_vec())
            },
        )
        .expect("bind worker reactor");
        let addr = reactor.local_addr();
        let stop = reactor.stop_handle();
        let server = thread::spawn(move || reactor.serve());

        if let Ok(mut client) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
            client
                .set_read_timeout(Some(Duration::from_millis(300)))
                .expect("read timeout");
            let _ = client.write_all(b"around the acceptor?");
            let mut buffer = [0u8; 32];
            if let Ok(n) = client.read(&mut buffer) {
                assert_eq!(n, 0, "the worker served a direct connection");
            }
        }

        stop.stop();
        let result = server.join().expect("server thread");
        assert!(result.is_ok(), "server should exit cleanly: {result:?}");
        assert_eq!(served.load(Ordering::SeqCst), 0, "the handler ran");
    }
}

#[cfg(all(test, unix))]
mod policy_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    #[cfg(target_os = "linux")]
    fn platform() -> transport_platform::linux::EpollTransportPlatform {
        transport_platform::linux::EpollTransportPlatform::new().expect("epoll")
    }

    #[cfg(not(target_os = "linux"))]
    fn platform() -> transport_platform::bsd::KqueueTransportPlatform {
        transport_platform::bsd::KqueueTransportPlatform::new().expect("kqueue")
    }

    /// Answers "ok" once a newline has arrived; `big` asks for 4 MiB.
    fn serve(
        address: &str,
        policy: ConnectionPolicy,
    ) -> (
        SocketAddr,
        StopHandle,
        std::thread::JoinHandle<()>,
        Arc<Mutex<Vec<SocketAddr>>>,
    ) {
        let locals = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&locals);
        let options = StreamReactorOptions {
            max_connections: 3,
            max_pending_write_bytes: 8 * 1024 * 1024,
            ..StreamReactorOptions::default()
        };
        let mut reactor = StreamReactor::bind_with_state(
            platform(),
            BindAddress::Ip(address.parse().expect("address")),
            options,
            |_| (),
            move |info: StreamConnectionInfo, _: &mut (), bytes: &[u8]| {
                seen.lock().expect("locals").push(info.local_addr);
                if bytes.starts_with(b"big") {
                    StreamHandlerResult::write_and_close(vec![b'x'; 4 * 1024 * 1024])
                } else if bytes.ends_with(b"\n") {
                    StreamHandlerResult::write_and_close(b"ok".to_vec())
                } else {
                    StreamHandlerResult::default()
                }
            },
            |_, _| {},
        )
        .expect("bind");
        reactor.set_connection_policy(policy);
        let address = reactor.local_addr();
        let stop = reactor.stop_handle();
        let thread = std::thread::spawn(move || reactor.serve().expect("serve"));
        (address, stop, thread, locals)
    }

    fn connect(address: SocketAddr) -> TcpStream {
        let stream = TcpStream::connect(address).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        stream
    }

    fn all(mut stream: TcpStream) -> Vec<u8> {
        let mut out = Vec::new();
        let _ = stream.read_to_end(&mut out);
        out
    }

    /// One client that connects and resets before the loop accepts it used to
    /// end `serve`, and with it the server.
    #[test]
    fn a_client_that_resets_before_it_is_accepted_does_not_end_the_server() {
        let mut reactor = StreamReactor::bind(
            platform(),
            BindAddress::Ip(SocketAddr::from(([127, 0, 0, 1], 0))),
            StreamReactorOptions::default(),
            |_, bytes| StreamHandlerResult::write_and_close(bytes.to_vec()),
        )
        .expect("bind");
        let address = reactor.local_addr();
        let stop = reactor.stop_handle();

        let doomed = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)
            .expect("socket");
        doomed.connect(&address.into()).expect("connect");
        // A zero linger time turns the close into a reset.
        doomed.set_linger(Some(Duration::ZERO)).expect("linger");
        drop(doomed);
        std::thread::sleep(Duration::from_millis(50));

        let thread = std::thread::spawn(move || reactor.serve());
        let mut healthy = connect(address);
        healthy.write_all(b"ping").expect("write");
        assert_eq!(all(healthy), b"ping");
        stop.stop();
        assert_eq!(thread.join().expect("thread"), Ok(()));
    }

    #[test]
    fn a_trickling_client_is_answered_and_closed_at_the_request_deadline() {
        let policy = ConnectionPolicy {
            request_deadline: Some(Duration::from_millis(300)),
            timeout_reply: b"late".to_vec(),
            ..ConnectionPolicy::default()
        };
        let (address, stop, thread, _) = serve("127.0.0.1:0", policy);
        let started = Instant::now();
        let mut slow = connect(address);
        let mut writer = slow.try_clone().expect("clone");
        let trickle = std::thread::spawn(move || {
            while writer.write_all(b"a").is_ok() && started.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let mut reply = [0u8; 4];
        slow.read_exact(&mut reply).expect("timeout reply");
        assert_eq!(&reply, b"late");
        assert!(started.elapsed() < Duration::from_secs(2));
        trickle.join().expect("trickle");
        // A prompt client is unaffected.
        let mut quick = connect(address);
        quick.write_all(b"hi\n").expect("write");
        assert_eq!(all(quick), b"ok");
        stop.stop();
        thread.join().expect("server");
    }

    #[test]
    fn a_reader_that_takes_nothing_is_dropped_at_the_write_deadline() {
        let policy = ConnectionPolicy {
            write_deadline: Some(Duration::from_millis(300)),
            ..ConnectionPolicy::default()
        };
        let (address, stop, thread, _) = serve("127.0.0.1:0", policy);
        let mut stuck = connect(address);
        stuck.write_all(b"big").expect("write");
        std::thread::sleep(Duration::from_millis(1000));
        assert!(
            all(stuck).len() < 4 * 1024 * 1024,
            "kept for a silent reader"
        );
        stop.stop();
        thread.join().expect("server");
    }

    #[test]
    fn a_request_deadline_alone_also_drops_a_reader_that_takes_nothing() {
        let policy = ConnectionPolicy {
            request_deadline: Some(Duration::from_millis(300)),
            ..ConnectionPolicy::default()
        };
        let (address, stop, thread, _) = serve("127.0.0.1:0", policy);
        let mut stuck = connect(address);
        stuck.write_all(b"big").expect("write");
        std::thread::sleep(Duration::from_millis(1000));
        assert!(
            all(stuck).len() < 4 * 1024 * 1024,
            "kept for a silent reader"
        );
        stop.stop();
        thread.join().expect("server");
    }

    #[test]
    fn one_peer_and_all_peers_are_capped_with_a_reply() {
        let policy = ConnectionPolicy {
            max_connections_per_peer: Some(2),
            peer_full_reply: b"yours".to_vec(),
            server_full_reply: b"full".to_vec(),
            ..ConnectionPolicy::default()
        };
        let (address, stop, thread, _) = serve("127.0.0.1:0", policy.clone());
        let held = [connect(address), connect(address)];
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(all(connect(address)), b"yours");
        drop(held);
        std::thread::sleep(Duration::from_millis(100));
        let mut again = connect(address);
        again.write_all(b"x\n").expect("write");
        assert_eq!(all(again), b"ok", "places are free again");
        stop.stop();
        thread.join().expect("server");

        let policy = ConnectionPolicy {
            max_connections_per_peer: None,
            ..policy
        };
        let (address, stop, thread, _) = serve("127.0.0.1:0", policy);
        let _held = [connect(address), connect(address), connect(address)];
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(all(connect(address)), b"full");
        stop.stop();
        thread.join().expect("server");
    }

    #[test]
    fn a_wildcard_listener_reports_the_address_connected_to() {
        let (address, stop, thread, locals) = serve("0.0.0.0:0", ConnectionPolicy::default());
        let to = SocketAddr::from(([127, 0, 0, 1], address.port()));
        let mut client = connect(to);
        client.write_all(b"x\n").expect("write");
        assert_eq!(all(client), b"ok");
        assert_eq!(locals.lock().expect("locals")[0], to);
        stop.stop();
        thread.join().expect("server");
    }
}

#[cfg(all(test, unix))]
mod accept_fault_tests {
    use super::*;
    use std::io::{IoSlice, Read, Write};
    use std::net::TcpStream;
    use transport_platform::{
        AcceptedStream, PlatformCapabilities, PlatformEvent, ReadOutcome, StreamInterest, TimerId,
        WakeupId, WriteOutcome,
    };

    #[cfg(target_os = "linux")]
    type Real = transport_platform::linux::EpollTransportPlatform;
    #[cfg(not(target_os = "linux"))]
    type Real = transport_platform::bsd::KqueueTransportPlatform;

    /// The real platform, except that the first `failures` accepts fail.
    struct Flaky {
        real: Real,
        failures: usize,
        attempts: Arc<std::sync::atomic::AtomicUsize>,
    }

    // The receiver is passed in so that the macro body can name it.
    macro_rules! delegate {
        ($($name:ident[$me:tt: $st:ty]($($a:ident: $t:ty),*) -> $r:ty;)*) => {
            $(fn $name($me: $st $(, $a: $t)*) -> $r { $me.real.$name($($a),*) })*
        };
    }

    #[allow(clippy::needless_arbitrary_self_type)]
    impl TransportPlatform for Flaky {
        fn accept(
            &mut self,
            listener: ListenerId,
        ) -> Result<Option<AcceptedStream>, PlatformError> {
            self.attempts.fetch_add(1, Ordering::SeqCst);
            if self.failures > 0 {
                self.failures -= 1;
                return Err(PlatformError::Io("too many open files".into()));
            }
            self.real.accept(listener)
        }

        delegate! {
            capabilities[self: &Self]() -> PlatformCapabilities;
            bind_listener[self: &mut Self](a: BindAddress, o: ListenerOptions) -> Result<ListenerId, PlatformError>;
            local_addr[self: &Self](l: ListenerId) -> Result<SocketAddr, PlatformError>;
            set_listener_interest[self: &mut Self](l: ListenerId, r: bool) -> Result<(), PlatformError>;
            configure_stream[self: &mut Self](s: StreamId, o: StreamOptions) -> Result<(), PlatformError>;
            set_stream_interest[self: &mut Self](s: StreamId, i: StreamInterest) -> Result<(), PlatformError>;
            read[self: &mut Self](s: StreamId, b: &mut [u8]) -> Result<ReadOutcome, PlatformError>;
            write[self: &mut Self](s: StreamId, b: &[u8]) -> Result<WriteOutcome, PlatformError>;
            write_vectored[self: &mut Self](s: StreamId, b: &[IoSlice<'_>]) -> Result<WriteOutcome, PlatformError>;
            shutdown_read[self: &mut Self](s: StreamId) -> Result<(), PlatformError>;
            shutdown_write[self: &mut Self](s: StreamId) -> Result<(), PlatformError>;
            close_stream[self: &mut Self](s: StreamId) -> Result<(), PlatformError>;
            close_listener[self: &mut Self](l: ListenerId) -> Result<(), PlatformError>;
            create_timer[self: &mut Self]() -> Result<TimerId, PlatformError>;
            arm_timer[self: &mut Self](t: TimerId, d: Instant) -> Result<(), PlatformError>;
            disarm_timer[self: &mut Self](t: TimerId) -> Result<(), PlatformError>;
            create_wakeup[self: &mut Self]() -> Result<WakeupId, PlatformError>;
            wake[self: &mut Self](w: WakeupId) -> Result<(), PlatformError>;
            poll[self: &mut Self](t: Option<Duration>, o: &mut Vec<PlatformEvent>) -> Result<(), PlatformError>;
        }
    }

    #[test]
    fn failed_accepts_do_not_end_the_server() {
        let platform = Flaky {
            real: Real::new().expect("platform"),
            failures: 5,
            attempts: Arc::default(),
        };
        let mut reactor = StreamReactor::bind(
            platform,
            BindAddress::Ip("127.0.0.1:0".parse().expect("address")),
            StreamReactorOptions::default(),
            |_, bytes| StreamHandlerResult::write_and_close(bytes.to_vec()),
        )
        .expect("bind");
        let address = reactor.local_addr();
        let stop = reactor.stop_handle();
        let thread = std::thread::spawn(move || reactor.serve());
        let mut client = TcpStream::connect(address).expect("connect");
        client
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        client.write_all(b"still here").expect("write");
        let mut reply = Vec::new();
        client.read_to_end(&mut reply).expect("read");
        assert_eq!(reply, b"still here");
        stop.stop();
        thread.join().expect("thread").expect("serve ran on");
    }

    /// Retrying a failing `accept` at a fixed short pause is a busy loop for
    /// as long as the failure lasts.
    #[test]
    fn a_lasting_accept_failure_is_retried_ever_more_slowly() {
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let platform = Flaky {
            real: Real::new().expect("platform"),
            failures: usize::MAX,
            attempts: Arc::clone(&attempts),
        };
        let mut reactor = StreamReactor::bind(
            platform,
            BindAddress::Ip("127.0.0.1:0".parse().expect("address")),
            StreamReactorOptions::default(),
            |_, _| StreamHandlerResult::default(),
        )
        .expect("bind");
        let address = reactor.local_addr();
        let stop = reactor.stop_handle();
        let thread = std::thread::spawn(move || reactor.serve());
        let _client = TcpStream::connect(address).expect("connect");
        std::thread::sleep(Duration::from_millis(700));
        stop.stop();
        thread.join().expect("thread").expect("still trying");
        let tried = attempts.load(Ordering::SeqCst);
        assert!((3..=10).contains(&tried), "{tried} attempts");
    }
}

#[cfg(test)]
mod interrupted_call_tests {
    use super::*;
    use std::io::IoSlice;
    use std::time::Instant;
    use transport_platform::{AcceptedStream, PlatformCapabilities, ResourceId, TimerId, WakeupId};

    const LISTENER: ListenerId = ListenerId(1);
    const STREAM: StreamId = StreamId(2);

    /// Each queue holds the answers one operation will give, in order. An empty
    /// queue means "nothing ready".
    #[derive(Default)]
    struct ScriptedPlatform {
        polls: VecDeque<PlatformEvent>,
        accepts: VecDeque<Result<AcceptedStream, PlatformError>>,
        reads: VecDeque<Result<&'static [u8], PlatformError>>,
        writes: VecDeque<Result<usize, PlatformError>>,
        written: Arc<Mutex<Vec<u8>>>,
        closed: Arc<Mutex<Vec<StreamId>>>,
        configures: VecDeque<PlatformError>,
        /// Lets `serve` return once every scripted event has been delivered.
        stop: Option<StopHandle>,
    }

    impl TransportPlatform for ScriptedPlatform {
        fn capabilities(&self) -> PlatformCapabilities {
            PlatformCapabilities {
                supports_half_close: true,
                supports_vectored_write: false,
                supports_zero_copy_send: false,
                supports_native_timers: false,
                supports_native_wakeups: false,
            }
        }

        fn bind_listener(
            &mut self,
            _: BindAddress,
            _: ListenerOptions,
        ) -> Result<ListenerId, PlatformError> {
            Ok(LISTENER)
        }

        fn local_addr(&self, _: ListenerId) -> Result<SocketAddr, PlatformError> {
            Ok(peer())
        }

        fn set_listener_interest(&mut self, _: ListenerId, _: bool) -> Result<(), PlatformError> {
            Ok(())
        }

        fn accept(&mut self, _: ListenerId) -> Result<Option<AcceptedStream>, PlatformError> {
            self.accepts.pop_front().transpose()
        }

        fn configure_stream(&mut self, _: StreamId, _: StreamOptions) -> Result<(), PlatformError> {
            self.configures.pop_front().map_or(Ok(()), Err)
        }

        #[cfg(unix)]
        fn adopt_stream(
            &mut self,
            _: transport_platform::AdoptableFd,
        ) -> Result<StreamId, PlatformError> {
            Ok(STREAM)
        }

        fn set_stream_interest(
            &mut self,
            _: StreamId,
            _: StreamInterest,
        ) -> Result<(), PlatformError> {
            Ok(())
        }

        fn read(&mut self, _: StreamId, buffer: &mut [u8]) -> Result<ReadOutcome, PlatformError> {
            match self.reads.pop_front() {
                Some(Ok(bytes)) => {
                    buffer[..bytes.len()].copy_from_slice(bytes);
                    Ok(ReadOutcome::Read(bytes.len()))
                }
                Some(Err(error)) => Err(error),
                None => Ok(ReadOutcome::WouldBlock),
            }
        }

        fn write(&mut self, _: StreamId, bytes: &[u8]) -> Result<WriteOutcome, PlatformError> {
            match self.writes.pop_front() {
                Some(Ok(n)) => {
                    self.written.lock().unwrap().extend_from_slice(&bytes[..n]);
                    Ok(WriteOutcome::Wrote(n))
                }
                Some(Err(error)) => Err(error),
                None => Ok(WriteOutcome::WouldBlock),
            }
        }

        fn write_vectored(
            &mut self,
            _: StreamId,
            _: &[IoSlice<'_>],
        ) -> Result<WriteOutcome, PlatformError> {
            unreachable!("the reactor does not write vectored")
        }

        fn shutdown_read(&mut self, _: StreamId) -> Result<(), PlatformError> {
            Ok(())
        }

        fn shutdown_write(&mut self, _: StreamId) -> Result<(), PlatformError> {
            Ok(())
        }

        fn close_stream(&mut self, stream: StreamId) -> Result<(), PlatformError> {
            self.closed.lock().unwrap().push(stream);
            Ok(())
        }

        fn close_listener(&mut self, _: ListenerId) -> Result<(), PlatformError> {
            Ok(())
        }

        fn create_timer(&mut self) -> Result<TimerId, PlatformError> {
            Err(PlatformError::Unsupported("no timers"))
        }

        fn arm_timer(&mut self, _: TimerId, _: Instant) -> Result<(), PlatformError> {
            Err(PlatformError::Unsupported("no timers"))
        }

        fn disarm_timer(&mut self, _: TimerId) -> Result<(), PlatformError> {
            Err(PlatformError::Unsupported("no timers"))
        }

        fn create_wakeup(&mut self) -> Result<WakeupId, PlatformError> {
            Err(PlatformError::Unsupported("no wakeups"))
        }

        fn wake(&mut self, _: WakeupId) -> Result<(), PlatformError> {
            Err(PlatformError::Unsupported("no wakeups"))
        }

        fn poll(
            &mut self,
            _: Option<Duration>,
            output: &mut Vec<PlatformEvent>,
        ) -> Result<(), PlatformError> {
            output.clear();
            match self.polls.pop_front() {
                Some(event) => output.push(event),
                None => self.stop.as_ref().expect("stop handle").stop(),
            }
            Ok(())
        }
    }

    fn peer() -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], 9))
    }

    fn accepted() -> AcceptedStream {
        AcceptedStream {
            stream: STREAM,
            peer_addr: peer(),
        }
    }

    /// An echo reactor over the scripted platform.
    fn echo_reactor(platform: ScriptedPlatform) -> StreamReactor<ScriptedPlatform> {
        StreamReactor::bind(
            platform,
            BindAddress::Ip(peer()),
            StreamReactorOptions::default(),
            |_, bytes| StreamHandlerResult::write(bytes.to_vec()),
        )
        .expect("bind scripted reactor")
    }

    /// An echo reactor that already holds one accepted connection.
    fn connected_reactor() -> StreamReactor<ScriptedPlatform> {
        let mut reactor = echo_reactor(ScriptedPlatform::default());
        reactor
            .register_connection(STREAM, peer())
            .expect("register connection");
        reactor
    }

    #[test]
    fn an_interrupted_accept_does_not_stop_the_event_loop() {
        let mut platform = ScriptedPlatform::default();
        platform.polls.extend([
            PlatformEvent::ListenerAcceptReady { listener: LISTENER },
            PlatformEvent::StreamReadable { stream: STREAM },
            PlatformEvent::Error {
                resource: ResourceId::Stream(STREAM),
                error: PlatformError::ConnectionReset,
            },
        ]);
        platform
            .accepts
            .extend([Err(PlatformError::Interrupted), Ok(accepted())]);
        platform.reads.push_back(Ok(b"ping"));
        let mut reactor = echo_reactor(platform);
        reactor.platform.stop = Some(reactor.stop_handle());

        assert_eq!(reactor.serve(), Ok(()));
        // The connection behind the interrupted call was accepted and served:
        // its bytes were read, and it was closed only by the later reset.
        assert!(reactor.platform.accepts.is_empty());
        assert!(reactor.platform.reads.is_empty());
        assert_eq!(*reactor.platform.closed.lock().unwrap(), vec![STREAM]);
    }

    /// Any descriptor will do: the scripted platform never looks at it.
    #[cfg(unix)]
    fn some_descriptor() -> transport_platform::AdoptableFd {
        std::net::TcpListener::bind("127.0.0.1:0")
            .expect("bind")
            .into()
    }

    #[cfg(unix)]
    #[test]
    fn an_adopted_stream_that_cannot_be_set_up_is_closed_and_serving_goes_on() {
        let dead = || {
            let mut platform = ScriptedPlatform::default();
            platform
                .configures
                .push_back(PlatformError::InvalidResource);
            echo_reactor(platform)
        };

        let mut reactor = dead();
        assert_eq!(reactor.adopt_connection(some_descriptor(), peer()), Ok(()));
        assert!(reactor.connections.is_empty());
        assert_eq!(*reactor.platform.closed.lock().unwrap(), vec![STREAM]);

        let mut broken = dead();
        broken.adopt_errors_are_fatal = true;
        assert_eq!(
            broken.adopt_connection(some_descriptor(), peer()),
            Err(PlatformError::InvalidResource)
        );
    }

    #[test]
    fn an_accept_error_other_than_interrupted_is_tried_again_later() {
        let mut platform = ScriptedPlatform::default();
        platform
            .accepts
            .push_back(Err(PlatformError::PermissionDenied));
        let mut reactor = echo_reactor(platform);

        assert_eq!(reactor.accept_ready(), Ok(()));
        assert!(reactor.accept_retry_at.is_some());
    }

    #[test]
    fn a_listener_that_never_works_again_is_reported() {
        let mut platform = ScriptedPlatform::default();
        for _ in 0..ACCEPT_GIVE_UP {
            platform
                .accepts
                .push_back(Err(PlatformError::PermissionDenied));
        }
        let mut reactor = echo_reactor(platform);
        for _ in 1..ACCEPT_GIVE_UP {
            assert_eq!(reactor.accept_ready(), Ok(()));
        }
        assert_eq!(reactor.accept_ready(), Err(PlatformError::PermissionDenied));

        let mut platform = ScriptedPlatform::default();
        platform
            .accepts
            .push_back(Err(PlatformError::ResourceClosed));
        let mut reactor = echo_reactor(platform);
        assert_eq!(reactor.accept_ready(), Err(PlatformError::ResourceClosed));

        assert_eq!(accept_pause(1), ACCEPT_RETRY_PAUSE);
        assert_eq!(accept_pause(3), ACCEPT_RETRY_PAUSE * 4);
        assert_eq!(accept_pause(u32::MAX), ACCEPT_RETRY_PAUSE_MAX);
    }

    #[test]
    fn an_interrupted_read_keeps_the_connection_and_delivers_the_bytes() {
        let mut reactor = connected_reactor();
        reactor
            .platform
            .reads
            .extend([Err(PlatformError::Interrupted), Ok(&b"ping"[..])]);

        reactor.read_ready(STREAM).expect("read ready");

        assert!(reactor.platform.closed.lock().unwrap().is_empty());
        assert_eq!(reactor.connections[&STREAM].pending_write, b"ping");
    }

    #[test]
    fn an_interrupted_write_keeps_the_connection_and_sends_every_byte_once() {
        let mut reactor = connected_reactor();
        reactor.platform.reads.push_back(Ok(b"ping"));
        reactor.read_ready(STREAM).expect("read ready");
        reactor
            .platform
            .writes
            .extend([Ok(2), Err(PlatformError::Interrupted), Ok(2)]);

        reactor.write_ready(STREAM).expect("write ready");

        assert!(reactor.platform.closed.lock().unwrap().is_empty());
        assert!(reactor.connections[&STREAM].pending_write.is_empty());
        assert_eq!(*reactor.platform.written.lock().unwrap(), b"ping");
    }

    #[test]
    fn read_and_write_errors_other_than_interrupted_still_close() {
        let mut reading = connected_reactor();
        reading
            .platform
            .reads
            .push_back(Err(PlatformError::ConnectionReset));
        reading.read_ready(STREAM).expect("read ready");
        assert_eq!(*reading.platform.closed.lock().unwrap(), vec![STREAM]);

        let mut writing = connected_reactor();
        writing.platform.reads.push_back(Ok(b"ping"));
        writing.read_ready(STREAM).expect("read ready");
        writing
            .platform
            .writes
            .push_back(Err(PlatformError::BrokenPipe));
        writing.write_ready(STREAM).expect("write ready");
        assert_eq!(*writing.platform.closed.lock().unwrap(), vec![STREAM]);
    }
}

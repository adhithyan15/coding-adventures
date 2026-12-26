//! Command streams: commands told apart by their leading bytes.
//!
//! ```text
//!   67 00 | 5A | d0 .. d89           1B 69 64 | 23 00          1A
//!   prefix  n    payload of n bytes  prefix     u16 field      prefix only
//! ```
//!
//! The parser is *push* based: give it chunks of any size and it calls your
//! sink once per command. Between calls it keeps at most one incomplete
//! command, so a megabyte job needs a few hundred bytes of memory, and a run
//! such as 400 zeros is counted rather than stored.
//!
//! The longest matching prefix wins. If the bytes so far could still grow into
//! a longer prefix, the parser waits for more before deciding.

use alloc::vec::Vec;
use core::fmt::Write;

use crate::listing::Listing;
use crate::record::{uint_at, Record, Value};
use crate::{widen, Error, ErrorKind};

/// What follows a command's fixed fields.
#[derive(Clone, Copy, Debug)]
pub enum Payload {
    None,
    /// As many bytes as integer field `n` says.
    FromField(u8),
    /// The product of two integer fields (width times height).
    Product(u8, u8),
    /// Up to and including a terminator byte, at most `max` bytes before it.
    /// Those bytes also count against `Limits::max_payload_bytes`, and with
    /// the terminator against `Limits::max_command_bytes`.
    Until {
        terminator: u8,
        max: u32,
    },
    /// The command is a run of its one prefix byte.
    Repeat,
}

/// One row of a command table.
#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub id: u16,
    pub name: &'static str,
    pub prefix: &'static [u8],
    /// Fixed-size parameters after the prefix.
    pub fields: &'static Record,
    pub payload: Payload,
}

/// A whole binary language.
#[derive(Clone, Copy, Debug)]
pub struct Table {
    pub commands: &'static [Command],
}

/// Hard bounds. Every one is checked before the thing it bounds happens.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Prefix, fields and payload of one command. Also the most ever buffered.
    pub max_command_bytes: usize,
    pub max_payload_bytes: usize,
    /// Events (commands and opaque runs) per stream.
    pub max_nodes: u64,
    pub max_total_bytes: u64,
}

impl Limits {
    /// Small defaults suited to a label job.
    pub const DEFAULT: Limits = Limits {
        max_command_bytes: 4096,
        max_payload_bytes: 4000,
        max_nodes: 1_000_000,
        max_total_bytes: 64 * 1024 * 1024,
    };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Any problem of **syntax or field values** is an error. That is all the
    /// parser judges: it knows nothing of which command may follow which. A
    /// decoder that must accept or refuse a whole job also has to run
    /// [`Machine::step`](crate::order::Machine::step) on every command, require
    /// [`is_complete`](crate::order::Machine::is_complete) at the end, enforce
    /// whatever preamble the format demands, and act on nothing before
    /// [`StreamParser::finish`] has succeeded. Events arrive before the rest
    /// of the input has been judged.
    Strict,
    /// Report what can be read, for listings and capture analysis; see the
    /// module spec for resynchronisation. **Its output must never authorise
    /// sending or acting on a job**: it skips what it cannot read.
    Lenient,
}

/// One command found in the stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node<'a> {
    pub id: u16,
    pub offset: u64,
    /// Bytes this command occupied.
    pub len: u64,
    pub values: Vec<Value<'a>>,
    /// Excludes a terminator. Empty for a run.
    pub payload: &'a [u8],
    /// Lenient mode: a value check that failed.
    pub problem: Option<ErrorKind>,
    /// Lenient mode: found soon after unknown bytes, so possibly misread.
    pub low_confidence: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    Command(Node<'a>),
    /// Lenient mode: bytes that are not a command.
    Opaque {
        offset: u64,
        len: u64,
    },
}

impl Table {
    pub fn get(&self, id: u16) -> Option<&Command> {
        self.commands.iter().find(|c| c.id == id)
    }

    /// Is the table sound? Unique ids and prefixes, fixed-size fields, payload
    /// fields that exist, and a run byte that starts no other command.
    pub fn check(&self) -> bool {
        self.commands.iter().enumerate().all(|(i, c)| {
            let unique = !self
                .commands
                .iter()
                .skip(i.saturating_add(1))
                .any(|d| d.id == c.id || d.prefix == c.prefix);
            let is_uint = |f: u8| {
                matches!(
                    c.fields.fields.get(usize::from(f)).map(|f| f.kind),
                    Some(crate::record::Kind::Uint { .. })
                )
            };
            let payload = match c.payload {
                Payload::None | Payload::Until { .. } => true,
                Payload::FromField(f) => is_uint(f),
                Payload::Product(a, b) => is_uint(a) && is_uint(b),
                Payload::Repeat => {
                    c.prefix.len() == 1
                        && c.fields.fields.is_empty()
                        && self
                            .commands
                            .iter()
                            .filter(|d| d.prefix.first() == c.prefix.first())
                            .count()
                            == 1
                }
            };
            unique
                && !c.prefix.is_empty()
                && c.fields.check()
                && c.fields.fixed_len().is_some()
                && payload
        })
    }

    /// The canonical writer: the bytes of one command. For a run, `values` is
    /// one integer, the run length. The result parses back to the same values.
    pub fn encode(
        &self,
        id: u16,
        values: &[Value<'_>],
        payload: &[u8],
        limits: &Limits,
        out: &mut Vec<u8>,
    ) -> Result<(), Error> {
        let bad = Error::new(widen(out.len()), ErrorKind::BadInput);
        let c = self.get(id).ok_or(bad)?;
        if let Payload::Repeat = c.payload {
            let n = uint_at(values, 0)
                .filter(|&n| n > 0 && n <= limits.max_total_bytes)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(bad)?;
            let byte = *c.prefix.first().ok_or(bad)?;
            if values.len() != 1 || !payload.is_empty() {
                return Err(bad);
            }
            out.resize(out.len().checked_add(n).ok_or(bad)?, byte);
            return Ok(());
        }
        let mut bytes = c.prefix.to_vec();
        c.fields.encode_into(values, &mut bytes)?;
        if payload.len() > limits.max_payload_bytes {
            return Err(bad);
        }
        let product = |a, b| uint_at(values, a)?.checked_mul(uint_at(values, b)?);
        let agrees = match c.payload {
            Payload::None | Payload::Repeat => payload.is_empty(),
            Payload::FromField(f) => uint_at(values, f) == Some(widen(payload.len())),
            Payload::Product(a, b) => product(a, b) == Some(widen(payload.len())),
            Payload::Until { terminator, max } => {
                until_bound(max, limits, bytes.len()).is_some_and(|most| payload.len() <= most)
                    && !payload.contains(&terminator)
            }
        };
        if !agrees {
            return Err(bad);
        }
        bytes.extend_from_slice(payload);
        if let Payload::Until { terminator, .. } = c.payload {
            bytes.push(terminator);
        }
        if bytes.len() > limits.max_command_bytes {
            return Err(bad);
        }
        out.extend_from_slice(&bytes);
        Ok(())
    }

    /// One listing line for an event. Payloads are never printed.
    pub fn describe(&self, event: &Event<'_>, out: &mut Listing) {
        // Writing to a `Listing` cannot fail.
        match event {
            Event::Opaque { offset, len } => {
                let _ = writeln!(out, "{offset:08x} opaque [{len} bytes]");
            }
            Event::Command(n) => {
                let command = self.get(n.id);
                let _ = write!(out, "{:08x} {}", n.offset, command.map_or("?", |c| c.name));
                match command {
                    Some(c) if matches!(c.payload, Payload::Repeat) => {
                        let _ = write!(out, " x{}", n.len);
                    }
                    Some(c) => c.fields.describe(&n.values, out),
                    None => {}
                }
                if !n.payload.is_empty() {
                    let _ = write!(out, " payload=[{} bytes]", n.payload.len());
                }
                if let Some(problem) = n.problem {
                    let _ = write!(out, " !{problem:?}");
                }
                if n.low_confidence {
                    let _ = out.write_str(" ?");
                }
                let _ = out.write_str("\n");
            }
        }
    }
}

/// The most payload a [`Payload::Until`] command may carry: within its own
/// `max` and the payload limit, and leaving room for the header and the
/// terminator inside the command limit. `None` if not even an empty one fits.
/// The parser and the encoder both use this, so they agree at the edge.
fn until_bound(max: u32, limits: &Limits, header: usize) -> Option<usize> {
    let after_header = limits
        .max_command_bytes
        .checked_sub(header)?
        .checked_sub(1)?;
    Some(
        usize::try_from(max)
            .unwrap_or(usize::MAX)
            .min(limits.max_payload_bytes)
            .min(after_header),
    )
}

/// What the front of a buffer holds.
enum Front<'a> {
    Command {
        command: &'a Command,
        used: usize,
        values: Vec<Value<'a>>,
        payload: &'a [u8],
        problem: Option<ErrorKind>,
    },
    Run(&'a Command),
    /// At least this many bytes are needed to decide.
    Need(usize),
    /// A terminator byte is needed; give up once this many bytes are held.
    NeedByte(u8, usize),
}

/// Decides what starts `buf`. `end` means no more bytes will come.
/// `base` is the stream offset of `buf`.
fn front<'a>(
    table: &'a Table,
    limits: &Limits,
    mode: Mode,
    buf: &'a [u8],
    base: u64,
    end: bool,
) -> Result<Front<'a>, Error> {
    let mut best: Option<&Command> = None;
    let mut could_grow = false;
    for c in table.commands {
        if buf.starts_with(c.prefix) {
            if best.is_none_or(|b| c.prefix.len() > b.prefix.len()) {
                best = Some(c);
            }
        } else if c.prefix.starts_with(buf) {
            could_grow = true;
        }
    }
    if could_grow && !end {
        return Ok(Front::Need(buf.len().saturating_add(1)));
    }
    let Some(c) = best else {
        let kind = if could_grow {
            ErrorKind::Truncated
        } else {
            ErrorKind::UnknownCommand
        };
        return Err(Error::new(base, kind));
    };
    if let Payload::Repeat = c.payload {
        return Ok(Front::Run(c));
    }
    let truncated = Error::new(base.saturating_add(widen(buf.len())), ErrorKind::Truncated);
    let bad_schema = Error::new(base, ErrorKind::BadSchema);
    let need = |n: usize| {
        if end {
            Err(truncated)
        } else {
            Ok(Front::Need(n))
        }
    };
    let fields_len = c.fields.fixed_len().ok_or(bad_schema)?;
    let header = c.prefix.len().checked_add(fields_len).ok_or(bad_schema)?;
    let Some(field_bytes) = buf.get(c.prefix.len()..header) else {
        return need(header);
    };
    let fields_at = base.saturating_add(widen(c.prefix.len()));
    let (values, _) = c.fields.split(field_bytes, fields_at)?;
    let problem = match c.fields.validate(&values, fields_at) {
        Ok(()) => None,
        Err(e) if mode == Mode::Strict => return Err(e),
        Err(e) => Some(e.kind),
    };

    // A declared length is judged here, from the header alone, before a single
    // payload byte is waited for or stored.
    let room = limits
        .max_payload_bytes
        .min(limits.max_command_bytes.saturating_sub(header));
    let too_large = |declared: u64| {
        Error::new(
            fields_at,
            ErrorKind::LengthTooLarge {
                declared,
                max: widen(room),
            },
        )
    };
    let sized = |declared: u64| {
        usize::try_from(declared)
            .ok()
            .filter(|&n| n <= room)
            .ok_or(too_large(declared))
    };
    if header > limits.max_command_bytes {
        return Err(too_large(0));
    }
    let (payload_len, total) = match c.payload {
        Payload::None | Payload::Repeat => (0, header),
        Payload::FromField(f) => {
            let n = sized(uint_at(&values, f).ok_or(bad_schema)?)?;
            (n, header.checked_add(n).ok_or(bad_schema)?)
        }
        Payload::Product(a, b) => {
            let (a, b) = (
                uint_at(&values, a).ok_or(bad_schema)?,
                uint_at(&values, b).ok_or(bad_schema)?,
            );
            let n = sized(a.checked_mul(b).ok_or(too_large(u64::MAX))?)?;
            (n, header.checked_add(n).ok_or(bad_schema)?)
        }
        Payload::Until { terminator, max } => {
            let Some(most) = until_bound(max, limits, header) else {
                return Err(too_large(0));
            };
            let rest = buf.get(header..).ok_or(bad_schema)?;
            match rest
                .iter()
                .take(most.saturating_add(1))
                .position(|&b| b == terminator)
            {
                Some(n) => (n, header.saturating_add(n).saturating_add(1)),
                // The figure reported must not depend on how much happens to
                // have arrived.
                None if rest.len() > most => {
                    return Err(Error::new(
                        fields_at,
                        ErrorKind::LengthTooLarge {
                            declared: widen(most.saturating_add(1)),
                            max: widen(most),
                        },
                    ))
                }
                None if end => return Err(truncated),
                None => {
                    let limit = header.saturating_add(most).saturating_add(1);
                    return Ok(Front::NeedByte(terminator, limit));
                }
            }
        }
    };
    if buf.len() < total {
        return need(total);
    }
    let payload = header
        .checked_add(payload_len)
        .and_then(|e| buf.get(header..e))
        .ok_or(bad_schema)?;
    Ok(Front::Command {
        command: c,
        used: total,
        values,
        payload,
        problem,
    })
}

/// Commands after an opaque run that are still marked doubtful.
const DOUBT: u8 = 3;

/// Everything except the buffered bytes, so that a borrow of the buffer and a
/// change of state can happen at once.
struct State {
    mode: Mode,
    limits: Limits,
    /// Stream offset of the next unconsumed byte.
    offset: u64,
    /// An open run: command id, start offset, byte.
    run: Option<(u16, u64, u8)>,
    opaque_start: Option<u64>,
    doubt: u8,
    nodes: u64,
}

impl State {
    fn emit<E: From<Error>>(
        &mut self,
        event: Event<'_>,
        sink: &mut dyn FnMut(Event<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > self.limits.max_nodes {
            return Err(Error::new(self.offset, ErrorKind::TooManyNodes).into());
        }
        sink(event)
    }

    fn end_opaque<E: From<Error>>(
        &mut self,
        sink: &mut dyn FnMut(Event<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        if let Some(start) = self.opaque_start.take() {
            self.doubt = DOUBT;
            let len = self.offset.saturating_sub(start);
            self.emit(Event::Opaque { offset: start, len }, sink)?;
        }
        Ok(())
    }

    fn end_run<E: From<Error>>(
        &mut self,
        sink: &mut dyn FnMut(Event<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        if let Some((id, start, _)) = self.run.take() {
            let len = self.offset.saturating_sub(start);
            let node = Node {
                id,
                offset: start,
                len,
                values: alloc::vec![Value::Uint(len)],
                payload: &[],
                problem: None,
                low_confidence: self.take_doubt(),
            };
            self.emit(Event::Command(node), sink)?;
        }
        Ok(())
    }

    fn take_doubt(&mut self) -> bool {
        let doubtful = self.doubt > 0;
        self.doubt = self.doubt.saturating_sub(1);
        doubtful
    }

    /// Consumes as much of `buf` as it can. Returns the number of bytes used
    /// and, if it stopped for more input, what it is waiting for.
    fn drain<E: From<Error>>(
        &mut self,
        table: &Table,
        buf: &[u8],
        end: bool,
        steps: &mut u64,
        sink: &mut dyn FnMut(Event<'_>) -> Result<(), E>,
    ) -> Result<(usize, Option<Wait>), E> {
        let mut used = 0usize;
        loop {
            let rest = buf.get(used..).unwrap_or(&[]);
            if rest.is_empty() {
                return Ok((used, None));
            }
            *steps = steps.saturating_add(1);
            if let Some((_, _, byte)) = self.run {
                let n = rest.iter().take_while(|&&b| b == byte).count();
                used = used.saturating_add(n);
                self.offset = self.offset.saturating_add(widen(n));
                if used < buf.len() {
                    self.end_run(sink)?;
                }
                continue;
            }
            match front(table, &self.limits, self.mode, rest, self.offset, end) {
                Ok(Front::Need(n)) => return Ok((used, Some(Wait::Length(n)))),
                Ok(Front::NeedByte(b, limit)) => return Ok((used, Some(Wait::Byte(b, limit)))),
                Ok(Front::Run(c)) => {
                    self.end_opaque(sink)?;
                    let byte = c.prefix.first().copied().unwrap_or(0);
                    self.run = Some((c.id, self.offset, byte));
                }
                Ok(Front::Command {
                    command,
                    used: n,
                    values,
                    payload,
                    problem,
                }) => {
                    self.end_opaque(sink)?;
                    let node = Node {
                        id: command.id,
                        offset: self.offset,
                        len: widen(n),
                        values,
                        payload,
                        problem,
                        low_confidence: self.take_doubt(),
                    };
                    used = used.saturating_add(n);
                    self.offset = self.offset.saturating_add(widen(n));
                    self.emit(Event::Command(node), sink)?;
                }
                Err(e) if self.mode == Mode::Strict => return Err(e.into()),
                Err(e) if e.kind == ErrorKind::BadSchema => return Err(e.into()),
                Err(_) => {
                    // Lenient: this byte starts nothing we can read.
                    self.opaque_start.get_or_insert(self.offset);
                    used = used.saturating_add(1);
                    self.offset = self.offset.saturating_add(1);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Wait {
    Length(usize),
    Byte(u8, usize),
}

/// The push parser.
pub struct StreamParser {
    table: &'static Table,
    state: State,
    /// The incomplete command, never longer than `max_command_bytes` (or a
    /// prefix, if that is longer).
    pending: Vec<u8>,
    wait: Option<Wait>,
    accepted: u64,
    steps: u64,
    failed: bool,
}

impl StreamParser {
    pub fn new(table: &'static Table, mode: Mode, limits: Limits) -> Self {
        StreamParser {
            table,
            state: State {
                mode,
                limits,
                offset: 0,
                run: None,
                opaque_start: None,
                doubt: 0,
                nodes: 0,
            },
            pending: Vec::new(),
            wait: None,
            accepted: 0,
            steps: 0,
            failed: false,
        }
    }

    /// Forgets everything, including a failure.
    pub fn reset(&mut self) {
        *self = StreamParser::new(self.table, self.state.mode, self.state.limits);
    }

    /// Decisions taken so far. Tests use it to show that work grows linearly.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// Bytes held for an incomplete command.
    pub fn buffered(&self) -> usize {
        self.pending.len()
    }

    /// No partial command or run is open.
    pub fn is_idle(&self) -> bool {
        self.pending.is_empty() && self.state.run.is_none()
    }

    /// Feeds the next chunk. `sink` is called for each completed event; its
    /// error stops the parser just as a parse error does.
    pub fn push<E: From<Error>>(
        &mut self,
        chunk: &[u8],
        sink: &mut dyn FnMut(Event<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.failed {
            return Err(Error::new(self.state.offset, ErrorKind::Failed).into());
        }
        let room = self
            .state
            .limits
            .max_total_bytes
            .saturating_sub(self.accepted);
        let allowed = usize::try_from(room).map_or(chunk.len(), |r| r.min(chunk.len()));
        let chunk_in = chunk.get(..allowed).unwrap_or(chunk);
        self.accepted = self.accepted.saturating_add(widen(chunk_in.len()));
        let mut result = self.feed(chunk_in, sink);
        if result.is_ok() && allowed < chunk.len() {
            result = Err(Error::new(self.accepted, ErrorKind::TooLong).into());
        }
        self.failed = result.is_err();
        result
    }

    fn feed<E: From<Error>>(
        &mut self,
        mut chunk: &[u8],
        sink: &mut dyn FnMut(Event<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        // First top up a held partial command with just what it asked for.
        while !self.pending.is_empty() {
            let take = match self.wait {
                Some(Wait::Length(n)) => n.saturating_sub(self.pending.len()),
                Some(Wait::Byte(b, limit)) => {
                    let room = limit.saturating_sub(self.pending.len());
                    chunk
                        .iter()
                        .take(room)
                        .position(|&x| x == b)
                        .map_or(room, |p| p.saturating_add(1))
                }
                None => 0,
            }
            .min(chunk.len());
            let (now, later) = chunk.split_at_checked(take).unwrap_or((chunk, &[]));
            self.pending.extend_from_slice(now);
            chunk = later;
            let satisfied = match self.wait {
                Some(Wait::Length(n)) => self.pending.len() >= n,
                // Re-scan only when the terminator has arrived or the bound
                // is reached, so small chunks stay linear.
                Some(Wait::Byte(b, limit)) => now.last() == Some(&b) || self.pending.len() >= limit,
                None => true,
            };
            if !satisfied {
                if chunk.is_empty() {
                    return Ok(());
                }
                continue;
            }
            let (used, wait) =
                self.state
                    .drain(self.table, &self.pending, false, &mut self.steps, sink)?;
            self.pending.drain(..used.min(self.pending.len()));
            self.wait = wait;
        }
        // Then read straight from the caller's chunk, copying only a tail.
        let (used, wait) = self
            .state
            .drain(self.table, chunk, false, &mut self.steps, sink)?;
        self.pending
            .extend_from_slice(chunk.get(used..).unwrap_or(&[]));
        self.wait = wait;
        Ok(())
    }

    /// Call at end of input: an incomplete command is an error (strict) or
    /// opaque bytes (lenient). Afterwards the parser is ready for reuse only
    /// after `reset`.
    pub fn finish<E: From<Error>>(
        &mut self,
        sink: &mut dyn FnMut(Event<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.failed {
            return Err(Error::new(self.state.offset, ErrorKind::Failed).into());
        }
        let pending = core::mem::take(&mut self.pending);
        let result = self
            .state
            .drain(self.table, &pending, true, &mut self.steps, sink)
            .and_then(|_| self.state.end_run(sink))
            .and_then(|()| self.state.end_opaque(sink));
        self.failed = true; // the stream is over either way
        result
    }

    /// One-shot: the whole input, then `finish`.
    pub fn parse_all<E: From<Error>>(
        &mut self,
        input: &[u8],
        sink: &mut dyn FnMut(Event<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        self.push(input, sink)?;
        self.finish(sink)
    }
}

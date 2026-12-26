//! What tests of dialects and of the engine need (PRN03): a dialect that
//! fails on demand ([`FaultyDialect`]), a second, fully specified printer
//! language ([`toy`]) and the checks every dialect must pass
//! ([`conformance`]).

pub mod conformance;
pub mod toy;

use alloc::vec;
use alloc::vec::Vec;

use fault_plan::FaultPlan;
use printer_model::{
    DeviceIdentity, DeviceJob, JobSourceError, JobTicket, PrinterCapabilities, StatusModel,
};

use crate::{
    DialectError, Emit, EncodeError, Expectations, Framed, JobEncoder, JobHeader, JobPhase, Report,
    ResolvedMedia, StreamDialect, MIN_CHUNK,
};

/// The one operation of an encoder.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DialectOp {
    Encode,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DialectEffect {
    /// The encoder reports a source failure.
    Source,
    /// The encoder reports that a page changed.
    SpecChanged,
    /// The encoder silently flips one bit of its output at this offset
    /// (modulo the chunk): an encoder bug for the validator to catch.
    Corrupt { at: usize },
    /// The encoder silently drops the chunk's last byte.
    Truncate,
}

/// Wraps a dialect; faults are aimed at chosen encoder calls, counted over
/// every encoder the dialect makes (the dry run first, then the send).
pub struct FaultyDialect<D> {
    pub inner: D,
    plan: alloc::rc::Rc<core::cell::RefCell<FaultPlan<DialectOp, DialectEffect>>>,
}

impl<D> FaultyDialect<D> {
    pub fn new(inner: D, plan: FaultPlan<DialectOp, DialectEffect>) -> Self {
        FaultyDialect {
            inner,
            plan: alloc::rc::Rc::new(core::cell::RefCell::new(plan)),
        }
    }

    pub fn pending(&self) -> usize {
        self.plan.borrow().pending()
    }
}

pub struct FaultyEncoder<E> {
    inner: E,
    failed: Option<EncodeError>,
    plan: alloc::rc::Rc<core::cell::RefCell<FaultPlan<DialectOp, DialectEffect>>>,
}

impl<E: JobEncoder> JobEncoder for FaultyEncoder<E> {
    fn next(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError> {
        // An injected failure sticks, as a real one must (DI-P6).
        if let Some(error) = self.failed {
            return Err(error);
        }
        let effect = self.plan.borrow_mut().next(DialectOp::Encode);
        self.failed = match effect {
            Some(DialectEffect::Source) => Some(EncodeError::Source(JobSourceError::Unavailable)),
            Some(DialectEffect::SpecChanged) => Some(EncodeError::SpecChanged),
            _ => None,
        };
        if let Some(error) = self.failed {
            return Err(error);
        }
        let mut emit = self.inner.next(job, out)?;
        if let Emit::Bytes { len, .. } = &mut emit {
            match effect {
                Some(DialectEffect::Corrupt { at }) => {
                    for byte in out[..*len].iter_mut().skip(at % (*len).max(1)).take(1) {
                        *byte ^= 0x01;
                    }
                }
                Some(DialectEffect::Truncate) => *len = len.saturating_sub(1),
                _ => {}
            }
        }
        Ok(emit)
    }
}

impl<D: StreamDialect> StreamDialect for FaultyDialect<D> {
    type Frame = D::Frame;
    type Encoder = FaultyEncoder<D::Encoder>;

    fn name(&self) -> &'static str {
        self.inner.name()
    }
    fn completion_needs_busy(&self) -> bool {
        self.inner.completion_needs_busy()
    }
    fn capabilities(&self, id: &DeviceIdentity) -> PrinterCapabilities {
        self.inner.capabilities(id)
    }
    fn status_model(&self, id: &DeviceIdentity) -> StatusModel {
        self.inner.status_model(id)
    }
    fn connect_bytes(&self, id: &DeviceIdentity) -> &[u8] {
        self.inner.connect_bytes(id)
    }
    fn status_request(
        &mut self,
        id: &DeviceIdentity,
        phase: JobPhase,
        out: &mut [u8],
    ) -> Option<usize> {
        self.inner.status_request(id, phase, out)
    }
    fn reset_framing(&mut self) {
        self.inner.reset_framing();
    }
    fn frame_status(&mut self, bytes: &[u8]) -> Framed<D::Frame> {
        self.inner.frame_status(bytes)
    }
    fn interpret(&mut self, frame: &D::Frame, phase: JobPhase) -> Report {
        self.inner.interpret(frame, phase)
    }
    fn begin_job(
        &mut self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Result<Self::Encoder, DialectError> {
        Ok(FaultyEncoder {
            inner: self.inner.begin_job(header, media, ticket)?,
            failed: None,
            plan: self.plan.clone(),
        })
    }
    fn expectations(
        &self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Expectations {
        self.inner.expectations(header, media, ticket)
    }
}

/// Every job byte an encoder emits with output buffers of the given sizes,
/// used in turn. `None` if it fails or runs past a million calls. (DI-P1.)
pub fn drain_encoder(
    encoder: &mut dyn JobEncoder,
    job: &mut dyn DeviceJob,
    sizes: &[usize],
) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    for call in 0..1_000_000 {
        let size = sizes
            .get(call % sizes.len().max(1))
            .copied()
            .unwrap_or(MIN_CHUNK)
            .max(MIN_CHUNK);
        let mut out = vec![0; size];
        match encoder.next(job, &mut out).ok()? {
            Emit::Bytes { len, .. } => all.extend_from_slice(out.get(..len)?),
            Emit::Done => return Some(all),
        }
    }
    None
}

/// Frames a reply stream delivered in chunks of `chunk` bytes, as the engine
/// does. Panics if the dialect breaks DI-P3. (DI-P2, DI-P3.)
pub fn frame_all<D: StreamDialect>(
    dialect: &mut D,
    bytes: &[u8],
    chunk: usize,
) -> (Vec<D::Frame>, usize) {
    let mut frames = Vec::new();
    let mut errors = 0;
    let mut held: Vec<u8> = Vec::new();
    for piece in bytes.chunks(chunk.max(1)) {
        held.extend_from_slice(piece);
        loop {
            let framed = dialect.frame_status(&held);
            assert!(framed.consumed <= held.len(), "DI-P3: consumed too much");
            match framed.frame {
                Some(Ok(frame)) => frames.push(frame),
                Some(Err(_)) => {
                    assert!(framed.consumed >= 1, "DI-P3: an error must consume");
                    errors += 1;
                }
                None => {}
            }
            if framed.consumed == 0 {
                break;
            }
            held.drain(..framed.consumed);
        }
    }
    (frames, errors)
}

//! Fakes for the two sides of the seam: a job whose pages fail on demand, and
//! a device that does what a script says.

// A status is kept inline (PrinterStatus is a few hundred bytes): jobs finish
// rarely, and an outcome must be constructible without allocating.
#![allow(clippy::large_enum_variant, clippy::result_large_err)]

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use fault_plan::FaultPlan;
use mono_clock::Wait;
use print_raster::testing::{RowEffect, RowOp, ScriptedRows};
use print_raster::{Raster, RasterSpec};

use crate::{
    CancelOutcome, DeviceError, DeviceIdentity, DeviceJob, DeviceSignal, Doubt, Failure,
    FailureKind, JobOutcome, JobSourceError, JobTag, JobTicket, PageData, PrintDevice,
    PrinterCapabilities, PrinterStatus, Reconcile, StartError, Step,
};

/// The one operation of a job source.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobOp {
    Open,
}

/// How opening a page, or the page opened, can go wrong.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobFault {
    /// The page cannot be opened.
    OpenFails,
    /// Its row source fails at this row.
    RowFails { row: u32 },
    /// Its row source ends at this row.
    EndsEarly { row: u32 },
    /// The page is one row shorter than it was before.
    SpecChanges,
}

/// A job made of pages held in memory, with faults on chosen openings.
pub struct ScriptedJob {
    tag: JobTag,
    pages: Vec<Raster>,
    faults: FaultPlan<JobOp, JobFault>,
}

impl ScriptedJob {
    pub fn new(tag: JobTag, pages: Vec<Raster>) -> Self {
        ScriptedJob {
            tag,
            pages,
            faults: FaultPlan::new(),
        }
    }

    /// The opening after `skip` successful ones goes wrong.
    pub fn fail_opening(&mut self, skip: u32, fault: JobFault) {
        self.faults.queue_after(JobOp::Open, skip, fault);
    }

    /// Faults not yet fired.
    pub fn pending(&self) -> usize {
        self.faults.pending()
    }
}

impl DeviceJob for ScriptedJob {
    fn tag(&self) -> &JobTag {
        &self.tag
    }

    fn page_count(&self) -> u32 {
        u32::try_from(self.pages.len()).unwrap_or(u32::MAX)
    }

    fn open_page(&mut self, index: u32) -> Result<PageData, JobSourceError> {
        let fault = self.faults.next(JobOp::Open);
        if fault == Some(JobFault::OpenFails) {
            return Err(JobSourceError::Unavailable);
        }
        let page = self
            .pages
            .get(index as usize)
            .ok_or(JobSourceError::NoSuchPage)?;
        let mut spec: RasterSpec = page.spec();
        let mut row_faults = FaultPlan::new();
        match fault {
            Some(JobFault::RowFails { row }) => {
                row_faults.queue_after(RowOp::Row, row, RowEffect::Fail)
            }
            Some(JobFault::EndsEarly { row }) => {
                row_faults.queue_after(RowOp::Row, row, RowEffect::EndEarly)
            }
            // The source stays consistent with itself (`collect` refuses extra
            // rows): a whole, shorter page where a longer one was before.
            Some(JobFault::SpecChanges) => spec.height = spec.height.saturating_sub(1),
            _ => {}
        }
        let rows = (0..spec.height)
            .filter_map(|y| page.row(y).map(<[u8]>::to_vec))
            .collect::<Vec<_>>();
        Ok(PageData::Rows(Box::new(ScriptedRows::new(
            spec, rows, row_faults,
        ))))
    }
}

/// What one `start` leads to.
pub enum Script {
    /// `start` fails.
    Refuse(StartError),
    /// `start` succeeds; each `step` returns the next entry after emitting its
    /// signals. When they run out the job never finishes.
    Run(Vec<(Step, Vec<DeviceSignal>)>),
}

/// A call made on a [`ScriptedDevice`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Call {
    Status,
    Start {
        pages: u32,
    },
    Step,
    /// A page was opened from the job; `ok` says whether that worked.
    PageOpened {
        page: u32,
        ok: bool,
    },
    Reconcile,
    Cancel,
    Acknowledge,
}

/// A printer that follows a script, and keeps the in-doubt latch.
///
/// Like a driver it pulls its pages from the job: before a step reports
/// [`DeviceSignal::PageDone`] the page is opened. If that fails in the first
/// step with no page done, the job ends with `FailureKind::JobSource`; after
/// any step or page it ends in [`Doubt::JobSource`].
pub struct ScriptedDevice {
    identity: DeviceIdentity,
    capabilities: PrinterCapabilities,
    scripts: VecDeque<Script>,
    statuses: VecDeque<Result<PrinterStatus, DeviceError>>,
    reconciles: VecDeque<Result<Reconcile, DeviceError>>,
    cancels: VecDeque<Result<CancelOutcome, DeviceError>>,
    pages_done: u32,
    /// A step of the running job has returned: bytes may have gone.
    stepped: bool,
    running: Option<VecDeque<(Step, Vec<DeviceSignal>)>>,
    signals: Vec<DeviceSignal>,
    calls: Vec<Call>,
    in_doubt: bool,
}

impl ScriptedDevice {
    pub fn new(identity: DeviceIdentity, capabilities: PrinterCapabilities) -> Self {
        ScriptedDevice {
            identity,
            capabilities,
            scripts: VecDeque::new(),
            statuses: VecDeque::new(),
            reconciles: VecDeque::new(),
            cancels: VecDeque::new(),
            pages_done: 0,
            stepped: false,
            running: None,
            signals: Vec::new(),
            calls: vec![],
            in_doubt: false,
        }
    }

    pub fn script(&mut self, script: Script) {
        self.scripts.push_back(script);
    }

    pub fn answer_status(&mut self, status: Result<PrinterStatus, DeviceError>) {
        self.statuses.push_back(status);
    }

    pub fn answer_reconcile(&mut self, answer: Result<Reconcile, DeviceError>) {
        self.reconciles.push_back(answer);
    }

    /// The next `cancel` answers this. `Ok(Cancelled)` ends the job: with no
    /// step taken it is simply gone; after a step the next `step` reports
    /// `Failed(Cancelled)` with `effect_started`, and the device is latched
    /// until acknowledged. `Ok(Requested)` leaves it to the script.
    pub fn answer_cancel(&mut self, answer: Result<CancelOutcome, DeviceError>) {
        self.cancels.push_back(answer);
    }

    pub fn calls(&self) -> &[Call] {
        &self.calls
    }
}

impl PrintDevice for ScriptedDevice {
    fn identity(&self) -> &DeviceIdentity {
        &self.identity
    }

    fn capabilities(&self) -> &PrinterCapabilities {
        &self.capabilities
    }

    fn status(&mut self, _wait: Wait) -> Result<PrinterStatus, DeviceError> {
        self.calls.push(Call::Status);
        self.statuses
            .pop_front()
            .unwrap_or(Err(DeviceError::Timeout))
    }

    fn start(
        &mut self,
        job: &mut dyn DeviceJob,
        _ticket: &JobTicket,
        _limit: Wait,
    ) -> Result<(), StartError> {
        self.calls.push(Call::Start {
            pages: job.page_count(),
        });
        if self.in_doubt {
            return Err(StartError::before_effect(
                FailureKind::PreviousJobInDoubt,
                None,
            ));
        }
        if self.running.is_some() {
            return Err(StartError::before_effect(FailureKind::NotReady, None));
        }
        match self.scripts.pop_front() {
            Some(Script::Run(steps)) => {
                self.running = Some(steps.into());
                self.pages_done = 0;
                self.stepped = false;
                Ok(())
            }
            Some(Script::Refuse(error)) => Err(error),
            None => Err(StartError::before_effect(FailureKind::Unreachable, None)),
        }
    }

    fn step(&mut self, job: &mut dyn DeviceJob, _wait: Wait) -> Step {
        self.calls.push(Call::Step);
        let Some(steps) = &mut self.running else {
            return Step::Idle;
        };
        let stepped_before = core::mem::replace(&mut self.stepped, true);
        let Some((mut step, mut signals)) = steps.pop_front() else {
            return Step::Working;
        };
        let mut failed_at = None;
        for (at, signal) in signals.iter().enumerate() {
            let DeviceSignal::PageDone { page, .. } = *signal else {
                continue;
            };
            let ok = job.open_page(page).is_ok();
            self.calls.push(Call::PageOpened { page, ok });
            if !ok {
                failed_at = Some(at);
                break;
            }
            self.pages_done += 1;
        }
        if let Some(at) = failed_at {
            // What was reported before the failing page stands; the script's
            // success for the rest of this step never happened.
            signals.truncate(at);
            step = Step::Finished(if stepped_before || self.pages_done > 0 {
                JobOutcome::InDoubt(Doubt::JobSource)
            } else {
                JobOutcome::Failed(StartError::before_effect(FailureKind::JobSource, None))
            });
        }
        self.signals.extend(signals);
        if let Step::Finished(outcome) = &step {
            // Only `acknowledge_in_doubt` clears the latch.
            // A cancel that may have left paper latches when it is delivered,
            // so an acknowledgement given before then does not count.
            self.in_doubt |= match outcome {
                JobOutcome::InDoubt(_) => true,
                JobOutcome::Failed(f) => f.kind == FailureKind::Cancelled && f.effect_started,
                _ => false,
            };
            self.running = None;
        }
        step
    }

    fn drain_events(&mut self, out: &mut dyn FnMut(DeviceSignal)) {
        self.signals.drain(..).for_each(out);
    }

    fn reconcile(&mut self, _tag: &JobTag, _wait: Wait) -> Result<Reconcile, DeviceError> {
        self.calls.push(Call::Reconcile);
        let answer = self
            .reconciles
            .pop_front()
            .unwrap_or(Ok(Reconcile::Unknown));
        if let Ok(Reconcile::Finished(JobOutcome::InDoubt(_))) = answer {
            self.in_doubt = true;
        }
        answer
    }

    fn cancel(&mut self) -> Result<CancelOutcome, DeviceError> {
        self.calls.push(Call::Cancel);
        let answer = self.cancels.pop_front().unwrap_or(Ok(match self.running {
            Some(_) => CancelOutcome::TooLate,
            None => CancelOutcome::NoJob,
        }));
        if answer == Ok(CancelOutcome::Cancelled) && self.running.is_some() {
            if self.stepped {
                // Paper may show part of the job: it still ends with an
                // outcome, and nothing new starts until a person has looked.
                let failed = Failure {
                    kind: FailureKind::Cancelled,
                    effect_started: true,
                    pages_completed: self.pages_done,
                    status: None,
                };
                let end = (Step::Finished(JobOutcome::Failed(failed)), Vec::new());
                self.running = Some(VecDeque::from([end]));
                self.in_doubt = true;
            } else {
                self.running = None;
            }
        }
        answer
    }

    fn needs_acknowledgement(&self) -> bool {
        self.in_doubt
    }

    fn acknowledge_in_doubt(&mut self) {
        self.calls.push(Call::Acknowledge);
        self.in_doubt = false;
    }
}

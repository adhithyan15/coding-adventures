//! One checked image for the device's single admitted program slot.

use board_vm_ir::{FeatureSet, Module};
use board_vm_runtime::fast::{
    next_counter, FastForm, FastRunError, Port, ProgramId, Request, Workspace,
};
use board_vm_runtime::{
    BoardHal, RunCursor, RunEnd, RunReport, Runtime, RuntimeError, RuntimeErrorKind,
};

pub(super) struct LiveFast<'a> {
    form: Option<FastForm<'a>>,
    workspace: Workspace,
    program: ProgramId,
    read_cycles: Option<fn() -> u32>,
    last_cycles: Option<u32>,
}

impl<'a> LiveFast<'a> {
    pub(super) const fn new() -> Self {
        Self {
            form: None,
            workspace: Workspace::new(),
            program: ProgramId {
                slot: 0,
                generation: 0,
            },
            read_cycles: None,
            last_cycles: None,
        }
    }

    pub(super) fn attach(&mut self, words: &'a mut [u32], read_cycles: Option<fn() -> u32>) {
        self.form = Some(FastForm::new(words));
        self.read_cycles = read_cycles;
        self.last_cycles = None;
    }

    pub(super) fn invalidate(&mut self) {
        if let Some(form) = &mut self.form {
            form.committed(self.program.slot);
        }
        self.last_cycles = None;
    }

    pub(super) fn is_attached(&self) -> bool {
        self.form.is_some()
    }

    /// The admitted bytes remain in the live device's private program array.
    /// Translation borrows them only until the end of this call. The checked
    /// cache carries the slot, upload generation and translation epoch.
    pub(super) fn translate(&mut self, module: &Module<'_>, capabilities: FeatureSet, port: Port) {
        let Some(form) = &mut self.form else {
            return;
        };
        self.program.generation = next_counter(self.program.generation);
        let request = Request {
            slot: self.program.slot,
            generation: self.program.generation,
            module,
            capabilities,
            port,
        };
        let before = self.read_cycles.map(|read| read());
        // Admission has already succeeded. Translation can decline an image.
        let _ = form.translate(request, &mut self.workspace);
        self.last_cycles = self
            .read_cycles
            .zip(before)
            .map(|(read, before)| read().wrapping_sub(before));
    }

    pub(super) fn last_translation_cycles(&self) -> Option<u32> {
        self.last_cycles
    }

    /// Return None before starting if this request needs the admitted stack
    /// path. Leaving selection to the general fast entry would send refusals
    /// through its validating fallback, unnecessarily revalidating a live
    /// module whose bytes have been admitted and cannot have changed.
    pub(super) fn run<H: BoardHal, const S: usize, const N: usize>(
        &mut self,
        runtime: &mut Runtime<H, S, N>,
        module: &Module<'_>,
        budget: u32,
        end: RunEnd,
    ) -> Option<Result<RunReport, RuntimeError>> {
        let form = self.form.as_mut()?;
        if runtime
            .fast_refusal(form, self.program, module, budget, end)
            .is_some()
        {
            return None;
        }
        Some(
            runtime
                .run_module_fast_slice(
                    form,
                    self.program,
                    module,
                    &mut self.workspace,
                    &mut RunCursor::new(),
                    budget,
                    end,
                )
                .map_err(|error| match error {
                    FastRunError::Run(error) => error,
                    // This path enters only with a fresh foreground cursor.
                    FastRunError::CursorInvalidated => RuntimeError {
                        ip: 0,
                        kind: RuntimeErrorKind::BoardFault,
                    },
                }),
        )
    }
}

//! # Size probe: what the fast build adds to each board (BVM25 5.4)
//!
//! No board turns the fast form on yet, so no real image holds its code. This
//! module lets `fast_size.py` measure it anyway, with each board's own limits,
//! HAL ([`BenchHal`]) and features:
//!
//! ```text
//!   live,board-X,size-probe        the interpreter's entries      (baseline)
//!   live,board-X,size-probe-fast   the same, plus the fast form's
//! ```
//!
//! The difference between the two builds is what a board pays for the fast
//! form. The functions here only make code reachable, so that link-time
//! optimisation keeps it. Nothing calls them and no image ships them.
//!
//! The `BVM_SIZE_*` statics carry `size_of` out of the compiler: the script
//! reads each symbol's size from the object file, so a figure is the target's
//! own layout, not the host's.

use board_vm_ir::Module;
use board_vm_runtime::{RunCursor, RunEnd, RunReport, Runtime, RuntimeError, SliceLimits};

use crate::{BenchHal, MAX_HANDLES, MAX_STACK};

type Vm = Runtime<BenchHal, MAX_STACK, MAX_HANDLES>;

macro_rules! size_of_static {
    ($name:ident, $ty:ty) => {
        #[no_mangle]
        pub static $name: [u8; core::mem::size_of::<$ty>()] = [0; core::mem::size_of::<$ty>()];
    };
}

size_of_static!(BVM_SIZE_RUNTIME, Vm);
size_of_static!(BVM_SIZE_CURSOR, RunCursor);

/// The stack interpreter's entries: in both builds, so that they cancel.
#[no_mangle]
pub fn bvm_size_interpreter(
    vm: &mut Vm,
    module: &Module<'_>,
    cursor: &mut RunCursor,
    budget: u32,
    end: RunEnd,
    limits: &SliceLimits,
) -> [Result<RunReport, RuntimeError>; 2] {
    [
        vm.run_module_slice(module, cursor, budget, end),
        vm.run_module_timed_slice(module, cursor, limits, end.keep),
    ]
}

#[cfg(feature = "size-probe-fast")]
mod fast {
    use board_vm_ir::{CapabilitySet, Module};
    use board_vm_runtime::fast::run::{FastForm, FastRunError, ProgramId, Refusal};
    use board_vm_runtime::fast::{ImageInfo, NoImage, Port, Request, Workspace, FRAME_SLOTS};
    use board_vm_runtime::{BoardHal, RunCursor, RunEnd, RunReport, SliceLimits};

    use super::Vm;
    use crate::{BenchHal, MAX_STACK};

    /// Words in the board's fast-image cache, from BVM25's "RAM, all of it
    /// static" table.
    const CACHE_WORDS: usize = if cfg!(feature = "board-uno-r4") {
        512
    } else {
        2048
    };

    size_of_static!(BVM_SIZE_CACHE, [u32; CACHE_WORDS]);
    size_of_static!(BVM_SIZE_FORM, FastForm<'static>);
    size_of_static!(BVM_SIZE_WORKSPACE, Workspace);
    size_of_static!(BVM_SIZE_FRAME, [u32; FRAME_SLOTS]);

    #[no_mangle]
    pub fn bvm_size_translate(
        form: &mut FastForm<'_>,
        program: ProgramId,
        module: &Module<'_>,
        capabilities: CapabilitySet,
        workspace: &mut Workspace,
    ) -> Result<ImageInfo, NoImage> {
        form.committed(program.slot);
        form.capabilities_are(capabilities);
        let request = Request {
            slot: program.slot,
            generation: program.generation,
            module,
            capabilities,
            port: Port::for_max_stack(MAX_STACK as u8, BenchHal::PIN_COUNT),
        };
        form.translate(request, workspace)
    }

    #[no_mangle]
    #[allow(clippy::too_many_arguments)]
    pub fn bvm_size_fast_slice(
        vm: &mut Vm,
        form: &mut FastForm<'_>,
        program: ProgramId,
        module: &Module<'_>,
        workspace: &mut Workspace,
        cursor: &mut RunCursor,
        budget: u32,
        end: RunEnd,
    ) -> Result<RunReport, FastRunError> {
        vm.run_module_fast_slice(form, program, module, workspace, cursor, budget, end)
    }

    #[no_mangle]
    #[allow(clippy::too_many_arguments)]
    pub fn bvm_size_fast_timed_slice(
        vm: &mut Vm,
        form: &mut FastForm<'_>,
        program: ProgramId,
        module: &Module<'_>,
        workspace: &mut Workspace,
        cursor: &mut RunCursor,
        limits: &SliceLimits,
        keep: bool,
    ) -> Result<RunReport, FastRunError> {
        vm.run_module_fast_timed_slice(form, program, module, workspace, cursor, limits, keep)
    }

    #[no_mangle]
    pub fn bvm_size_refusal(
        vm: &Vm,
        form: &FastForm<'_>,
        program: ProgramId,
        module: &Module<'_>,
        budget: u32,
        end: RunEnd,
    ) -> (Option<Refusal>, bool) {
        (
            vm.fast_refusal(form, program, module, budget, end),
            vm.ran_in().is_some(),
        )
    }
}

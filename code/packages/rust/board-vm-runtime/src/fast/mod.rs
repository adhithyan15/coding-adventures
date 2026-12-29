//! # The fast form (BVM25)
//!
//! BVM25 turns a validated BVM1 module, once, at upload, into fixed-width
//! operations over a frame of untagged 32-bit slots, and proves at the same
//! moment what the stack interpreter checks on every instruction. This
//! module is work item 3 of that plan: everything except the on-board loop.
//!
//! ```text
//!   BVM1 module ──> type pass ──> translator ──> image check ──> image
//!                   (walk)        (translate)    (check)         (ImageSlot)
//!                      │              │
//!                      └── "no image", with a reason ──> stack interpreter
//! ```
//!
//! | file        | holds                                                  |
//! |-------------|--------------------------------------------------------|
//! | `op`        | the operation word and operation codes                 |
//! | `walk`      | the type pass, one instruction at a time               |
//! | `translate` | the translator, and the replay (translation that only counts) |
//! | `check`     | the independent image check                            |
//! | `run`       | the fast loop, in the runtime                          |
//!
//! Nothing here takes a host service, allocates, or uses `unsafe`: every
//! working structure is a field of [`Workspace`], and the image goes into a
//! buffer the caller lends. **The runtime's run path does not call any of
//! it**; wiring the loop in is BVM25 work item 5.
//!
//! ## One rule, one place
//!
//! Operand types, results, value-dependent faults and handle kinds are read
//! from `board_vm_ir::signature`; no file here writes such a rule again.

pub mod check;
pub mod op;
pub mod run;
pub mod translate;
pub mod walk;

use board_vm_ir::{decode_next, CapabilitySet, Module, Op};

pub use run::{FastForm, FastRunError, ProgramId, RanIn, Refusal};
pub use translate::Workspace;

/// The largest frame any port uses, in slots. A port with `max_stack` 32 has
/// 64; one with 16 has 32.
pub const FRAME_SLOTS: usize = 64;
/// The largest cache any port uses, in words (BVM25, "RAM, all of it
/// static": 2,048 on the ESP32 and Pico, 512 on the Uno R4).
pub const MAX_CODE_WORDS: usize = 2048;

/// What a board port fixes at compile time, as far as translation cares.
///
/// ```text
///   slot  0 .. 7                        the eight locals
///   slot  8 .. 8+max_stack-1            stack positions 0, 1, ...
///   slot  8+max_stack .. +K-1           constant slots (prologue only)
///   slot  8+max_stack+K                 the temporary of a swap
/// ```
///
/// | port        | max_stack | K | slot limit | frame |
/// |-------------|-----------|---|------------|-------|
/// | ESP32, Pico | 32        | 8 | 49         | 64    |
/// | Uno R4      | 16        | 6 | 31         | 32    |
///
/// (The Uno R4's 32-slot frame would leave room for 7 constant slots; 6 is
/// BVM25's choice and keeps one slot spare.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port {
    /// The board's `MAX_STACK`, 1..=32.
    pub max_stack: u8,
    /// `K`, the number of constant slots, at most [`Port::MAX_CONSTANTS`].
    pub constant_slots: u8,
    /// The HAL's `PIN_COUNT`, for range faults on constant pins.
    pub pin_count: u16,
}

impl Port {
    pub const MAX_CONSTANTS: u8 = 8;
    pub const STACK_BASE: u8 = 8;

    /// The port of BVM25's table for this `max_stack`.
    pub const fn for_max_stack(max_stack: u8, pin_count: u16) -> Self {
        Self {
            max_stack,
            constant_slots: if max_stack > 16 { 8 } else { 6 },
            pin_count,
        }
    }

    /// Whether the numbers describe a frame this crate can hold.
    pub const fn is_supported(self) -> bool {
        self.max_stack >= 1 && self.max_stack <= 32 && self.constant_slots <= Self::MAX_CONSTANTS
    }

    pub const fn constant_base(self) -> u8 {
        Self::STACK_BASE + self.max_stack
    }

    /// The swap's temporary slot.
    pub const fn temporary(self) -> u8 {
        self.constant_base() + self.constant_slots
    }

    /// Every slot a checked image names is below this.
    pub const fn slot_limit(self) -> u8 {
        self.temporary() + 1
    }

    /// The frame's size: the slot limit rounded up to a power of two, so that
    /// masking a slot number needs no bounds check.
    pub const fn frame_slots(self) -> usize {
        (self.slot_limit() as usize).next_power_of_two()
    }
}

/// Why a module has no image. Never an error: the module runs in the stack
/// interpreter. BVM25's "When the fast form is not used".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoImage {
    /// The board is built without the feature. No code in this module can
    /// return it: it is what a board without the module reports.
    NotBuilt,
    /// No backward jump: a straight-line program gains nothing.
    NoLoop,
    /// Some operand may have a type its consumer refuses, paths disagree at
    /// a join, or a local may be unassigned at a backward jump.
    TypeMismatchPossible,
    /// A constant operand of a call would fault every time it ran (a
    /// `gpio.open` mode of 4). The stack interpreter reports the fault.
    CallWouldFault,
    TypePassLimit,
    HandleSetNotExact,
    ReturnTypeNotSingle,
    /// An instruction or call the fast form has no operation for. Every
    /// capability a *validated* module can call is either dedicated or
    /// bridged, so what produces it is a module that does not pass
    /// `validate`: the translator validates again and refuses.
    OutsideFastSet,
    UsesByteValues,
    /// A fixed record overflowed.
    TranslatorLimit,
    ImageTooLarge,
    JumpTooFar,
    ImageCheckFailed,
}

/// Facts about an image, and the high-water marks of the fixed records, for
/// the corpus tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImageInfo {
    /// Words through the trailing `HALT`.
    pub words: u16,
    /// Words of the prologue that loads the constant slots.
    pub prologue_words: u16,
    /// Every stack position left at every `HALT` and `RETURN_TOP` has one
    /// type, so a run may keep its stack.
    pub keepable: bool,
    /// Type passes used.
    pub passes: u8,
    pub constants: u8,
    /// Bytecode instructions in the module.
    pub instructions: u32,
    pub high_water: HighWater,
}

impl ImageInfo {
    /// The facts of no image: `Default`, usable in a `const`.
    pub const EMPTY: Self = Self {
        words: 0,
        prologue_words: 0,
        keepable: false,
        passes: 0,
        constants: 0,
        instructions: 0,
        high_water: HighWater::EMPTY,
    };
}

/// The most of each fixed record that was in use at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HighWater {
    pub live_targets: u8,
    pub late_targets: u8,
    pub pending_jumps: u8,
    pub join_depth: u8,
}

impl HighWater {
    /// Nothing in use: `Default`, usable in a `const`.
    pub const EMPTY: Self = Self {
        live_targets: 0,
        late_targets: 0,
        pending_jumps: 0,
        join_depth: 0,
    };
}

/// The most RAM the fast form's two statics may take on any target, the image
/// cache apart (a board sizes that itself). Checked at compile time, so that
/// every build with the feature, a board's included, fails when one grows
/// past it. BVM27 1.4 records the figures; `fast_size.py` in the bench gates
/// them per port.
const _: () = assert!(core::mem::size_of::<Workspace>() <= 1300);
const _: () = assert!(core::mem::size_of::<run::FastForm<'static>>() <= 352);

/// What identifies an image (BVM25, "Where the image lives"). A paused run
/// resumes only on a field-for-field equal key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageKey {
    /// The program slot.
    pub slot: u8,
    /// That slot's upload generation. Never 0.
    pub generation: u32,
    pub capabilities: CapabilitySet,
    /// The port the image was translated for. A run takes its port from
    /// here, so translation and execution cannot disagree about the frame.
    pub port: Port,
    /// Counts writes of the cache. Never 0.
    pub epoch: u32,
}

/// The next value of a wrapping counter in which 0 means "none".
///
/// ```text
///   0 -> 1,  41 -> 42,  u32::MAX -> 1
/// ```
pub const fn next_counter(value: u32) -> u32 {
    let next = value.wrapping_add(1);
    if next == 0 {
        1
    } else {
        next
    }
}

/// One translation request.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub slot: u8,
    pub generation: u32,
    pub module: &'a Module<'a>,
    pub capabilities: CapabilitySet,
    pub port: Port,
}

/// The fast-image cache: a buffer the board lends, and the key of what is in
/// it.
///
/// The order of writes is the rule that matters: the key is cleared before
/// the first word is written and set only after the image check has passed,
/// so no valid key ever describes words being written or refused.
pub struct ImageSlot<'a> {
    words: &'a mut [u32],
    key: Option<ImageKey>,
    info: ImageInfo,
    epoch: u32,
}

impl<'a> ImageSlot<'a> {
    /// `words` should be a power of two no larger than [`MAX_CODE_WORDS`];
    /// any other length gets no image ([`NoImage::ImageTooLarge`]).
    pub const fn new(words: &'a mut [u32]) -> Self {
        Self {
            words,
            key: None,
            info: ImageInfo::EMPTY,
            epoch: 0,
        }
    }

    pub fn key(&self) -> Option<ImageKey> {
        self.key
    }

    /// The image's facts, while there is an image.
    pub fn info(&self) -> Option<ImageInfo> {
        self.key.map(|_| self.info)
    }

    pub fn words(&self) -> &[u32] {
        self.words
    }

    /// Forget the image.
    pub fn discard(&mut self) {
        self.key = None;
    }

    /// A commit to `slot`: its image, if this is it, is gone.
    pub fn committed(&mut self, slot: u8) {
        if self.key.is_some_and(|key| key.slot == slot) {
            self.key = None;
        }
    }

    /// The board's capability set is now `capabilities`.
    pub fn capabilities_are(&mut self, capabilities: CapabilitySet) {
        if self.key.is_some_and(|key| key.capabilities != capabilities) {
            self.key = None;
        }
    }

    /// Translate, check, and only then publish the key.
    pub fn translate(
        &mut self,
        request: Request<'_>,
        workspace: &mut Workspace,
    ) -> Result<ImageInfo, NoImage> {
        let info = self.write_words(request, workspace)?;
        self.publish(request, workspace, info)
    }

    /// [`Self::translate`] with a step between the last write of the
    /// translator and the image check. The check distrusts the translator, so
    /// whatever `before_check` does to the words is exactly what a translator
    /// bug could do; a test corrupts them here and requires a refusal.
    #[cfg(feature = "fast-test-hooks")]
    pub fn translate_with(
        &mut self,
        request: Request<'_>,
        workspace: &mut Workspace,
        before_check: &mut dyn FnMut(&mut [u32]),
    ) -> Result<ImageInfo, NoImage> {
        let info = self.write_words(request, workspace)?;
        before_check(self.words);
        self.publish(request, workspace, info)
    }

    /// Forget the old image, then write the new words.
    fn write_words(
        &mut self,
        request: Request<'_>,
        workspace: &mut Workspace,
    ) -> Result<ImageInfo, NoImage> {
        self.key = None;
        self.epoch = next_counter(self.epoch);
        translate::translate(
            request.module,
            request.capabilities,
            request.port,
            self.words,
            workspace,
        )
    }

    /// The image check, and the key only if it passes.
    fn publish(
        &mut self,
        request: Request<'_>,
        workspace: &mut Workspace,
        info: ImageInfo,
    ) -> Result<ImageInfo, NoImage> {
        check::check(
            request.module,
            request.capabilities,
            request.port,
            self.words,
            &mut workspace.check,
        )
        .map_err(|_| NoImage::ImageCheckFailed)?;
        self.info = info;
        self.key = Some(ImageKey {
            slot: request.slot,
            generation: request.generation,
            capabilities: request.capabilities,
            port: request.port,
            epoch: self.epoch,
        });
        Ok(info)
    }
}

/// The form of a module and, when it is not fast, why: a function of the
/// module bytes, the capability set and the port, and nothing else.
pub fn form_of(
    module: &Module<'_>,
    capabilities: CapabilitySet,
    port: Port,
    words: &mut [u32],
    workspace: &mut Workspace,
) -> Result<ImageInfo, NoImage> {
    ImageSlot::new(words).translate(
        Request {
            slot: 0,
            generation: 1,
            module,
            capabilities,
            port,
        },
        workspace,
    )
}

/// Whether any jump goes backwards.
pub(crate) fn has_loop(code: &[u8]) -> bool {
    let mut ip = 0;
    while let Ok((op, next)) = decode_next(code, ip) {
        if matches!(
            op,
            Op::JumpS8(o) | Op::JumpIfFalseS8(o) | Op::JumpIfTrueS8(o) if o < 0
        ) {
            return true;
        }
        ip = next;
    }
    false
}

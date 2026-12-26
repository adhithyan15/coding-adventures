//! # Resumable compiled functions: compiled frames on the VM's own stack
//!
//! A compiled function that calls another function has to agree with the
//! interpreter on three budgets: how **deep** the call stack is, how many
//! **register slots** it holds, and how many **instructions** have run. The
//! simplest way to agree is not to keep a second set of books at all: a
//! compiled function runs as an ordinary [`VMFrame`](crate::frame::VMFrame)
//! on the VM's frame stack, and the one dispatch loop drives it.
//!
//! ```text
//!   VM frame stack                 who runs the top frame
//!   ───────────────                ──────────────────────
//!   main   (compiled)   ◀─┐
//!   f      (interpreted)  │ one loop: an interpreted frame executes one
//!   g      (compiled)   ──┘ instruction, a compiled frame is resumed
//! ```
//!
//! So compiled code never calls another function by itself. It **yields**
//! [`CompiledStep::Call`], and the VM makes the call exactly as it makes an
//! interpreted `call`: the same depth check, the same frame, the same budget,
//! and the callee may be compiled or not. No native Rust stack is used per
//! call, so deep (or mutual) recursion ends in the VM's typed
//! `FrameOverflow`, never in a stack overflow of the host process.
//!
//! When the callee returns, the VM resumes the caller with the value.
//!
//! The instructions compiled code runs are counted one by one through
//! [`CompiledContext::step`](crate::dispatch::CompiledContext::step), which
//! also reserves the register slot the interpreter would have created for
//! the instruction's `dest`.

use std::collections::HashMap;

use crate::dispatch::CompiledContext;
use crate::errors::VMError;
use crate::value::Value;

/// What a resumed compiled function asks the VM to do next.
#[derive(Debug, Clone, PartialEq)]
pub enum CompiledStep {
    /// `dest = call callee args…`. The VM makes the call and then resumes
    /// with the callee's result (if it has one).
    Call {
        /// The function to call, by module name.
        callee: String,
        /// The argument values, kinds preserved.
        args: Vec<Value>,
        /// The IIR `dest` of the call, so the VM reserves its register.
        dest: Option<String>,
    },
    /// `ret v`: pop this frame and hand `v` to the caller.
    Return(Value),
    /// `ret_void`: pop this frame. The caller's `dest` is left alone, as the
    /// interpreter leaves it.
    ReturnVoid,
    /// Control ran past the last instruction: pop this frame.
    FellOff,
}

/// One call of a compiled function: its registers and program counter.
pub trait Activation: Send + std::fmt::Debug {
    /// Run until the next call or return.
    ///
    /// `returned` is the result of the [`CompiledStep::Call`] this activation
    /// last yielded, or `None` on the first resume and after a callee that
    /// returned nothing.
    ///
    /// # Errors
    ///
    /// The failure the interpreter would raise for the same instruction. It
    /// ends the whole run.
    fn resume(
        &mut self,
        cx: &mut CompiledContext<'_>,
        returned: Option<Value>,
    ) -> Result<CompiledStep, VMError>;
}

/// Starts one call of a compiled function, or `None` when the compiled code
/// cannot carry these arguments, or was built on something the globals (the
/// second parameter) no longer bear out. That one call is then interpreted.
pub type CompiledFunction = Box<
    dyn Fn(&[Value], &HashMap<String, Value>) -> Option<Box<dyn Activation>> + Send + Sync,
>;

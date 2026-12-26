//! # A strict machine for the class files we ship (LANG110, JVM)
//!
//! `iir-to-jvm-class-file` writes a `.class` file and real `java` runs it. This
//! crate is an independent second reader of those same bytes: it parses them,
//! verifies them and interprets them, so a developer without a JDK can still
//! *run* what ships.
//!
//! ```text
//!   .class bytes ──> load ──> Class ──> run(entry, host, limits) ──> Report
//!                     │                      │
//!                 LoadError      Returned | Threw | Fault | Limit
//!
//!   load = classfile (bytes -> constant pool, methods)
//!        + decode    (code bytes -> instructions, every operand resolved)
//!        + verify    (type-inferring dataflow, JVMS §4.10.2)
//! ```
//!
//! ## The three rules that make it evidence
//!
//! 1. **Nothing unchecked runs.** Only [`load`] can make a [`Class`], and only a
//!    `Class` can run.
//! 2. **Nothing is guessed.** An opcode, attribute, constant-pool tag, class or
//!    library member outside the tables is [`LoadError::Unmodelled`]. There is
//!    no catch-all.
//! 3. **No shared code.** The crate has no dependencies. It was written from the
//!    Java Virtual Machine Specification (§4 the class format and verifier, §6
//!    the instruction set) and the `java.lang` API documentation.
//!
//! ## Why version 49 matters
//!
//! The back end emits class version 49 and no `StackMapTable`, so HotSpot uses
//! the older *type-inferring* verifier. There is nothing in the file that says
//! what type each stack slot holds: the machine has to work it out by following
//! every path, merging what it finds where paths join.
//!
//! A pass here means "our reading of the JVMS and of the Java library computes
//! the expected answer". The `real/java` column is still what checks that
//! reading (LANG110 §1.4).

#![forbid(unsafe_code)]

mod classfile;
mod decode;
mod error;
mod interp;
mod shims;
mod types;
mod verify;

pub use decode::FORMS;
pub use error::{LoadCode, LoadError};
pub use interp::{ByteInput, ByteOutput, Fault, Host, LimitKind, Limits, Outcome, Report, Value};
pub use shims::{shim_rows, ShimRow, ShimSource};

/// A loaded and verified class. The only thing that can be run.
#[derive(Debug)]
pub struct Class(decode::Class);

/// Parse, decode and verify a class file.
///
/// # Errors
///
/// [`LoadError::Rejected`] when a JVM should refuse the bytes, and
/// [`LoadError::Unmodelled`] when the machine does not know a construct.
pub fn load(bytes: &[u8]) -> Result<Class, LoadError> {
    let file = classfile::parse(bytes)?;
    let class = decode::decode(&file)?;
    verify::verify(&class)?;
    Ok(Class(class))
}

impl Class {
    /// The descriptor of the static method `name`, if there is exactly one.
    pub fn descriptor_of(&self, name: &str) -> Option<&str> {
        let mut found = self.0.methods.iter().filter(|m| m.name == name);
        let first = found.next()?;
        found.next().is_none().then_some(first.descriptor.as_str())
    }

    /// Run the static method `name` with `descriptor`. There is no launcher:
    /// the machine invokes the method itself (LANG110 SM42). Every limit is
    /// supplied by the caller.
    pub fn run(&self, name: &str, descriptor: &str, args: &[Value], host: Host<'_>, limits: Limits) -> Report {
        interp::run(&self.0, name, descriptor, args, host, limits)
    }
}

//! One error type for the whole program.  Every failure path ends here as a value;
//! nothing in this crate panics on file contents, names or paths.

use cpu_lockstep::LockstepError;

/// Everything that can go wrong in gen or check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoldenError {
    /// A file name outside the allowed grammar (empty, `..`, a separator, ...).
    BadName(String),
    /// The data directory argument is unusable (contains `..`, not a directory).
    BadDir(String),
    /// A filesystem operation failed.
    Io { file: String, message: String },
    /// A file exceeded [`crate::store::MAX_FILE_BYTES`].
    TooLarge { file: String, len: usize },
    /// A file that must exist does not.
    Missing(String),
    /// An input file (`.asm`, or a Nib `.hex`) is not valid UTF-8.
    NotUtf8(String),
    /// The assembler rejected `U1.asm`.
    Compile { name: String, message: String },
    /// A committed Nib `.hex` input cannot be decoded (bad checksum, not hex, wrong origin).
    BadHex { file: String, message: String },
    /// The image is empty or longer than 4 KiB.
    BadImage { name: String, len: usize },
    /// The lock-step harness refused or failed the run.
    Lockstep { name: String, error: LockstepError },
    /// The Ingot-4 netlist oracle could not be built.
    Netlist {
        name: String,
        width: usize,
        message: String,
    },
    /// The netlist hit a PF46d section 10.2 case where it legitimately differs from the
    /// 4004 models (an out-of-subset opcode, a wrapped PC, a truncated jump target):
    /// an agreeing run must have none.
    Undefined {
        name: String,
        width: usize,
        detail: String,
    },
    /// The program did not halt within the step bound.
    NotHalted { name: String, steps: u64 },
    /// The final state, byte count or step count differs from the recorded PF46 section 10.3 expectation.
    StateMismatch { name: String, detail: String },
    /// A committed generated file differs from what is derived now, or a Nib `.hex` input is not canonical.
    Drift { file: String, detail: String },
    /// Bad command line.
    Usage(String),
}

impl std::fmt::Display for GoldenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadName(n) => write!(f, "refused file name {n:?}"),
            Self::BadDir(d) => write!(f, "refused data directory: {d}"),
            Self::Io { file, message } => write!(f, "{file}: {message}"),
            Self::TooLarge { file, len } => write!(f, "{file}: {len} bytes exceeds the size cap"),
            Self::Missing(file) => write!(f, "{file}: missing"),
            Self::NotUtf8(file) => write!(f, "{file}: not valid UTF-8"),
            Self::Compile { name, message } => write!(f, "{name}: compile failed: {message}"),
            Self::BadHex { file, message } => write!(f, "{file}: unusable Intel HEX: {message}"),
            Self::BadImage { name, len } => write!(f, "{name}: unusable image of {len} bytes"),
            Self::Lockstep { name, error } => write!(f, "{name}: lock-step: {error}"),
            Self::Netlist {
                name,
                width,
                message,
            } => write!(f, "{name}: netlist oracle (W={width}): {message}"),
            Self::Undefined {
                name,
                width,
                detail,
            } => write!(
                f,
                "{name}: netlist (W={width}) hit undefined behaviour: {detail}"
            ),
            Self::NotHalted { name, steps } => {
                write!(f, "{name}: did not halt within {steps} steps")
            }
            Self::StateMismatch { name, detail } => write!(f, "{name}: {detail}"),
            Self::Drift { file, detail } => {
                write!(f, "{file}: differs from regenerated ({detail})")
            }
            Self::Usage(m) => write!(f, "usage: {m}"),
        }
    }
}

impl std::error::Error for GoldenError {}

//! Select and verify the options independently of the Objective-C compiler.

use crate::MetalError;

/// Why the explicitly requested Metal safe/precise profile could not compile.
#[derive(Debug)]
pub enum SafePreciseCompileError {
    /// The native compile-options class or an instance was unavailable.
    OptionsUnavailable,
    /// A required setter or getter was unavailable on this runtime.
    MissingSelector(&'static str),
    /// A native option did not report the requested value after assignment.
    RejectedSetting {
        /// Name of the option getter.
        getter: &'static str,
        /// Required value from the Metal SDK's enum.
        expected: isize,
        /// Value returned by the runtime.
        actual: isize,
    },
    /// Metal rejected the shader after receiving the verified options.
    Compiler(MetalError),
}

impl std::fmt::Display for SafePreciseCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OptionsUnavailable => write!(f, "Metal compile options are unavailable"),
            Self::MissingSelector(name) => {
                write!(f, "Metal compile option selector {name} is unavailable")
            }
            Self::RejectedSetting {
                getter,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "Metal compile option {getter} returned {actual}, expected {expected}"
                )
            }
            Self::Compiler(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SafePreciseCompileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Compiler(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(any(target_vendor = "apple", test))]
pub(super) trait StrictOptions {
    fn responds_to(&self, selector: &'static str) -> bool;
    fn set(&mut self, setter: &'static str, value: isize);
    fn get(&self, getter: &'static str) -> isize;
}

#[cfg(any(target_vendor = "apple", test))]
pub(super) fn compile_safe_precise<T, O: StrictOptions>(
    options: Option<O>,
    compiler: impl FnOnce(&O) -> Result<T, MetalError>,
) -> Result<T, SafePreciseCompileError> {
    let mut options = options.ok_or(SafePreciseCompileError::OptionsUnavailable)?;
    // Metal/MTLLibrary.h declares both enums with NSInteger storage.
    const SETTINGS: [(&str, &str, isize); 2] = [
        ("setMathMode:", "mathMode", 0), // MTLMathModeSafe
        (
            "setMathFloatingPointFunctions:",
            "mathFloatingPointFunctions",
            1,
        ), // Precise
    ];
    for (setter, getter, _) in SETTINGS {
        for selector in [setter, getter] {
            if !options.responds_to(selector) {
                return Err(SafePreciseCompileError::MissingSelector(selector));
            }
        }
    }
    for (setter, _, value) in SETTINGS {
        options.set(setter, value);
    }
    for (_, getter, expected) in SETTINGS {
        let actual = options.get(getter);
        if actual != expected {
            return Err(SafePreciseCompileError::RejectedSetting {
                getter,
                expected,
                actual,
            });
        }
    }
    compiler(&options).map_err(SafePreciseCompileError::Compiler)
}

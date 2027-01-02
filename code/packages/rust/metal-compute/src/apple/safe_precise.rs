//! The native MTLCompileOptions adapter. Its owner lives through compilation.

use super::{AutoRelease, MetalDevice, MetalLibrary};
use crate::strict_compile::{compile_safe_precise, StrictOptions};
use crate::SafePreciseCompileError;
use objc_bridge::{msg, objc_getClass, objc_msgSend, sel, Id, Sel};

// Clang's Objective-C BOOL is signed char on Intel macOS/Mac Catalyst
// and on legacy 32-bit iOS. Modern Apple targets use bool.
#[cfg(any(
    all(
        any(target_os = "macos", target_abi = "macabi"),
        not(target_arch = "aarch64")
    ),
    all(target_os = "ios", target_pointer_width = "32")
))]
type ObjcBool = std::ffi::c_schar;
#[cfg(not(any(
    all(
        any(target_os = "macos", target_abi = "macabi"),
        not(target_arch = "aarch64")
    ),
    all(target_os = "ios", target_pointer_width = "32")
)))]
type ObjcBool = bool;

struct CompileOptions {
    owner: AutoRelease,
}

impl CompileOptions {
    fn new() -> Option<Self> {
        // SAFETY: the class name is NUL terminated. NSObject's new returns
        // an owned reference; AutoRelease releases it exactly once.
        unsafe {
            let class = objc_getClass(c"MTLCompileOptions".as_ptr()) as Id;
            if class.is_null() {
                return None;
            }
            let options = msg!(class, "new");
            if options.is_null() {
                return None;
            }
            Some(Self {
                owner: AutoRelease(options),
            })
        }
    }

    fn raw(&self) -> Id {
        self.owner.0
    }
}

impl StrictOptions for CompileOptions {
    fn responds_to(&self, selector: &'static str) -> bool {
        // SAFETY: CompileOptions owns a live NSObject and the selector
        // argument to respondsToSelector: is an interned SEL.
        unsafe {
            let call: unsafe extern "C" fn(Id, Sel, Sel) -> ObjcBool =
                std::mem::transmute(objc_msgSend as *const ());
            call(self.raw(), sel("respondsToSelector:"), sel(selector)) as u8 != 0
        }
    }

    fn set(&mut self, setter: &'static str, value: isize) {
        // SAFETY: the selector was checked before use. Each supported
        // property setter has a void return and an NSInteger argument.
        unsafe {
            let call: unsafe extern "C" fn(Id, Sel, isize) =
                std::mem::transmute(objc_msgSend as *const ());
            call(self.raw(), sel(setter), value);
        }
    }

    fn get(&self, getter: &'static str) -> isize {
        // SAFETY: the selector was checked before use. Each supported
        // property getter returns NSInteger.
        unsafe {
            let call: unsafe extern "C" fn(Id, Sel) -> isize =
                std::mem::transmute(objc_msgSend as *const ());
            call(self.raw(), sel(getter))
        }
    }
}

impl MetalDevice {
    /// Compile MSL with `MTLMathModeSafe` and precise F32 math functions.
    ///
    /// Both modern compile-options properties must be available and report
    /// the requested values. This call uses a fresh options object.
    /// The ordinary `compile` entry remains available with its defaults.
    ///
    /// This configures the compiler. Ordered arithmetic still requires an
    /// appropriate algorithm and explicit contraction controls in the shader.
    /// Device-specific floating-point behavior, including subnormal flushing,
    /// remains possible.
    ///
    /// # Errors
    ///
    /// Reports unavailable options, a rejected setting, or the Metal
    /// compiler's original shader diagnostic.
    pub fn compile_safe_precise(
        &self,
        source: &str,
    ) -> Result<MetalLibrary, SafePreciseCompileError> {
        compile_safe_precise(CompileOptions::new(), |options| {
            self.compile_with_options(source, options.raw())
        })
    }
}

//! Select target-specific providers at the native C ABI composition boundary.

#[cfg(target_arch = "aarch64")]
use gc_native_abi_aarch64 as selected_abi;
#[cfg(all(target_arch = "x86_64", not(windows)))]
use gc_native_abi_x86_64_sysv as selected_abi;
#[cfg(all(target_arch = "x86_64", windows))]
use gc_native_abi_x86_64_win64 as selected_abi;

#[cfg(target_os = "linux")]
pub(crate) use gc_native_os_linux::HostStackBounds;
#[cfg(target_os = "macos")]
pub(crate) use gc_native_os_macos::HostStackBounds;
#[cfg(target_os = "windows")]
pub(crate) use gc_native_os_windows::HostStackBounds;

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
compile_error!("gc-core-capi has no native GC adapter for this CPU architecture");
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("gc-core-capi has no stack-bounds provider for this operating system");

pub(crate) use selected_abi::{anchor_trampoline, spill_and_sp, FRAME_DECODER, SPILL_SLOTS};

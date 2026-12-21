// Generated from required_capabilities.json. Do not edit.
// Package: rust/ingotg1-render
// Declared capabilities:
//   - fs:write:*
//   - fs:list:*
//   - env:read:*
//   - stdout:write:*
//   - proc:signal:*

#![deny(unsafe_code)]

/// Package capability authority token.
///
/// Exposes only the capabilities explicitly authorized in required_capabilities.json.
#[derive(Debug)]
pub struct PackageCapabilities {
    pub(crate) cap_fs_write_0: FsWriteAllCap,
    pub(crate) cap_fs_list_1: FsListAllCap,
    pub(crate) cap_env_read_2: EnvReadAllCap,
    pub(crate) cap_stdout_write_3: StdoutWriteAllCap,
    pub(crate) cap_proc_signal_4: ProcSignalAllCap,
}

/// Authority witness for `fs:write:*`.
#[derive(Debug, Clone, Copy)]
pub struct FsWriteAllCap;

/// Authority witness for `fs:list:*`.
#[derive(Debug, Clone, Copy)]
pub struct FsListAllCap;

/// Authority witness for `env:read:*`.
#[derive(Debug, Clone, Copy)]
pub struct EnvReadAllCap;

/// Authority witness for `stdout:write:*`.
#[derive(Debug, Clone, Copy)]
pub struct StdoutWriteAllCap;

/// Authority witness for `proc:signal:*`.
#[derive(Debug, Clone, Copy)]
pub struct ProcSignalAllCap;


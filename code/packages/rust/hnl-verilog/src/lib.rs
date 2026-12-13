//! Skeleton for the test-first commit: the public API of `hnl-verilog`, with
//! a writer that refuses everything. The tests in `tests/` fail against it,
//! and the next commit (the implementation) makes them pass.

#![forbid(unsafe_code)]

mod error;
mod options;

pub use error::VerilogError;
pub use options::{WriteOptions, MAX_BYTES_CEILING, MAX_BYTES_DEFAULT};

use hnl_flat::FlatNetlist;

/// Write `net` as Verilog with the default options (skeleton: always fails).
pub fn write_verilog(net: &FlatNetlist) -> Result<String, VerilogError> {
    write_verilog_with(net, &WriteOptions::default())
}

/// Write `net` as Verilog under `opts` (skeleton: always fails).
pub fn write_verilog_with(_net: &FlatNetlist, opts: &WriteOptions) -> Result<String, VerilogError> {
    Err(VerilogError::OutputTooLarge { limit: opts.max_bytes })
}

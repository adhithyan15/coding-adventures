//! # The writer (spec section 4) and the design identity
//!
//! `write` is the other half of the one-spelling promise: it emits exactly
//! the grammar the reader accepts, and nothing else.
//!
//! * `write(read(b)) == b` for every accepted `b`;
//! * `read(write(x)) == x` for every valid value `x`.
//!
//! Before emitting a single byte, `write` runs [`FlatNetlist::validate`] at
//! the **hard ceilings**, so a value that violates an invariant is refused
//! rather than written. Every written file is therefore readable by a reader
//! configured at the ceilings. The one limit that cannot be checked from the
//! value alone is the file size: it is checked while emitting, line by line,
//! so a value near the count ceilings cannot make the writer build a
//! gigabyte buffer before failing.
//!
//! ## Identity
//!
//! A netlist value has exactly one valid file, so `sha256(file)` names the
//! design. [`identity`] returns it as `hnlf-sha256:<lowercase hex>`, the form
//! that proofs and fabrication receipts cite.

use crate::error::{ErrorKind, HnlfError};
use crate::model::{FlatNetlist, Limits};
use crate::read::read;
use coding_adventures_sha256::sha256_hex;

/// Append the decimal spelling of `v` (no sign, no leading zeros).
fn push_int(out: &mut Vec<u8>, v: u64) {
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    let mut v = v;
    loop {
        i -= 1;
        digits[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[i..]);
}

fn push_tok(out: &mut Vec<u8>, tok: &[u8]) {
    out.push(b' ');
    out.extend_from_slice(tok);
}

fn push_id(out: &mut Vec<u8>, v: u32) {
    out.push(b' ');
    push_int(out, u64::from(v));
}

/// Check the output has not outgrown `max_bytes`; called after every line.
fn check_size(out: &[u8], max: u64, line: usize) -> Result<(), HnlfError> {
    if out.len() as u64 > max {
        Err(HnlfError::bare(ErrorKind::InputTooLarge, line, out.len()))
    } else {
        Ok(())
    }
}

/// Validate `net` at the hard ceilings, then emit its canonical bytes.
///
/// ```
/// use hnl_flat::{write, FlatNetlist};
/// let bytes = write(&FlatNetlist {
///     top: "empty".into(),
///     ..FlatNetlist::default()
/// }).unwrap();
/// assert_eq!(bytes, b"hnlf 1 empty 0 0 0 0 0 0 0\nend\n");
/// ```
pub fn write(net: &FlatNetlist) -> Result<Vec<u8>, HnlfError> {
    net.validate()?;
    let max = Limits::CEILING.max_bytes;
    let mut out: Vec<u8> = Vec::new();

    // Header: hnlf 1 <top> PI IB PO OB F C N
    out.extend_from_slice(b"hnlf 1");
    push_tok(&mut out, net.top.as_bytes());
    for v in [
        net.inputs.len() as u64,
        net.input_bits(),
        net.outputs.len() as u64,
        net.output_bits(),
        net.flops.len() as u64,
        net.cells.len() as u64,
        net.symbols.len() as u64,
    ] {
        out.push(b' ');
        push_int(&mut out, v);
    }
    out.push(b'\n');

    // The size is checked after each section's lines. A line is at most
    // about 65,536 ids * 8 bytes = 512 KiB, so overshooting `max` by one
    // line is bounded.
    let mut line = 1usize;
    for p in &net.inputs {
        out.extend_from_slice(b"i");
        push_tok(&mut out, p.name.as_bytes());
        out.push(b' ');
        push_int(&mut out, u64::from(p.width));
        out.push(b'\n');
        line += 1;
        check_size(&out, max, line)?;
    }
    for p in &net.outputs {
        out.extend_from_slice(b"o");
        push_tok(&mut out, p.name.as_bytes());
        out.push(b' ');
        push_int(&mut out, p.bits.len() as u64);
        for &id in &p.bits {
            push_id(&mut out, id);
        }
        out.push(b'\n');
        line += 1;
        check_size(&out, max, line)?;
    }
    for fl in &net.flops {
        out.extend_from_slice(b"f");
        push_tok(&mut out, fl.kind.name().as_bytes());
        push_id(&mut out, fl.d);
        push_id(&mut out, fl.clk);
        for id in [fl.r, fl.s].into_iter().flatten() {
            push_id(&mut out, id);
        }
        out.push(b'\n');
        line += 1;
        check_size(&out, max, line)?;
    }
    for cell in &net.cells {
        out.extend_from_slice(b"c");
        push_tok(&mut out, cell.kind.name().as_bytes());
        for &id in &cell.ins {
            push_id(&mut out, id);
        }
        out.push(b'\n');
        line += 1;
        check_size(&out, max, line)?;
    }
    for sym in &net.symbols {
        out.extend_from_slice(b"n");
        push_id(&mut out, sym.id);
        push_tok(&mut out, sym.name.as_bytes());
        out.push(b' ');
        push_int(&mut out, u64::from(sym.bit));
        out.push(b'\n');
        line += 1;
        check_size(&out, max, line)?;
    }
    out.extend_from_slice(b"end\n");
    check_size(&out, max, line + 1)?;
    Ok(out)
}

/// The design identity of `bytes`: `hnlf-sha256:` and the lowercase hex
/// SHA-256 of the file. Call it on bytes you have `read` (or just
/// `write`-ten); the identity of a non-HNLF file is meaningless.
///
/// ```
/// let id = hnl_flat::identity(b"abc");
/// assert_eq!(
///     id,
///     "hnlf-sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
/// );
/// ```
pub fn identity(bytes: &[u8]) -> String {
    format!("hnlf-sha256:{}", sha256_hex(bytes))
}

/// Validate `bytes` and name exactly those bytes: returns the netlist and
/// its [`identity`] in one call.
///
/// ## Why this exists
///
/// A proof or a fabrication receipt cites `hnlf-sha256:<hex>`, and that
/// citation is only worth something if the hash covers the very bytes that
/// were validated. With two separate calls, `read(&b)` then `identity(&c)`,
/// a consumer can hash a different buffer than it parsed (a re-read of a
/// file that changed, a buffer reused for something else). A time-of-check
/// to time-of-use gap like that lets a design pass validation and be cited
/// under another design's name. Here the one `bytes` slice is read and
/// hashed in the same function, so the pair cannot disagree.
///
/// Nothing is hashed when `read` fails: an invalid file has no identity.
/// Because the format has one spelling, the identity is also the identity
/// of `write(&net)`.
///
/// ```
/// use hnl_flat::{read_with_identity, Limits};
/// let bytes = b"hnlf 1 t 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc NOT 2\nend\n";
/// let (net, id) = read_with_identity(bytes, &Limits::default()).unwrap();
/// assert_eq!(net.cells.len(), 1);
/// assert_eq!(id, hnl_flat::identity(bytes));
/// ```
pub fn read_with_identity(
    bytes: &[u8],
    limits: &Limits,
) -> Result<(FlatNetlist, String), HnlfError> {
    let net = read(bytes, limits)?;
    Ok((net, identity(bytes)))
}

//! What every `FlashRegion` must do (RAD02 6.1), as one function that the fake
//! passes and a chip adapter has to pass on its own hardware. It erases the
//! region. It cannot check behaviour under power cuts (RAD02 6.2): that has to
//! come from the chip's documentation and bench tests.

use mono_clock::{Ticks, Wait};

use crate::flash::{FlashError, FlashRegion};

/// Runs the checks; `Err` names the first that failed. `expired` is a deadline
/// already in the past for the adapter's clock.
pub fn check<F: FlashRegion>(flash: &mut F, expired: Ticks) -> Result<(), &'static str> {
    let w = Wait::NoWait;
    let g = flash.geometry();
    let unit = usize::from(g.program_bytes);
    let size = g.block_bytes.saturating_mul(u32::from(g.blocks));
    if unit == 0 || unit > 256 || g.blocks < 2 || (g.erased != 0xFF && g.erased != 0) {
        return Err("geometry");
    }
    let expect = |ok: bool, what| if ok { Ok(()) } else { Err(what) };
    for block in 0..2 {
        expect(flash.erase(block, w).is_ok(), "erase")?;
    }
    expect(flash.sync(w).is_ok(), "sync")?;
    expect(
        flash.blank_check(0, 2 * g.block_bytes, w) == Ok(true),
        "blank after erase",
    )?;
    let data = [0x5A; 256];
    let data = &data[..unit];
    expect(flash.program(0, data, w).is_ok(), "program")?;
    expect(flash.sync(w).is_ok(), "sync")?;
    let mut back = [0; 256];
    expect(
        flash.read(0, &mut back[..unit], w).is_ok() && back[..unit] == *data,
        "read back",
    )?;
    expect(
        flash.blank_check(0, g.block_bytes, w) == Ok(false),
        "blank after program",
    )?;
    expect(
        flash.blank_check(g.block_bytes, g.block_bytes, w) == Ok(true),
        "other block",
    )?;
    expect(
        flash.read(size, &mut back[..1], w) == Err(FlashError::OutOfRange),
        "read past end",
    )?;
    expect(
        flash.program(size, data, w) == Err(FlashError::OutOfRange),
        "program past end",
    )?;
    expect(
        flash.blank_check(u32::MAX, 2, w) == Err(FlashError::OutOfRange),
        "range overflow",
    )?;
    expect(
        flash.erase(g.blocks, w) == Err(FlashError::OutOfRange),
        "erase past end",
    )?;
    if unit > 1 {
        expect(
            flash.program(1, data, w) == Err(FlashError::Unaligned),
            "unaligned offset",
        )?;
        expect(
            flash.program(0, &data[..1], w) == Err(FlashError::Unaligned),
            "unaligned length",
        )?;
    }
    let late = Wait::Until(expired);
    expect(
        flash.erase(0, late) == Err(FlashError::Timeout),
        "expired wait",
    )?;
    expect(
        flash.read(0, &mut back[..unit], w).is_ok() && back[..unit] == *data,
        "an expired wait touched the medium",
    )?;
    expect(
        flash.erase(0, w).is_ok() && flash.sync(w).is_ok(),
        "erase again",
    )?;
    expect(
        flash.blank_check(0, g.block_bytes, w) == Ok(true),
        "blank at the end",
    )
}

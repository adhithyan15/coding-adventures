//! Pure arithmetic, FNV-1a checksums, and hardened binary reader/writer helpers
//! for `window-cadence-input`.
//!
//! Every floating-point helper uses direct IEEE-754 arithmetic (`+`, `-`, `*`,
//! `/`, bit masking) with **zero** `std` `libm` calls (`sqrt`, `round`, `powf`,
//! etc.) so behavior is bit-identical across architectures and toolchains.

use crate::{CadenceInputError, MAX_DEADZONE, MAX_POINTER_COORD};

/// FNV-1a 64-bit offset basis (`0xcbf29ce484222325`).
pub(crate) const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a 64-bit prime (`0x0100000001b3`).
pub(crate) const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Canonicalize IEEE-754 `-0.0` to `+0.0`.
#[inline]
pub(crate) fn canon_zero(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// Bit-exact IEEE-754 absolute value without calling `libm`.
#[inline]
pub(crate) fn abs_f64(v: f64) -> f64 {
    f64::from_bits(v.to_bits() & 0x7FFF_FFFF_FFFF_FFFF)
}

/// Reject `NaN` and `±Inf`, canonicalizing `-0.0` to `+0.0`.
#[inline]
pub(crate) fn check_finite(v: f64) -> Result<f64, CadenceInputError> {
    if !v.is_finite() {
        return Err(CadenceInputError::NonFiniteInput);
    }
    Ok(canon_zero(v))
}

/// Reject `NaN`, `±Inf`, or values outside `[min_v, max_v]`.
#[inline]
pub(crate) fn check_range(v: f64, min_v: f64, max_v: f64) -> Result<f64, CadenceInputError> {
    let clean = check_finite(v)?;
    if clean < min_v || clean > max_v {
        return Err(CadenceInputError::ValueOutOfBounds);
    }
    Ok(clean)
}

/// Validate a deadzone scalar in `[0.0, MAX_DEADZONE]`.
#[inline]
pub(crate) fn check_deadzone_scalar(v: f64) -> Result<f64, CadenceInputError> {
    if !v.is_finite() {
        return Err(CadenceInputError::NonFiniteInput);
    }
    let clean = canon_zero(v);
    if !(0.0..=MAX_DEADZONE).contains(&clean) {
        return Err(CadenceInputError::InvalidDeadzone);
    }
    Ok(clean)
}

/// Validate a sensitivity curve factor in `[0.0, 1.0]`.
#[inline]
pub(crate) fn check_curve_scalar(v: f64) -> Result<f64, CadenceInputError> {
    if !v.is_finite() {
        return Err(CadenceInputError::NonFiniteInput);
    }
    let clean = canon_zero(v);
    if !(0.0..=1.0).contains(&clean) {
        return Err(CadenceInputError::InvalidDeadzone);
    }
    Ok(clean)
}

/// Validate a pointer coordinate or delta against `[-MAX_POINTER_COORD, MAX_POINTER_COORD]`.
#[inline]
pub(crate) fn check_pointer_scalar(v: f64) -> Result<f64, CadenceInputError> {
    check_range(v, -MAX_POINTER_COORD, MAX_POINTER_COORD)
}

/// Pure IEEE-754 square root using power-of-four scaling and Newton-Raphson
/// iteration with zero `libm` dependency and zero panic paths.
///
/// # Preconditions
/// Rejects negative or non-finite values with `Err(...)`.
pub(crate) fn pure_sqrt_f64(x: f64) -> Result<f64, CadenceInputError> {
    let clean = check_finite(x)?;
    if clean < 0.0 {
        return Err(CadenceInputError::ValueOutOfBounds);
    }
    if clean == 0.0 {
        return Ok(0.0);
    }

    let mut scaled = clean;
    let mut result_scale = 1.0;
    while scaled < 0.25 {
        scaled *= 4.0;
        result_scale *= 0.5;
    }
    while scaled >= 4.0 {
        scaled *= 0.25;
        result_scale *= 2.0;
    }

    let mut guess = if scaled >= 1.0 { scaled } else { 1.0 };
    for _ in 0..60 {
        let next = (guess + scaled / guess) * 0.5;
        if abs_f64(next - guess) <= 1e-15 * guess + 1e-300 {
            return Ok(canon_zero(next * result_scale));
        }
        guess = next;
    }
    Ok(canon_zero(guess * result_scale))
}

/// Quantize a normalized unit axis `v in [-1.0, 1.0]` to symmetric `i16`
/// in `-32767..=32767` (never `i16::MIN`) with zero `libm` calls.
#[inline]
pub(crate) fn quantize_unit_to_i16(v: f64) -> Result<i16, CadenceInputError> {
    let clean = check_range(v, -1.0, 1.0)?;
    let scaled = clean * 32767.0;
    let rounded = if scaled >= 0.0 {
        (scaled + 0.5) as i32
    } else {
        (scaled - 0.5) as i32
    };
    Ok(rounded.clamp(-32767, 32767) as i16)
}

/// Quantize a pointer position or delta into symmetric `i16` (`-32767..=32767`)
/// using `scale` (`> 0.0`), clamping saturated values cleanly without `libm`.
#[inline]
pub(crate) fn quantize_pointer_to_i16(v: f64, scale: f64) -> Result<i16, CadenceInputError> {
    let clean = check_pointer_scalar(v)?;
    let norm = (clean / scale).clamp(-1.0, 1.0);
    quantize_unit_to_i16(norm)
}

/// Update an FNV-1a 64-bit hash accumulator with a slice of bytes.
#[inline]
pub(crate) fn fnv1a_mix_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Update an FNV-1a 64-bit hash accumulator with a little-endian `u16`.
#[inline]
pub(crate) fn fnv1a_mix_u16(hash: u64, v: u16) -> u64 {
    fnv1a_mix_bytes(hash, &v.to_le_bytes())
}

/// Update an FNV-1a 64-bit hash accumulator with a little-endian `u32`.
#[inline]
pub(crate) fn fnv1a_mix_u32(hash: u64, v: u32) -> u64 {
    fnv1a_mix_bytes(hash, &v.to_le_bytes())
}

/// Update an FNV-1a 64-bit hash accumulator with a little-endian `u64`.
#[inline]
pub(crate) fn fnv1a_mix_u64(hash: u64, v: u64) -> u64 {
    fnv1a_mix_bytes(hash, &v.to_le_bytes())
}

/// Update an FNV-1a 64-bit hash accumulator with a little-endian `i16`.
#[inline]
pub(crate) fn fnv1a_mix_i16(hash: u64, v: i16) -> u64 {
    fnv1a_mix_bytes(hash, &v.to_le_bytes())
}

/// Update an FNV-1a 64-bit hash accumulator with a canonicalized `f64`.
#[inline]
pub(crate) fn fnv1a_mix_f64(hash: u64, v: f64) -> Result<u64, CadenceInputError> {
    let clean = check_finite(v)?;
    Ok(fnv1a_mix_bytes(hash, &clean.to_bits().to_le_bytes()))
}

/// Bounds-checked cursor writing into a caller-supplied `&mut [u8]`.
pub(crate) struct ByteWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> ByteWriter<'a> {
    #[inline]
    pub(crate) fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    #[inline]
    pub(crate) fn write_bytes(&mut self, src: &[u8]) -> Result<(), CadenceInputError> {
        let end = self
            .pos
            .checked_add(src.len())
            .ok_or(CadenceInputError::BufferTooSmall)?;
        let dst = self
            .buf
            .get_mut(self.pos..end)
            .ok_or(CadenceInputError::BufferTooSmall)?;
        dst.copy_from_slice(src);
        self.pos = end;
        Ok(())
    }

    #[inline]
    pub(crate) fn write_u16(&mut self, v: u16) -> Result<(), CadenceInputError> {
        self.write_bytes(&v.to_le_bytes())
    }

    #[inline]
    pub(crate) fn write_u32(&mut self, v: u32) -> Result<(), CadenceInputError> {
        self.write_bytes(&v.to_le_bytes())
    }

    #[inline]
    pub(crate) fn write_u64(&mut self, v: u64) -> Result<(), CadenceInputError> {
        self.write_bytes(&v.to_le_bytes())
    }

    #[inline]
    pub(crate) fn write_i16(&mut self, v: i16) -> Result<(), CadenceInputError> {
        self.write_bytes(&v.to_le_bytes())
    }

    #[inline]
    pub(crate) fn write_f64(&mut self, v: f64) -> Result<(), CadenceInputError> {
        let clean = check_finite(v)?;
        self.write_u64(clean.to_bits())
    }
}

/// Bounds-checked cursor reading from an untrusted `&[u8]`.
pub(crate) struct ByteReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    #[inline]
    pub(crate) fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    #[inline]
    pub(crate) fn read_slice(&mut self, count: usize) -> Result<&'a [u8], CadenceInputError> {
        let end = self
            .pos
            .checked_add(count)
            .ok_or(CadenceInputError::StreamCorrupt)?;
        let slice = self
            .buf
            .get(self.pos..end)
            .ok_or(CadenceInputError::StreamCorrupt)?;
        self.pos = end;
        Ok(slice)
    }

    #[inline]
    pub(crate) fn read_u8(&mut self) -> Result<u8, CadenceInputError> {
        let s = self.read_slice(1)?;
        s.first().copied().ok_or(CadenceInputError::StreamCorrupt)
    }

    #[inline]
    pub(crate) fn read_u16(&mut self) -> Result<u16, CadenceInputError> {
        let s = self.read_slice(2)?;
        let (chunks, rem) = s.as_chunks::<2>();
        if !rem.is_empty() {
            return Err(CadenceInputError::StreamCorrupt);
        }
        let arr = chunks
            .first()
            .copied()
            .ok_or(CadenceInputError::StreamCorrupt)?;
        Ok(u16::from_le_bytes(arr))
    }

    #[inline]
    pub(crate) fn read_u32(&mut self) -> Result<u32, CadenceInputError> {
        let s = self.read_slice(4)?;
        let (chunks, rem) = s.as_chunks::<4>();
        if !rem.is_empty() {
            return Err(CadenceInputError::StreamCorrupt);
        }
        let arr = chunks
            .first()
            .copied()
            .ok_or(CadenceInputError::StreamCorrupt)?;
        Ok(u32::from_le_bytes(arr))
    }

    #[inline]
    pub(crate) fn read_u64(&mut self) -> Result<u64, CadenceInputError> {
        let s = self.read_slice(8)?;
        let (chunks, rem) = s.as_chunks::<8>();
        if !rem.is_empty() {
            return Err(CadenceInputError::StreamCorrupt);
        }
        let arr = chunks
            .first()
            .copied()
            .ok_or(CadenceInputError::StreamCorrupt)?;
        Ok(u64::from_le_bytes(arr))
    }

    #[inline]
    pub(crate) fn read_f64(&mut self) -> Result<f64, CadenceInputError> {
        let bits = self.read_u64()?;
        let val = f64::from_bits(bits);
        check_finite(val).map_err(|_| CadenceInputError::StreamCorrupt)
    }
}

//! Lossless FLAC subset parser and encoder (**AUD06**).
//!
//! Pure Rust implementation with zero `unsafe`, zero regex, zero recursion,
//! bounded work/loop counters, checked `i64` predictor arithmetic, CRC-8 frame
//! header verification, CRC-16 frame footer verification, and `STREAMINFO` MD5
//! computation/verification.
//!
//! Supported subset features:
//! - `fLaC` stream marker + `STREAMINFO` + bounded metadata block traversal
//! - Frame headers with fixed/variable blocking, UTF-8 coded frame/sample
//!   numbers, standard/header-embedded block sizes & sample rates, CRC-8 check
//! - Channel assignments: independent (`1..=8` channels), `LEFT_SIDE`,
//!   `RIGHT_SIDE`, `MID_SIDE`
//! - Subframes: `CONSTANT`, `VERBATIM`, `FIXED` (`0..=4`), `LPC` (`1..=32`)
//! - Residual coding: `RICE` (4-bit param) and `RICE2` (5-bit param) with
//!   `partition_order <= 15` and unencoded escape blocks.

use crate::error::{
    charge_work, validate_channel_count, validate_sample_rate, ContainerError, MAX_CHUNKS,
    MAX_FLAC_BLOCK_SIZE, MAX_FRAMES,
};
use crate::warrant_ops::{
    validate_chunk_budget, validate_container_bytes, validate_flac_block_bounds,
    validate_flac_rice_partition,
};
use crate::AudioSamples;

const FLAC_MAGIC: [u8; 4] = *b"fLaC";
const MAX_FLAC_CHANNELS: usize = 8;
const MAX_RICE_QUOTIENT: u32 = 1 << 20;

const fn build_crc8_table() -> [u8; 256] {
    let mut table = [0u8; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u8;
        let mut b = 0usize;
        while b < 8 {
            crc = if (crc & 0x80) != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
            b += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const fn build_crc16_table() -> [u16; 256] {
    let mut table = [0u16; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = (i as u16) << 8;
        let mut b = 0usize;
        while b < 8 {
            crc = if (crc & 0x8000) != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
            b += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC8_TABLE: [u8; 256] = build_crc8_table();
const CRC16_TABLE: [u16; 256] = build_crc16_table();

/// Compute FLAC CRC-8 (polynomial `0x07`, MSB-first, init `0`).
pub fn flac_crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &byte in data {
        crc = CRC8_TABLE[usize::from(crc ^ byte)];
    }
    crc
}

/// Compute FLAC CRC-16 (polynomial `0x8005`, MSB-first, init `0`).
pub fn flac_crc16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in data {
        let idx = ((crc >> 8) as u8) ^ byte;
        crc = (crc << 8) ^ CRC16_TABLE[usize::from(idx)];
    }
    crc
}

/// Pure-Rust streaming RFC 1321 MD5 hasher for FLAC `STREAMINFO` audio checksums.
struct Md5Hasher {
    state: [u32; 4],
    count: u64,
    buffer: [u8; 64],
    buf_len: usize,
}

impl Md5Hasher {
    fn new() -> Self {
        Self {
            state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            count: 0,
            buffer: [0u8; 64],
            buf_len: 0,
        }
    }

    fn update(&mut self, input: &[u8]) {
        self.count = self.count.wrapping_add(input.len() as u64);
        let mut idx = 0usize;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(input.len());
            self.buffer[self.buf_len..self.buf_len + take].copy_from_slice(&input[..take]);
            self.buf_len += take;
            idx += take;
            if self.buf_len == 64 {
                let block = self.buffer;
                self.transform(&block);
                self.buf_len = 0;
            }
        }
        while idx + 64 <= input.len() {
            let mut block = [0u8; 64];
            block.copy_from_slice(&input[idx..idx + 64]);
            self.transform(&block);
            idx += 64;
        }
        if idx < input.len() {
            let rem = input.len() - idx;
            self.buffer[..rem].copy_from_slice(&input[idx..]);
            self.buf_len = rem;
        }
    }

    fn finalize(mut self) -> [u8; 16] {
        let bit_len = self.count.wrapping_mul(8);
        self.update(&[0x80]);
        let pad_len = if self.buf_len <= 56 {
            56 - self.buf_len
        } else {
            120 - self.buf_len
        };
        let zeros = [0u8; 64];
        let mut left = pad_len;
        while left > 0 {
            let chunk = left.min(64);
            self.update(&zeros[..chunk]);
            left -= chunk;
        }
        self.update(&bit_len.to_le_bytes());
        let mut out = [0u8; 16];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        out
    }

    fn transform(&mut self, block: &[u8; 64]) {
        const S: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
            5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
            4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        const K: [u32; 64] = [
            0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
            0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
            0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
            0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
            0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
            0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
            0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
            0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
        ];
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        let [mut a, mut b, mut c, mut d] = self.state;
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
    }
}

fn compute_pcm_md5(channels: &[Vec<i32>], frame_count: usize, bps: u8) -> [u8; 16] {
    let mut hasher = Md5Hasher::new();
    let byte_width = usize::from(bps).div_ceil(8);
    let mut buf = [0u8; 4];
    for f in 0..frame_count {
        for ch in channels {
            let le = ch[f].to_le_bytes();
            buf[..byte_width].copy_from_slice(&le[..byte_width]);
            hasher.update(&buf[..byte_width]);
        }
    }
    hasher.finalize()
}

/// Pure-Rust MSB-first bounded bitstream reader (**CWE-125 / CWE-835**).
pub struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_pos: u8,
}

impl<'a> BitReader<'a> {
    /// Create a [`BitReader`] over `data` positioned at bit 0.
    pub const fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_pos: 0,
        }
    }

    /// Current byte cursor (only meaningful when byte-aligned).
    pub const fn byte_pos(&self) -> usize {
        self.byte_pos
    }

    /// Remaining bits available in `data`.
    pub fn remaining_bits(&self) -> usize {
        let total = self.data.len().saturating_mul(8);
        let used = self.byte_pos.saturating_mul(8) + usize::from(self.bit_pos);
        total.saturating_sub(used)
    }

    /// Read one bit (`0` or `1`).
    #[inline]
    pub fn read_bit(&mut self) -> Result<u8, ContainerError> {
        let b = *self.data.get(self.byte_pos).ok_or(ContainerError::TruncatedInput {
            context: "FLAC bitstream",
            needed: self.byte_pos + 1,
            available: self.data.len(),
        })?;
        let shift = 7 - self.bit_pos;
        let bit = (b >> shift) & 1;
        self.bit_pos += 1;
        if self.bit_pos == 8 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
        Ok(bit)
    }

    /// Read `n` unsigned bits (`0..=56`, MSB-first).
    pub fn read_bits(&mut self, n: u32) -> Result<u64, ContainerError> {
        if n > 56 {
            return Err(ContainerError::InvalidParameter {
                field: "bit_count",
                reason: format!("read_bits width {n} > 56"),
            });
        }
        if n == 0 {
            return Ok(0);
        }
        let mut remaining = n;
        let mut acc = 0u64;
        while remaining > 0 {
            let b = *self.data.get(self.byte_pos).ok_or(ContainerError::TruncatedInput {
                context: "FLAC bitstream",
                needed: self.byte_pos + 1,
                available: self.data.len(),
            })?;
            let avail_in_byte = u32::from(8 - self.bit_pos);
            let take = remaining.min(avail_in_byte);
            let shift_right = avail_in_byte - take;
            let mask = (1u32 << take) - 1;
            let bits = (u32::from(b) >> shift_right) & mask;
            acc = (acc << take) | u64::from(bits);
            self.bit_pos += take as u8;
            if self.bit_pos == 8 {
                self.bit_pos = 0;
                self.byte_pos += 1;
            }
            remaining -= take;
        }
        Ok(acc)
    }

    /// Read `n` two's-complement signed bits (`1..=33`).
    pub fn read_signed_bits(&mut self, n: u32) -> Result<i64, ContainerError> {
        if n == 0 || n > 33 {
            return Err(ContainerError::InvalidParameter {
                field: "signed_bit_count",
                reason: format!("read_signed_bits width {n} out of [1, 33]"),
            });
        }
        let raw = self.read_bits(n)?;
        let sign_bit = 1u64 << (n - 1);
        if (raw & sign_bit) != 0 {
            let ext_mask = !((1u64 << n) - 1);
            Ok((raw | ext_mask) as i64)
        } else {
            Ok(raw as i64)
        }
    }

    /// Read one aligned byte; returns error if not byte-aligned.
    pub fn read_aligned_u8(&mut self) -> Result<u8, ContainerError> {
        if self.bit_pos != 0 {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC frame".to_string(),
                reason: "unaligned byte read".to_string(),
            });
        }
        let b = *self.data.get(self.byte_pos).ok_or(ContainerError::TruncatedInput {
            context: "FLAC aligned byte",
            needed: self.byte_pos + 1,
            available: self.data.len(),
        })?;
        self.byte_pos += 1;
        Ok(b)
    }

    /// Count unary leading `0` bits before a `1` stop bit, capped at `max_zeros` (**CWE-835**).
    pub fn read_unary_zeros(&mut self, max_zeros: u32) -> Result<u32, ContainerError> {
        let mut count = 0u32;
        while self.bit_pos != 0 {
            if self.read_bit()? == 1 {
                return Ok(count);
            }
            count += 1;
            if count > max_zeros {
                return Err(ContainerError::LimitExceeded {
                    limit: "MAX_RICE_QUOTIENT",
                    actual: u64::from(count),
                    max: u64::from(max_zeros),
                });
            }
        }
        loop {
            let b = *self.data.get(self.byte_pos).ok_or(ContainerError::TruncatedInput {
                context: "FLAC bitstream",
                needed: self.byte_pos + 1,
                available: self.data.len(),
            })?;
            if b == 0 {
                let next_count = count.saturating_add(8);
                if next_count > max_zeros {
                    return Err(ContainerError::LimitExceeded {
                        limit: "MAX_RICE_QUOTIENT",
                        actual: u64::from(max_zeros) + 1,
                        max: u64::from(max_zeros),
                    });
                }
                count = next_count;
                self.byte_pos += 1;
            } else {
                let lz = b.leading_zeros();
                let total = count.saturating_add(lz);
                if total > max_zeros {
                    return Err(ContainerError::LimitExceeded {
                        limit: "MAX_RICE_QUOTIENT",
                        actual: u64::from(total),
                        max: u64::from(max_zeros),
                    });
                }
                let consumed = (lz + 1) as u8;
                if consumed == 8 {
                    self.byte_pos += 1;
                } else {
                    self.bit_pos = consumed;
                }
                return Ok(total);
            }
        }
    }

    /// Align to the next byte boundary, rejecting any non-zero padding bit.
    pub fn align_to_byte_zero_pad(&mut self) -> Result<(), ContainerError> {
        if self.bit_pos == 0 {
            return Ok(());
        }
        let rem = u32::from(8 - self.bit_pos);
        let pad = self.read_bits(rem)?;
        if pad != 0 {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC frame".to_string(),
                reason: format!("non-zero frame padding bits 0x{pad:x}"),
            });
        }
        Ok(())
    }
}

/// Pure-Rust MSB-first bitstream writer.
pub struct BitWriter {
    buf: Vec<u8>,
    acc: u8,
    bit_pos: u8,
}

impl BitWriter {
    /// Create an empty [`BitWriter`].
    pub fn new() -> Self {
        Self {
            buf: Vec::new(),
            acc: 0,
            bit_pos: 0,
        }
    }

    /// Write `n` bits (`0..=56`, MSB-first) from `val`.
    pub fn write_bits(&mut self, val: u64, n: u32) -> Result<(), ContainerError> {
        if n > 56 {
            return Err(ContainerError::InvalidParameter {
                field: "bit_count",
                reason: format!("write_bits width {n} > 56"),
            });
        }
        if n == 0 {
            return Ok(());
        }
        let mut remaining = n;
        while remaining > 0 {
            let space = u32::from(8 - self.bit_pos);
            let take = remaining.min(space);
            let shift = remaining - take;
            let mask = (1u64 << take) - 1;
            let chunk = ((val >> shift) & mask) as u8;
            self.acc |= chunk << (space - take);
            self.bit_pos += take as u8;
            if self.bit_pos == 8 {
                self.buf.push(self.acc);
                self.acc = 0;
                self.bit_pos = 0;
            }
            remaining -= take;
        }
        Ok(())
    }

    /// Write `n` two's-complement signed bits (`1..=33`).
    pub fn write_signed_bits(&mut self, val: i64, n: u32) -> Result<(), ContainerError> {
        if n == 0 || n > 33 {
            return Err(ContainerError::InvalidParameter {
                field: "signed_bit_count",
                reason: format!("write_signed_bits width {n} out of [1, 33]"),
            });
        }
        let mask = (1u64 << n) - 1;
        self.write_bits((val as u64) & mask, n)
    }

    /// Write a Rice unary quotient (`zeros` zero bits followed by a `1` bit).
    pub fn write_unary_zeros(&mut self, zeros: u32) -> Result<(), ContainerError> {
        let mut left = zeros;
        while left >= 32 {
            self.write_bits(0, 32)?;
            left -= 32;
        }
        if left > 0 {
            self.write_bits(0, left)?;
        }
        self.write_bits(1, 1)
    }

    /// Pad with zero bits to the next byte boundary.
    pub fn align_to_byte(&mut self) {
        if self.bit_pos != 0 {
            self.buf.push(self.acc);
            self.acc = 0;
            self.bit_pos = 0;
        }
    }

    /// Return the accumulated byte buffer (must be byte-aligned).
    pub fn into_bytes(mut self) -> Vec<u8> {
        self.align_to_byte();
        self.buf
    }

    /// Borrow accumulated bytes (valid when byte-aligned).
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }
}

impl Default for BitWriter {
    fn default() -> Self {
        Self::new()
    }
}

/// Decoded FLAC `STREAMINFO` metadata block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamInfo {
    /// Minimum block size in frames (`16..=MAX_FLAC_BLOCK_SIZE`).
    pub min_block_size: u16,
    /// Maximum block size in frames (`min_block_size..=MAX_FLAC_BLOCK_SIZE`).
    pub max_block_size: u16,
    /// Minimum frame size in bytes (`0` if unknown).
    pub min_frame_size: u32,
    /// Maximum frame size in bytes (`0` if unknown).
    pub max_frame_size: u32,
    /// Sample rate in Hertz (`8000..=384000`).
    pub sample_rate_hz: u32,
    /// Audio channels (`1..=8`).
    pub channels: u8,
    /// Bits per sample (`8`, `12`, `16`, `20`, `24`).
    pub bits_per_sample: u8,
    /// Total frames in the stream (`0` if unknown, `<= MAX_FRAMES`).
    pub total_samples: u64,
    /// Unencoded audio MD5 digest (`[0; 16]` if omitted).
    pub md5: [u8; 16],
}

/// Decoded or encodable FLAC subset container.
#[derive(Debug, Clone, PartialEq)]
pub struct FlacFile {
    /// Stream metadata header.
    pub stream_info: StreamInfo,
    /// Planar integer PCM samples (`[channel][frame]`).
    pub samples: AudioSamples,
}

fn parse_streaminfo(payload: &[u8]) -> Result<StreamInfo, ContainerError> {
    if payload.len() != 34 {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "STREAMINFO".to_string(),
            reason: format!("STREAMINFO must be 34 bytes, got {}", payload.len()),
        });
    }
    let min_block_size = u16::from_be_bytes([payload[0], payload[1]]);
    let max_block_size = u16::from_be_bytes([payload[2], payload[3]]);
    if min_block_size < 16 || max_block_size < min_block_size {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "STREAMINFO".to_string(),
            reason: format!(
                "invalid block size bounds min={min_block_size} max={max_block_size}"
            ),
        });
    }
    if usize::from(max_block_size) > MAX_FLAC_BLOCK_SIZE {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FLAC_BLOCK_SIZE",
            actual: u64::from(max_block_size),
            max: MAX_FLAC_BLOCK_SIZE as u64,
        });
    }
    let min_frame_size = u32::from_be_bytes([0, payload[4], payload[5], payload[6]]);
    let max_frame_size = u32::from_be_bytes([0, payload[7], payload[8], payload[9]]);

    let packed = u64::from_be_bytes(payload[10..18].try_into().unwrap());
    let sample_rate_hz = validate_sample_rate(((packed >> 44) & 0xF_FFFF) as u32)?;
    let channels = (((packed >> 41) & 0x7) + 1) as usize;
    let _ = validate_channel_count(channels)?;
    if channels > MAX_FLAC_CHANNELS {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FLAC_CHANNELS",
            actual: channels as u64,
            max: MAX_FLAC_CHANNELS as u64,
        });
    }
    let bps = (((packed >> 36) & 0x1F) + 1) as u8;
    if !matches!(bps, 8 | 12 | 16 | 20 | 24) {
        return Err(ContainerError::UnsupportedFormat {
            detail: format!("unsupported FLAC subset bits_per_sample {bps}"),
        });
    }
    let total_samples = packed & ((1u64 << 36) - 1);
    if total_samples > MAX_FRAMES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FRAMES",
            actual: total_samples,
            max: MAX_FRAMES,
        });
    }
    let md5: [u8; 16] = payload[18..34].try_into().unwrap();

    Ok(StreamInfo {
        min_block_size,
        max_block_size,
        min_frame_size,
        max_frame_size,
        sample_rate_hz,
        channels: channels as u8,
        bits_per_sample: bps,
        total_samples,
        md5,
    })
}

fn read_utf8_u64(r: &mut BitReader<'_>) -> Result<u64, ContainerError> {
    let first = r.read_aligned_u8()?;
    if (first & 0x80) == 0 {
        return Ok(u64::from(first));
    }
    let extra_bytes: usize = if (first & 0xE0) == 0xC0 {
        1
    } else if (first & 0xF0) == 0xE0 {
        2
    } else if (first & 0xF8) == 0xF0 {
        3
    } else if (first & 0xFC) == 0xF8 {
        4
    } else if (first & 0xFE) == 0xFC {
        5
    } else if first == 0xFE {
        6
    } else {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "FLAC frame header".to_string(),
            reason: format!("invalid UTF-8 coded integer lead byte 0x{first:02x}"),
        });
    };

    let mask = if extra_bytes == 6 {
        0x01u8
    } else {
        (1u8 << (6 - extra_bytes)) - 1
    };
    let mut val = u64::from(first & mask);
    for _ in 0..extra_bytes {
        let cont = r.read_aligned_u8()?;
        if (cont & 0xC0) != 0x80 {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC frame header".to_string(),
                reason: format!("invalid UTF-8 continuation byte 0x{cont:02x}"),
            });
        }
        val = (val << 6) | u64::from(cont & 0x3F);
    }
    let min_val: u64 = match extra_bytes {
        1 => 1 << 7,
        2 => 1 << 11,
        3 => 1 << 16,
        4 => 1 << 21,
        5 => 1 << 26,
        6 => 1 << 31,
        _ => unreachable!(),
    };
    if val < min_val {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "FLAC frame header".to_string(),
            reason: format!(
                "overlong UTF-8 coded integer {val} in {} bytes",
                extra_bytes + 1
            ),
        });
    }
    Ok(val)
}

fn write_utf8_u64(out: &mut Vec<u8>, val: u64) -> Result<(), ContainerError> {
    if val < 0x80 {
        out.push(val as u8);
    } else if val < (1 << 11) {
        out.push(0xC0 | ((val >> 6) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else if val < (1 << 16) {
        out.push(0xE0 | ((val >> 12) as u8));
        out.push(0x80 | (((val >> 6) & 0x3F) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else if val < (1 << 21) {
        out.push(0xF0 | ((val >> 18) as u8));
        out.push(0x80 | (((val >> 12) & 0x3F) as u8));
        out.push(0x80 | (((val >> 6) & 0x3F) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else if val < (1 << 26) {
        out.push(0xF8 | ((val >> 24) as u8));
        out.push(0x80 | (((val >> 18) & 0x3F) as u8));
        out.push(0x80 | (((val >> 12) & 0x3F) as u8));
        out.push(0x80 | (((val >> 6) & 0x3F) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else if val < (1 << 31) {
        out.push(0xFC | ((val >> 30) as u8));
        out.push(0x80 | (((val >> 24) & 0x3F) as u8));
        out.push(0x80 | (((val >> 18) & 0x3F) as u8));
        out.push(0x80 | (((val >> 12) & 0x3F) as u8));
        out.push(0x80 | (((val >> 6) & 0x3F) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else if val < (1 << 36) {
        out.push(0xFE);
        out.push(0x80 | (((val >> 30) & 0x3F) as u8));
        out.push(0x80 | (((val >> 24) & 0x3F) as u8));
        out.push(0x80 | (((val >> 18) & 0x3F) as u8));
        out.push(0x80 | (((val >> 12) & 0x3F) as u8));
        out.push(0x80 | (((val >> 6) & 0x3F) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else {
        return Err(ContainerError::LimitExceeded {
            limit: "FLAC_UTF8_U36",
            actual: val,
            max: (1u64 << 36) - 1,
        });
    }
    Ok(())
}

fn decode_residual(
    r: &mut BitReader<'_>,
    block_size: usize,
    predictor_order: usize,
    work: &mut u64,
) -> Result<Vec<i64>, ContainerError> {
    let coding_method = r.read_bits(2)?;
    let param_bits = match coding_method {
        0 => 4u32,
        1 => 5u32,
        _ => {
            return Err(ContainerError::UnsupportedFormat {
                detail: format!("reserved FLAC residual coding method {coding_method}"),
            });
        }
    };
    let escape_param = (1u64 << param_bits) - 1;

    let partition_order = r.read_bits(4)?;
    let part_count = validate_flac_rice_partition(
        block_size as u64,
        predictor_order as u64,
        partition_order,
    )?
    .partitions as usize;

    let samples_per_part = block_size / part_count;
    let total_residuals = block_size - predictor_order;
    let mut residuals = Vec::with_capacity(total_residuals);

    for p in 0..part_count {
        let count = if p == 0 {
            samples_per_part - predictor_order
        } else {
            samples_per_part
        };
        charge_work(work, count as u64 + 1)?;
        let rice_param = r.read_bits(param_bits)?;
        if rice_param == escape_param {
            let unencoded_bps = r.read_bits(5)? as u32;
            for _ in 0..count {
                let v = if unencoded_bps == 0 {
                    0i64
                } else {
                    r.read_signed_bits(unencoded_bps)?
                };
                residuals.push(v);
            }
        } else {
            let k = rice_param as u32;
            for _ in 0..count {
                let q = u64::from(r.read_unary_zeros(MAX_RICE_QUOTIENT)?);
                charge_work(work, q + 1)?;
                let rem = r.read_bits(k)?;
                let folded = q
                    .checked_shl(k)
                    .ok_or(ContainerError::ArithmeticOverflow {
                        context: "FLAC Rice quotient shift",
                    })?
                    | rem;
                let signed = if (folded & 1) == 0 {
                    (folded >> 1) as i64
                } else {
                    -((folded >> 1) as i64) - 1
                };
                residuals.push(signed);
            }
        }
    }
    Ok(residuals)
}

fn check_sample_range(val: i64, bps: u8) -> Result<i64, ContainerError> {
    let min_v = -(1i64 << (bps - 1));
    let max_v = (1i64 << (bps - 1)) - 1;
    if val < min_v || val > max_v {
        return Err(ContainerError::ArithmeticOverflow {
            context: "FLAC reconstructed sample exceeds bits_per_sample",
        });
    }
    Ok(val)
}

fn decode_subframe(
    r: &mut BitReader<'_>,
    block_size: usize,
    channel_bps: u8,
    work: &mut u64,
) -> Result<Vec<i64>, ContainerError> {
    let zero_pad = r.read_bit()?;
    if zero_pad != 0 {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "FLAC subframe".to_string(),
            reason: "subframe header leading padding bit must be 0".to_string(),
        });
    }
    let subframe_type = r.read_bits(6)? as u8;
    let has_wasted = r.read_bit()?;
    let wasted_bits = if has_wasted == 1 {
        let zeros = r.read_unary_zeros(u32::from(channel_bps))?;
        let w = zeros + 1;
        if w >= u32::from(channel_bps) {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC subframe".to_string(),
                reason: "wasted bits >= channel_bps".to_string(),
            });
        }
        w as u8
    } else {
        0u8
    };
    let eff_bps = channel_bps - wasted_bits;
    if eff_bps == 0 || eff_bps > 32 {
        return Err(ContainerError::UnsupportedFormat {
            detail: format!("invalid effective FLAC subframe bit depth {eff_bps}"),
        });
    }

    let mut out = match subframe_type {
        // CONSTANT
        0 => {
            charge_work(work, block_size as u64)?;
            let val = r.read_signed_bits(u32::from(eff_bps))?;
            vec![val; block_size]
        }
        // VERBATIM
        1 => {
            charge_work(work, block_size as u64)?;
            let mut s = Vec::with_capacity(block_size);
            for _ in 0..block_size {
                s.push(r.read_signed_bits(u32::from(eff_bps))?);
            }
            s
        }
        // FIXED (orders 0..=4)
        8..=12 => {
            let order = usize::from(subframe_type - 8);
            let _ = validate_flac_block_bounds(block_size as u64, order as u64)?;
            let mut s = Vec::with_capacity(block_size);
            for _ in 0..order {
                s.push(r.read_signed_bits(u32::from(eff_bps))?);
            }
            let res = decode_residual(r, block_size, order, work)?;
            for &r_val in &res {
                let i = s.len();
                let pred: i64 = match order {
                    0 => 0,
                    1 => s[i - 1],
                    2 => 2i64
                        .checked_mul(s[i - 1])
                        .and_then(|v| v.checked_sub(s[i - 2]))
                        .ok_or(ContainerError::ArithmeticOverflow {
                            context: "FLAC FIXED order-2 predictor",
                        })?,
                    3 => 3i64
                        .checked_mul(
                            s[i - 1]
                                .checked_sub(s[i - 2])
                                .ok_or(ContainerError::ArithmeticOverflow {
                                    context: "FLAC FIXED order-3 predictor",
                                })?,
                        )
                        .and_then(|v| v.checked_add(s[i - 3]))
                        .ok_or(ContainerError::ArithmeticOverflow {
                            context: "FLAC FIXED order-3 predictor",
                        })?,
                    4 => {
                        let t1 = 4i64
                            .checked_mul(
                                s[i - 1]
                                    .checked_add(s[i - 3])
                                    .ok_or(ContainerError::ArithmeticOverflow {
                                        context: "FLAC FIXED order-4 predictor",
                                    })?,
                            )
                            .ok_or(ContainerError::ArithmeticOverflow {
                                context: "FLAC FIXED order-4 predictor",
                            })?;
                        let t2 = 6i64.checked_mul(s[i - 2]).ok_or(
                            ContainerError::ArithmeticOverflow {
                                context: "FLAC FIXED order-4 predictor",
                            },
                        )?;
                        t1.checked_sub(t2)
                            .and_then(|v| v.checked_sub(s[i - 4]))
                            .ok_or(ContainerError::ArithmeticOverflow {
                                context: "FLAC FIXED order-4 predictor",
                            })?
                    }
                    _ => unreachable!(),
                };
                let sample = pred
                    .checked_add(r_val)
                    .ok_or(ContainerError::ArithmeticOverflow {
                        context: "FLAC FIXED reconstruction",
                    })?;
                s.push(check_sample_range(sample, eff_bps)?);
            }
            s
        }
        // LPC (orders 1..=32)
        32..=63 => {
            let order = usize::from(subframe_type - 32) + 1;
            let _ = validate_flac_block_bounds(block_size as u64, order as u64)?;
            let mut s = Vec::with_capacity(block_size);
            for _ in 0..order {
                s.push(r.read_signed_bits(u32::from(eff_bps))?);
            }
            let raw_prec = r.read_bits(4)? as u32;
            if raw_prec == 15 {
                return Err(ContainerError::MalformedChunk {
                    chunk_id: "FLAC LPC".to_string(),
                    reason: "invalid QLP precision 15 (0b1111)".to_string(),
                });
            }
            let qlp_prec = raw_prec + 1;
            let qlp_shift = r.read_signed_bits(5)?;
            if !(0..=31).contains(&qlp_shift) {
                return Err(ContainerError::MalformedChunk {
                    chunk_id: "FLAC LPC".to_string(),
                    reason: format!("invalid FLAC subset LPC shift {qlp_shift}"),
                });
            }
            let mut coeffs = Vec::with_capacity(order);
            for _ in 0..order {
                coeffs.push(r.read_signed_bits(qlp_prec)?);
            }
            let res = decode_residual(r, block_size, order, work)?;
            for &r_val in &res {
                let i = s.len();
                let mut sum = 0i64;
                for (j, &c) in coeffs.iter().enumerate() {
                    let prod = c
                        .checked_mul(s[i - 1 - j])
                        .ok_or(ContainerError::ArithmeticOverflow {
                            context: "FLAC LPC multiply",
                        })?;
                    sum = sum
                        .checked_add(prod)
                        .ok_or(ContainerError::ArithmeticOverflow {
                            context: "FLAC LPC accumulate",
                        })?;
                }
                let pred = sum >> (qlp_shift as u32);
                let sample = pred
                    .checked_add(r_val)
                    .ok_or(ContainerError::ArithmeticOverflow {
                        context: "FLAC LPC reconstruction",
                    })?;
                s.push(check_sample_range(sample, eff_bps)?);
            }
            s
        }
        other => {
            return Err(ContainerError::UnsupportedFormat {
                detail: format!("reserved FLAC subframe type {other}"),
            });
        }
    };

    if wasted_bits > 0 {
        for v in &mut out {
            let shifted = v
                .checked_shl(u32::from(wasted_bits))
                .ok_or(ContainerError::ArithmeticOverflow {
                    context: "FLAC wasted bits restore",
                })?;
            *v = check_sample_range(shifted, channel_bps)?;
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChannelAssignment {
    Independent(usize),
    LeftSide,
    RightSide,
    MidSide,
}

impl ChannelAssignment {
    fn channel_count(self) -> usize {
        match self {
            Self::Independent(n) => n,
            Self::LeftSide | Self::RightSide | Self::MidSide => 2,
        }
    }
}

/// Parse a lossless FLAC subset stream into a validated [`FlacFile`].
pub fn parse_flac(input: &[u8]) -> Result<FlacFile, ContainerError> {
    let _ = validate_container_bytes(input.len() as u64)?;
    if input.len() < 42 {
        return Err(ContainerError::TruncatedInput {
            context: "FLAC header",
            needed: 42,
            available: input.len(),
        });
    }
    let magic = [input[0], input[1], input[2], input[3]];
    if magic != FLAC_MAGIC {
        return Err(ContainerError::InvalidMagic {
            expected: "fLaC",
            actual: magic,
        });
    }

    let mut work = 0u64;
    let mut pos = 4usize;
    let mut block_count = 0u64;
    let mut stream_info: Option<StreamInfo> = None;

    loop {
        charge_work(&mut work, 1)?;
        block_count = validate_chunk_budget(block_count, 1)?.chunks;
        if block_count as usize > MAX_CHUNKS {
            return Err(ContainerError::LimitExceeded {
                limit: "MAX_CHUNKS",
                actual: block_count,
                max: MAX_CHUNKS as u64,
            });
        }
        if pos + 4 > input.len() {
            return Err(ContainerError::TruncatedInput {
                context: "FLAC metadata block header",
                needed: pos + 4,
                available: input.len(),
            });
        }
        let header = input[pos];
        let is_last = (header & 0x80) != 0;
        let block_type = header & 0x7F;
        if block_type == 127 {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC metadata".to_string(),
                reason: "invalid metadata block type 127".to_string(),
            });
        }
        let block_len =
            u32::from_be_bytes([0, input[pos + 1], input[pos + 2], input[pos + 3]]) as usize;
        let payload_start = pos + 4;
        let payload_end =
            payload_start
                .checked_add(block_len)
                .ok_or(ContainerError::ArithmeticOverflow {
                    context: "FLAC metadata block end",
                })?;
        if payload_end > input.len() {
            return Err(ContainerError::TruncatedInput {
                context: "FLAC metadata block payload",
                needed: payload_end,
                available: input.len(),
            });
        }

        if block_type == 0 {
            if stream_info.is_some() {
                return Err(ContainerError::DuplicateChunk {
                    chunk_id: *b"STMI",
                });
            }
            stream_info = Some(parse_streaminfo(&input[payload_start..payload_end])?);
        } else if stream_info.is_none() {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "STREAMINFO".to_string(),
                reason: "STREAMINFO must be the first FLAC metadata block".to_string(),
            });
        }

        pos = payload_end;
        if is_last {
            break;
        }
    }

    let info = stream_info.ok_or_else(|| ContainerError::MalformedChunk {
        chunk_id: "FLAC".to_string(),
        reason: "missing STREAMINFO metadata block".to_string(),
    })?;

    let channels = usize::from(info.channels);
    let mut decoded_channels = vec![Vec::new(); channels];
    let mut total_decoded_frames = 0u64;

    while pos < input.len() {
        charge_work(&mut work, 1)?;
        let frame_start = pos;
        let mut r = BitReader::new(&input[frame_start..]);

        // Frame header: 14-bit sync 0x3FFE + 1 reserved bit (0) + 1 blocking strategy bit
        let sync = r.read_bits(14)?;
        if sync != 0x3FFE {
            return Err(ContainerError::InvalidMagic {
                expected: "FLAC sync 0x3FFE",
                actual: [
                    input[frame_start],
                    *input.get(frame_start + 1).unwrap_or(&0),
                    0,
                    0,
                ],
            });
        }
        let reserved = r.read_bit()?;
        if reserved != 0 {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC frame header".to_string(),
                reason: "frame header reserved bit must be 0".to_string(),
            });
        }
        let _variable_block = r.read_bit()?;

        let bs_code = r.read_bits(4)? as u8;
        let sr_code = r.read_bits(4)? as u8;
        let ch_code = r.read_bits(4)? as u8;
        let bps_code = r.read_bits(3)? as u8;
        let header_reserved0 = r.read_bit()?;
        if header_reserved0 != 0 {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC frame header".to_string(),
                reason: "frame header trailing reserved bit must be 0".to_string(),
            });
        }

        let _sample_or_frame_num = read_utf8_u64(&mut r)?;

        let block_size: usize = match bs_code {
            0 => {
                return Err(ContainerError::MalformedChunk {
                    chunk_id: "FLAC frame header".to_string(),
                    reason: "reserved block_size code 0".to_string(),
                });
            }
            1 => 192,
            2..=5 => 576 * (1usize << (bs_code - 2)),
            6 => usize::from(r.read_aligned_u8()?) + 1,
            7 => {
                let hi = u16::from(r.read_aligned_u8()?);
                let lo = u16::from(r.read_aligned_u8()?);
                usize::from((hi << 8) | lo) + 1
            }
            8..=15 => 256 * (1usize << (bs_code - 8)),
            _ => unreachable!(),
        };
        if block_size > MAX_FLAC_BLOCK_SIZE {
            return Err(ContainerError::LimitExceeded {
                limit: "MAX_FLAC_BLOCK_SIZE",
                actual: block_size as u64,
                max: MAX_FLAC_BLOCK_SIZE as u64,
            });
        }
        if block_size > usize::from(info.max_block_size) {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC frame header".to_string(),
                reason: format!(
                    "frame block_size {block_size} exceeds STREAMINFO max_block_size {}",
                    info.max_block_size
                ),
            });
        }

        let frame_sr: u32 = match sr_code {
            0 => info.sample_rate_hz,
            1 => 88_200,
            2 => 176_400,
            3 => 192_000,
            4 => 8_000,
            5 => 16_000,
            6 => 22_050,
            7 => 24_000,
            8 => 32_000,
            9 => 44_100,
            10 => 48_000,
            11 => 96_000,
            12 => u32::from(r.read_aligned_u8()?) * 1_000,
            13 => {
                let hi = u32::from(r.read_aligned_u8()?);
                let lo = u32::from(r.read_aligned_u8()?);
                (hi << 8) | lo
            }
            14 => {
                let hi = u32::from(r.read_aligned_u8()?);
                let lo = u32::from(r.read_aligned_u8()?);
                ((hi << 8) | lo) * 10
            }
            15 => {
                return Err(ContainerError::MalformedChunk {
                    chunk_id: "FLAC frame header".to_string(),
                    reason: "invalid sample_rate code 15".to_string(),
                });
            }
            _ => unreachable!(),
        };
        let _ = validate_sample_rate(frame_sr)?;
        if frame_sr != info.sample_rate_hz {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC frame header".to_string(),
                reason: format!(
                    "frame sample_rate_hz {frame_sr} != STREAMINFO sample_rate_hz {}",
                    info.sample_rate_hz
                ),
            });
        }

        let assignment = match ch_code {
            0..=7 => ChannelAssignment::Independent(usize::from(ch_code) + 1),
            8 => ChannelAssignment::LeftSide,
            9 => ChannelAssignment::RightSide,
            10 => ChannelAssignment::MidSide,
            _ => {
                return Err(ContainerError::UnsupportedFormat {
                    detail: format!("reserved FLAC channel assignment {ch_code}"),
                });
            }
        };
        if assignment.channel_count() != channels {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC frame header".to_string(),
                reason: format!(
                    "frame channel count {} != STREAMINFO channels {channels}",
                    assignment.channel_count()
                ),
            });
        }

        let frame_bps: u8 = match bps_code {
            0 => info.bits_per_sample,
            1 => 8,
            2 => 12,
            4 => 16,
            5 => 20,
            6 => 24,
            3 | 7 => {
                return Err(ContainerError::UnsupportedFormat {
                    detail: format!("reserved FLAC subset sample size code {bps_code}"),
                });
            }
            _ => unreachable!(),
        };
        if frame_bps != info.bits_per_sample {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "FLAC frame header".to_string(),
                reason: format!(
                    "frame bits_per_sample {frame_bps} != STREAMINFO bits_per_sample {}",
                    info.bits_per_sample
                ),
            });
        }

        let header_end_rel = r.byte_pos();
        let expected_crc8 = flac_crc8(&input[frame_start..frame_start + header_end_rel]);
        let actual_crc8 = r.read_aligned_u8()?;
        if expected_crc8 != actual_crc8 {
            return Err(ContainerError::CrcMismatch {
                kind: "CRC-8",
                expected: u32::from(expected_crc8),
                actual: u32::from(actual_crc8),
            });
        }

        let next_frames = total_decoded_frames
            .checked_add(block_size as u64)
            .ok_or(ContainerError::ArithmeticOverflow {
                context: "FLAC total frame count",
            })?;
        if next_frames > MAX_FRAMES {
            return Err(ContainerError::LimitExceeded {
                limit: "MAX_FRAMES",
                actual: next_frames,
                max: MAX_FRAMES,
            });
        }

        let mut raw_subframes = Vec::with_capacity(channels);
        for ch_idx in 0..channels {
            let sub_bps = match (assignment, ch_idx) {
                (ChannelAssignment::LeftSide, 1)
                | (ChannelAssignment::RightSide, 0)
                | (ChannelAssignment::MidSide, 1) => frame_bps + 1,
                _ => frame_bps,
            };
            raw_subframes.push(decode_subframe(&mut r, block_size, sub_bps, &mut work)?);
        }

        r.align_to_byte_zero_pad()?;
        let body_end_rel = r.byte_pos();
        charge_work(&mut work, (body_end_rel + 2) as u64)?;
        let expected_crc16 = flac_crc16(&input[frame_start..frame_start + body_end_rel]);
        let hi = u16::from(r.read_aligned_u8()?);
        let lo = u16::from(r.read_aligned_u8()?);
        let actual_crc16 = (hi << 8) | lo;
        if expected_crc16 != actual_crc16 {
            return Err(ContainerError::CrcMismatch {
                kind: "CRC-16",
                expected: u32::from(expected_crc16),
                actual: u32::from(actual_crc16),
            });
        }

        // Apply stereo decorrelation and verify final sample bit depth.
        match assignment {
            ChannelAssignment::Independent(_) => {
                for (ch_idx, sub) in raw_subframes.into_iter().enumerate() {
                    for v in sub {
                        decoded_channels[ch_idx].push(check_sample_range(v, frame_bps)? as i32);
                    }
                }
            }
            ChannelAssignment::LeftSide => {
                let left = &raw_subframes[0];
                let side = &raw_subframes[1];
                for i in 0..block_size {
                    let l = check_sample_range(left[i], frame_bps)? as i32;
                    let r_val = check_sample_range(
                        left[i].checked_sub(side[i]).ok_or(ContainerError::ArithmeticOverflow {
                            context: "FLAC LEFT_SIDE decorrelation",
                        })?,
                        frame_bps,
                    )? as i32;
                    decoded_channels[0].push(l);
                    decoded_channels[1].push(r_val);
                }
            }
            ChannelAssignment::RightSide => {
                let side = &raw_subframes[0];
                let right = &raw_subframes[1];
                for i in 0..block_size {
                    let l = check_sample_range(
                        right[i].checked_add(side[i]).ok_or(ContainerError::ArithmeticOverflow {
                            context: "FLAC RIGHT_SIDE decorrelation",
                        })?,
                        frame_bps,
                    )? as i32;
                    let r_val = check_sample_range(right[i], frame_bps)? as i32;
                    decoded_channels[0].push(l);
                    decoded_channels[1].push(r_val);
                }
            }
            ChannelAssignment::MidSide => {
                let mid_arr = &raw_subframes[0];
                let side_arr = &raw_subframes[1];
                for i in 0..block_size {
                    let side = side_arr[i];
                    let mid = mid_arr[i]
                        .checked_shl(1)
                        .ok_or(ContainerError::ArithmeticOverflow {
                            context: "FLAC MID_SIDE shift",
                        })?
                        | (side & 1);
                    let l = check_sample_range(
                        mid.checked_add(side).ok_or(ContainerError::ArithmeticOverflow {
                            context: "FLAC MID_SIDE left",
                        })? >> 1,
                        frame_bps,
                    )? as i32;
                    let r_val = check_sample_range(
                        mid.checked_sub(side).ok_or(ContainerError::ArithmeticOverflow {
                            context: "FLAC MID_SIDE right",
                        })? >> 1,
                        frame_bps,
                    )? as i32;
                    decoded_channels[0].push(l);
                    decoded_channels[1].push(r_val);
                }
            }
        }

        total_decoded_frames = next_frames;
        pos = frame_start + r.byte_pos();
    }

    if info.total_samples != 0 && total_decoded_frames != info.total_samples {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "FLAC".to_string(),
            reason: format!(
                "decoded {total_decoded_frames} frames != STREAMINFO total_samples {}",
                info.total_samples
            ),
        });
    }

    if info.md5 != [0u8; 16] {
        let actual_md5 =
            compute_pcm_md5(&decoded_channels, total_decoded_frames as usize, info.bits_per_sample);
        if actual_md5 != info.md5 {
            return Err(ContainerError::CrcMismatch {
                kind: "MD5",
                expected: u32::from_be_bytes([info.md5[0], info.md5[1], info.md5[2], info.md5[3]]),
                actual: u32::from_be_bytes([
                    actual_md5[0],
                    actual_md5[1],
                    actual_md5[2],
                    actual_md5[3],
                ]),
            });
        }
    }

    Ok(FlacFile {
        stream_info: info.clone(),
        samples: AudioSamples::Int {
            bits_per_sample: info.bits_per_sample,
            channels: decoded_channels,
        },
    })
}

fn encode_rice_residuals(
    w: &mut BitWriter,
    residuals: &[i64],
    block_size: usize,
    predictor_order: usize,
) -> Result<(), ContainerError> {
    let part_order = 0u64;
    let _ = validate_flac_rice_partition(block_size as u64, predictor_order as u64, part_order)?;

    // Check if any residual exceeds safe Rice parameter range; if so use unencoded escape.
    let mut max_folded = 0u64;
    for &r_val in residuals {
        let folded = if r_val >= 0 {
            (r_val as u64).saturating_mul(2)
        } else {
            ((-r_val as u64).saturating_mul(2)).saturating_sub(1)
        };
        if folded > max_folded {
            max_folded = folded;
        }
    }

    if residuals.is_empty() {
        w.write_bits(0, 2)?; // RICE
        w.write_bits(0, 4)?; // partition_order = 0
        w.write_bits(0, 4)?; // rice_param = 0
        return Ok(());
    }

    // Choose Rice parameter k that keeps quotient bounded (<= 4096).
    let mut best_k = 0u32;
    while best_k < 30 && (max_folded >> best_k) > 2048 {
        best_k += 1;
    }

    if best_k <= 14 {
        w.write_bits(0, 2)?; // RICE (4-bit param)
        w.write_bits(0, 4)?; // partition_order = 0
        w.write_bits(u64::from(best_k), 4)?;
    } else if best_k <= 30 {
        w.write_bits(1, 2)?; // RICE2 (5-bit param)
        w.write_bits(0, 4)?; // partition_order = 0
        w.write_bits(u64::from(best_k), 5)?;
    } else {
        // Escape block with exact signed bit width
        let mut need_bits = 1u32;
        for &r_val in residuals {
            let abs_v = r_val.saturating_abs() as u64;
            let b = 64 - abs_v.leading_zeros() + 1;
            if b > need_bits {
                need_bits = b;
            }
        }
        let unencoded_bps = need_bits.min(31);
        w.write_bits(1, 2)?; // RICE2
        w.write_bits(0, 4)?;
        w.write_bits(31, 5)?; // escape
        w.write_bits(u64::from(unencoded_bps), 5)?;
        for &r_val in residuals {
            w.write_signed_bits(r_val, unencoded_bps)?;
        }
        return Ok(());
    }

    let rem_mask = (1u64 << best_k) - 1;
    for &r_val in residuals {
        let folded = if r_val >= 0 {
            (r_val as u64) * 2
        } else {
            ((-r_val) as u64) * 2 - 1
        };
        let q = (folded >> best_k) as u32;
        let rem = folded & rem_mask;
        w.write_unary_zeros(q)?;
        w.write_bits(rem, best_k)?;
    }
    Ok(())
}

/// Encode integer [`AudioSamples`] into a lossless FLAC subset stream.
pub fn encode_flac(sample_rate_hz: u32, samples: &AudioSamples) -> Result<Vec<u8>, ContainerError> {
    let sr = validate_sample_rate(sample_rate_hz)?;
    let (channels, frame_count) = samples.dimensions()?;
    if channels > MAX_FLAC_CHANNELS {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FLAC_CHANNELS",
            actual: channels as u64,
            max: MAX_FLAC_CHANNELS as u64,
        });
    }
    let (bps, ch_data) = match samples {
        AudioSamples::Int {
            bits_per_sample,
            channels,
        } => {
            if !matches!(*bits_per_sample, 8 | 12 | 16 | 20 | 24) {
                return Err(ContainerError::UnsupportedFormat {
                    detail: format!("FLAC subset supports 8/12/16/20/24-bit PCM, got {bits_per_sample}"),
                });
            }
            (*bits_per_sample, channels)
        }
        _ => {
            return Err(ContainerError::UnsupportedFormat {
                detail: "FLAC subset only encodes integer PCM samples".to_string(),
            });
        }
    };

    for ch in ch_data {
        for &s in ch {
            let _ = check_sample_range(i64::from(s), bps)?;
        }
    }

    let md5 = compute_pcm_md5(ch_data, frame_count, bps);
    let block_size_cfg: usize = 4096.min(frame_count.max(16));
    let min_block_size = 16u16.max(block_size_cfg as u16).min(MAX_FLAC_BLOCK_SIZE as u16);
    let max_block_size = min_block_size;

    let mut frames_bytes = Vec::new();
    let mut min_frame_sz = u32::MAX;
    let mut max_frame_sz = 0u32;

    let mut frame_idx = 0u64;
    let mut offset = 0usize;
    while offset < frame_count {
        let bs = (frame_count - offset).min(block_size_cfg);
        let mut frame = Vec::new();

        // Sync (0x3FFE) + reserved 0 + variable block 0
        frame.push(0xFF);
        frame.push(0xF8);

        let bs_code: u8 = match bs {
            192 => 1,
            576 => 2,
            1152 => 3,
            2304 => 4,
            4608 => 5,
            256 => 8,
            512 => 9,
            1024 => 10,
            2048 => 11,
            4096 => 12,
            8192 => 13,
            16384 => 14,
            32768 => 15,
            _ if bs <= 256 => 6,
            _ => 7,
        };
        let sr_code: u8 = match sr {
            88_200 => 1,
            176_400 => 2,
            192_000 => 3,
            8_000 => 4,
            16_000 => 5,
            22_050 => 6,
            24_000 => 7,
            32_000 => 8,
            44_100 => 9,
            48_000 => 10,
            96_000 => 11,
            _ if sr.is_multiple_of(1000) && (sr / 1000) <= 255 => 12,
            _ if sr <= 65535 => 13,
            _ if sr.is_multiple_of(10) && (sr / 10) <= 65535 => 14,
            _ => 0,
        };
        frame.push((bs_code << 4) | sr_code);

        // Try MID_SIDE for stereo
        let use_mid_side = channels == 2;
        let ch_code: u8 = if use_mid_side { 10 } else { (channels - 1) as u8 };
        let bps_code: u8 = match bps {
            8 => 1,
            12 => 2,
            16 => 4,
            20 => 5,
            24 => 6,
            _ => unreachable!(),
        };
        frame.push((ch_code << 4) | (bps_code << 1));

        write_utf8_u64(&mut frame, frame_idx)?;
        if bs_code == 6 {
            frame.push((bs - 1) as u8);
        } else if bs_code == 7 {
            frame.extend_from_slice(&((bs - 1) as u16).to_be_bytes());
        }
        match sr_code {
            12 => frame.push((sr / 1000) as u8),
            13 => frame.extend_from_slice(&(sr as u16).to_be_bytes()),
            14 => frame.extend_from_slice(&((sr / 10) as u16).to_be_bytes()),
            _ => {}
        }

        let crc8 = flac_crc8(&frame);
        frame.push(crc8);

        // Pack subframes sequentially into one BitWriter
        let mut bw = BitWriter::new();
        if use_mid_side {
            let mut mid = Vec::with_capacity(bs);
            let mut side = Vec::with_capacity(bs);
            for i in 0..bs {
                let l = i64::from(ch_data[0][offset + i]);
                let r = i64::from(ch_data[1][offset + i]);
                mid.push((l + r) >> 1);
                side.push(l - r);
            }
            encode_subframe_into(&mut bw, &mid, bps)?;
            encode_subframe_into(&mut bw, &side, bps + 1)?;
        } else {
            for ch in ch_data {
                let slice_i64: Vec<i64> = ch[offset..offset + bs].iter().map(|&v| i64::from(v)).collect();
                encode_subframe_into(&mut bw, &slice_i64, bps)?;
            }
        }
        let sub_bytes = bw.into_bytes();
        frame.extend_from_slice(&sub_bytes);

        let crc16 = flac_crc16(&frame);
        frame.extend_from_slice(&crc16.to_be_bytes());

        let fsz = u32::try_from(frame.len()).map_err(|_| ContainerError::ArithmeticOverflow {
            context: "FLAC frame size",
        })?;
        if fsz < min_frame_sz {
            min_frame_sz = fsz;
        }
        if fsz > max_frame_sz {
            max_frame_sz = fsz;
        }
        frames_bytes.extend_from_slice(&frame);
        offset += bs;
        frame_idx += 1;
    }

    if frame_count == 0 {
        min_frame_sz = 0;
        max_frame_sz = 0;
    }

    let mut out = Vec::with_capacity(42 + frames_bytes.len());
    out.extend_from_slice(&FLAC_MAGIC);
    // Last metadata block (0x80) | STREAMINFO (0), length 34
    out.push(0x80);
    out.extend_from_slice(&34u32.to_be_bytes()[1..4]);
    out.extend_from_slice(&min_block_size.to_be_bytes());
    out.extend_from_slice(&max_block_size.to_be_bytes());
    out.extend_from_slice(&min_frame_sz.to_be_bytes()[1..4]);
    out.extend_from_slice(&max_frame_sz.to_be_bytes()[1..4]);

    let packed: u64 = (u64::from(sr) << 44)
        | (u64::from((channels - 1) as u32) << 41)
        | (u64::from(bps - 1) << 36)
        | (frame_count as u64);
    out.extend_from_slice(&packed.to_be_bytes());
    out.extend_from_slice(&md5);
    out.extend_from_slice(&frames_bytes);

    let _ = validate_container_bytes(out.len() as u64)?;
    Ok(out)
}

fn encode_subframe_into(bw: &mut BitWriter, samples: &[i64], bps: u8) -> Result<(), ContainerError> {
    let n = samples.len();

    // 1. CONSTANT
    if samples.windows(2).all(|w| w[0] == w[1]) {
        bw.write_bits(0, 1)?;
        bw.write_bits(0, 6)?;
        bw.write_bits(0, 1)?;
        return bw.write_signed_bits(samples[0], u32::from(bps));
    }

    // Measure bit sizes using temporary BitWriters, then replay the winner onto `bw`.
    #[derive(Clone)]
    enum Choice {
        Verbatim,
        Fixed(usize, Vec<i64>),
    }

    let mut best_bits = n * usize::from(bps) + 8;
    let mut choice = Choice::Verbatim;

    for order in 0..=4usize {
        if order > n {
            break;
        }
        let mut res = Vec::with_capacity(n - order);
        let mut ok = true;
        for i in order..n {
            let pred = match order {
                0 => Some(0i64),
                1 => Some(samples[i - 1]),
                2 => 2i64.checked_mul(samples[i - 1]).and_then(|v| v.checked_sub(samples[i - 2])),
                3 => 3i64
                    .checked_mul(samples[i - 1].saturating_sub(samples[i - 2]))
                    .and_then(|v| v.checked_add(samples[i - 3])),
                4 => 4i64
                    .checked_mul(samples[i - 1].saturating_add(samples[i - 3]))
                    .and_then(|v| v.checked_sub(6i64.saturating_mul(samples[i - 2])))
                    .and_then(|v| v.checked_sub(samples[i - 4])),
                _ => unreachable!(),
            };
            let Some(p) = pred else {
                ok = false;
                break;
            };
            let Some(r_val) = samples[i].checked_sub(p) else {
                ok = false;
                break;
            };
            res.push(r_val);
        }
        if !ok {
            continue;
        }
        let mut probe = BitWriter::new();
        probe.write_bits(0, 1)?;
        probe.write_bits(8 + order as u64, 6)?;
        probe.write_bits(0, 1)?;
        for &warm in &samples[..order] {
            probe.write_signed_bits(warm, u32::from(bps))?;
        }
        encode_rice_residuals(&mut probe, &res, n, order)?;
        let bits = probe.as_bytes().len() * 8 + usize::from(probe.bit_pos);
        if bits < best_bits {
            best_bits = bits;
            choice = Choice::Fixed(order, res);
        }
    }

    match choice {
        Choice::Verbatim => {
            bw.write_bits(0, 1)?;
            bw.write_bits(1, 6)?;
            bw.write_bits(0, 1)?;
            for &s in samples {
                bw.write_signed_bits(s, u32::from(bps))?;
            }
        }
        Choice::Fixed(order, res) => {
            bw.write_bits(0, 1)?;
            bw.write_bits(8 + order as u64, 6)?;
            bw.write_bits(0, 1)?;
            for &warm in &samples[..order] {
                bw.write_signed_bits(warm, u32::from(bps))?;
            }
            encode_rice_residuals(bw, &res, n, order)?;
        }
    }
    Ok(())
}

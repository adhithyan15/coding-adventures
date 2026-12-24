//! # reed-solomon — Error-Correcting Codes over GF(256)
//!
//! **Reed-Solomon** is a block error-correcting code that adds redundancy bytes
//! to a message. Even if some bytes are corrupted in transit, the decoder can
//! recover the original data — as long as the number of corrupted bytes does not
//! exceed the *correction capacity* `t`.
//!
//! ## Where RS is Used
//!
//! | System | How RS helps |
//! |--------|-------------|
//! | QR codes | Up to 30% of a QR code can be scratched away and still decode |
//! | CDs / DVDs | CIRC two-level RS corrects scratches |
//! | Hard drives | Firmware corrects sector-level errors |
//! | Deep-space probes | Voyager transmits photos across billions of kilometres |
//! | RAID-6 | The two parity drives are exactly an (n, n-2) RS code |
//!
//! ## Building Blocks
//!
//! This crate sits at the top of the MA (Mathematical Algorithms) stack:
//!
//! ```text
//! MA00  polynomial   — coefficient-array polynomial arithmetic over f64
//! MA01  gf256        — GF(2^8) field arithmetic (add=XOR, mul=table lookup)
//! MA02  reed-solomon ← THIS CRATE — RS encoding and decoding over GF(256)
//! ```
//!
//! All coefficient arithmetic (addition, multiplication, division) in this crate
//! uses the `gf256` crate's log/antilog-table operations.
//!
//! ## Code Parameters
//!
//! An RS code is described by **[n, k, d]**:
//!
//! | Symbol | Name | Meaning |
//! |--------|------|---------|
//! | `n` | block length | Total bytes in a codeword |
//! | `k = n - n_check` | message length | Data bytes |
//! | `n_check` | check symbol count | Redundancy bytes added by the encoder |
//! | `t = n_check / 2` | correction capacity | Maximum errors correctable |
//!
//! **Constraint**: `n_check` must be even and ≥ 2; `k + n_check ≤ 255`.
//!
//! ## Quick Example
//!
//! ```rust
//! use reed_solomon::{encode, decode};
//!
//! let message = b"hello";
//! let n_check = 8;                              // t = 4 errors correctable
//!
//! let mut codeword = encode(message, n_check).unwrap();
//! assert_eq!(&codeword[..message.len()], message); // message bytes unchanged
//!
//! // Corrupt 4 bytes — the decoder can still recover
//! codeword[0] ^= 0xFF;
//! codeword[2] ^= 0xAA;
//! codeword[4] ^= 0x55;
//! codeword[7] ^= 0x11;
//!
//! let recovered = decode(&codeword, n_check).unwrap();
//! assert_eq!(recovered, message);
//! ```
//!
//! ## Polynomial Conventions — One System, Applied Consistently
//!
//! All codeword bytes are treated as a **big-endian** polynomial:
//!
//! ```text
//! codeword[0] · x^{n-1}  +  codeword[1] · x^{n-2}  +  …  +  codeword[n-1]
//!    ↑ highest degree                                             ↑ constant term
//! ```
//!
//! The **systematic** codeword lays out as:
//!
//! ```text
//! [ message[0] … message[k-1] | check[0] … check[n_check-1] ]
//!   degree n-1 … degree n_check    degree n_check-1 … degree 0
//! ```
//!
//! The message occupies the *high-degree* positions and the check bytes the
//! *low-degree* positions. This is the standard RS / QR-code big-endian convention.
//!
//! ### Internal representations
//!
//! | Data | Representation | Why |
//! |------|----------------|-----|
//! | Codeword byte array | Big-endian (BE) | Public API; index = physical byte position |
//! | Syndrome evaluation | Horner on the BE codeword | Gives `C(αⁱ)` directly |
//! | Generator g(x) | Little-endian (LE) in `build_generator`; reversed to BE for division | LE is natural for convolution; BE for long division |
//! | Berlekamp-Massey / Λ(x) / Ω(x) | Little-endian (LE) | LE is natural for LFSR polynomials |
//!
//! ### Error locator numbers
//!
//! For a **big-endian** codeword of length `n`, the **locator number** for the
//! byte at position `p` (0-indexed from the first byte) is:
//!
//! ```text
//! X_p = α^{n-1-p}
//! ```
//!
//! `X_p` has this form because `codeword[p]` contributes to degree `n-1-p`.
//! The syndrome `Sⱼ = C(αʲ)` thus satisfies `Sⱼ = Σ e_p · X_p^j`.
//!
//! The **inverse locator** (root of Λ) is:
//!
//! ```text
//! X_p⁻¹ = α^{-(n-1-p)} = α^{(p + 256 - n) mod 255}
//! ```
//!
//! This formula is used consistently in both Chien search and Forney.

use gf256::{add, divide, multiply, power, Field};

// =============================================================================
// Error type
// =============================================================================

/// Errors returned by RS encoding and decoding.
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum RSError {
    /// The received codeword has more than `t = n_check/2` errors. The data
    /// cannot be recovered — too many bytes were corrupted.
    TooManyErrors,
    /// The input arguments are invalid (e.g. `n_check` is odd, zero, or the
    /// total codeword length would exceed 255 bytes).
    InvalidInput(String),
}

impl std::fmt::Display for RSError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RSError::TooManyErrors => write!(f, "too many errors: codeword is unrecoverable"),
            RSError::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
        }
    }
}

impl std::error::Error for RSError {}

// =============================================================================
// Field arithmetic used by the decoder
// =============================================================================

/// The three operations the decoding pipeline needs from a field.
///
/// The pipeline (syndromes, Berlekamp-Massey, Chien, Forney) is the same for
/// every GF(2^8); only these differ. Addition is XOR in all of them.
trait Arithmetic {
    fn mul(&self, a: u8, b: u8) -> u8;
    /// `a / b`. Callers never pass `b == 0`.
    fn div(&self, a: u8, b: u8) -> u8;
    /// `alpha^exponent`, where `alpha = 2`.
    fn alpha(&self, exponent: u32) -> u8;
}

/// This crate's own field, GF(256) over `0x11D`.
struct Default11d;

impl Arithmetic for Default11d {
    fn mul(&self, a: u8, b: u8) -> u8 {
        multiply(a, b)
    }
    fn div(&self, a: u8, b: u8) -> u8 {
        divide(a, b)
    }
    fn alpha(&self, exponent: u32) -> u8 {
        power(2, exponent)
    }
}

/// A caller-chosen field, for formats such as Data Matrix (`0x12D`).
impl Arithmetic for Field {
    fn mul(&self, a: u8, b: u8) -> u8 {
        self.multiply(a, b)
    }
    fn div(&self, a: u8, b: u8) -> u8 {
        self.divide(a, b)
    }
    fn alpha(&self, exponent: u32) -> u8 {
        self.power(2, exponent)
    }
}

// =============================================================================
// Generator Polynomial
// =============================================================================

/// Build the RS generator polynomial for a given number of check bytes.
///
/// The generator is the product of `n_check` linear factors:
///
/// ```text
/// g(x) = (x + α¹)(x + α²)…(x + α^{n_check})
/// ```
///
/// where `α = 2` is the primitive element of GF(256).
///
/// ## Return value
///
/// A **little-endian** coefficient array (index = degree), length `n_check + 1`.
/// The leading coefficient (last element) is always `1` (monic).
///
/// ## Algorithm
///
/// Start with `g = [1]` (the constant 1). At each step multiply by `(αⁱ + x)`:
///
/// ```text
/// new_g[j] = GF256.mul(αⁱ, g[j]) XOR g[j-1]
/// ```
///
/// where out-of-bounds reads are 0.
///
/// ## Example: n_check = 2
///
/// ```text
/// Start: g = [1]
/// i=1: [α¹, 1] = [2, 1]   (g = multiply([1], [2, 1]))
/// i=2: [GF256.mul(2,4), 2 XOR 4, 1] = [8, 6, 1]   (8 + 6x + x²)
/// ```
///
/// Verify root α¹: g(2) = 8 XOR GF256.mul(6,2) XOR GF256.mul(1,4) = 8 XOR 12 XOR 4 = 0 ✓
pub fn build_generator(n_check: usize) -> Result<Vec<u8>, RSError> {
    if n_check == 0 || !n_check.is_multiple_of(2) {
        return Err(RSError::InvalidInput(format!(
            "n_check must be a positive even number, got {n_check}"
        )));
    }
    build_generator_with_base(n_check, 1)
}

/// Build the RS generator polynomial with an arbitrary root base `b`.
///
/// The generator is the product of `n_check` linear factors starting at root
/// `α^b` instead of the fixed `α¹` this crate's default convention uses:
///
/// ```text
/// g(x) = (x + α^b)(x + α^{b+1})…(x + α^{b+n_check-1})
/// ```
///
/// `build_generator(n_check)` is exactly `build_generator_with_base(n_check, 1)`
/// — this package's documented b=1 convention. QR Code's own Reed-Solomon codes
/// use `b=0` (roots `α⁰…α^{n_check-1}`); this is a real, load-bearing
/// difference, not cosmetic — using the wrong base produces a generator with
/// entirely different roots, so syndromes computed against it would be
/// meaningless for codewords built under the other convention.
///
/// Unlike `build_generator`, this function does **not** require `n_check` to
/// be even. That restriction in the b=1 wrapper is this crate's own original
/// API choice, not a mathematical requirement of Reed-Solomon codes in
/// general (`t = n_check/2` errors are still correctable via integer
/// division when `n_check` is odd — one syndrome degree of freedom simply
/// goes unused). QR Code's own ECC-codewords-per-block table
/// (`ECC_CODEWORDS_PER_BLOCK` in `qr-code`) genuinely contains odd values —
/// e.g. version 1 at ECC level L uses 7 check codewords per block — so a
/// hard even-only requirement here would make `decode_with_base` unusable
/// for some of the most common real QR codes.
///
/// ## Return value
///
/// A **little-endian** coefficient array (index = degree), length `n_check + 1`.
/// The leading coefficient (last element) is always `1` (monic).
pub fn build_generator_with_base(n_check: usize, b: u32) -> Result<Vec<u8>, RSError> {
    if n_check == 0 {
        return Err(RSError::InvalidInput(
            "n_check must be a positive number, got 0".to_string(),
        ));
    }

    // Start with g(x) = 1.
    let mut g = vec![1u8];

    for i in b..(b + n_check as u32) {
        let alpha_i = power(2, i);
        let mut new_g = vec![0u8; g.len() + 1];
        for (j, &coeff) in g.iter().enumerate() {
            new_g[j] ^= multiply(coeff, alpha_i);
            new_g[j + 1] ^= coeff;
        }
        g = new_g;
    }

    Ok(g)
}

// =============================================================================
// GF(256) Polynomial Helpers
// =============================================================================

/// Evaluate a **little-endian** GF(256) polynomial at `x`.
///
/// `p[i]` is the coefficient of `xⁱ`. Horner iterates from high to low degree:
///
/// ```text
/// acc = p[n], then: acc = acc·x + p[n-1], …, acc = acc·x + p[0]
/// ```
fn eval_le<A: Arithmetic>(f: &A, p: &[u8], x: u8) -> u8 {
    p.iter().rev().fold(0u8, |acc, &c| add(f.mul(acc, x), c))
}

/// Compute the remainder of **big-endian** polynomial division in GF(256).
///
/// `dividend` and `divisor` are both big-endian (first element = highest degree).
/// The `divisor` must be **monic** (leading coefficient = 1).
///
/// ## Algorithm (big-endian long division)
///
/// Process the dividend from left (highest degree) to right.  At each step,
/// the current leading term is eliminated by subtracting a scaled copy of the
/// divisor:
///
/// ```text
/// for i = 0 .. (len(dividend) - len(divisor)):
///     coeff = dividend[i]          // leading term; divisor is monic so no division
///     for j = 0 .. len(divisor):
///         dividend[i+j] ^= coeff · divisor[j]
/// ```
///
/// After all steps, `dividend[0..k]` are zeroed out and `dividend[k..]`
/// contains the remainder (length = `len(divisor) - 1`).
///
/// ## Why big-endian for encoding
///
/// The codeword polynomial `C(x) = M(x)·x^{n_check} + R(x)` (big-endian) is
/// exactly `dividend = message || zeros`, and `R` is the last `n_check` bytes
/// of `dividend` after this division.  This guarantees `C(αⁱ) = 0` for all
/// roots `αⁱ` of `g`.
fn poly_mod_be(dividend: &[u8], divisor: &[u8]) -> Vec<u8> {
    assert!(!divisor.is_empty(), "polynomial division by zero");
    // divisor[0] == 1 because we only call this with the monic generator.
    debug_assert_eq!(
        divisor[0], 1,
        "poly_mod_be requires a monic divisor (leading coefficient 1)"
    );

    let mut rem = dividend.to_vec();
    let div_len = divisor.len();

    if rem.len() < div_len {
        // Dividend has lower degree than divisor: remainder is the dividend itself.
        return rem;
    }

    let steps = rem.len() - div_len + 1;
    for i in 0..steps {
        let coeff = rem[i];
        if coeff == 0 {
            continue;
        }
        // Eliminate term i by subtracting coeff · (divisor shifted to position i).
        // Since divisor[0]=1: rem[i] ^= coeff*1 = coeff → becomes 0 automatically.
        // We still XOR it to be explicit (no branch needed for the monic term).
        for (j, &d) in divisor.iter().enumerate() {
            rem[i + j] ^= multiply(coeff, d);
        }
    }

    // Remainder is the last (div_len - 1) bytes.
    rem[rem.len() - (div_len - 1)..].to_vec()
}

// =============================================================================
// Encoding
// =============================================================================

/// Encode a message using systematic Reed-Solomon.
///
/// **Systematic** means the original message bytes appear at the *start* of the
/// output (high-degree positions), followed by `n_check` computed check bytes:
///
/// ```text
/// output = [ message bytes  |  check bytes ]
///            degree n-1..n_check  degree n_check-1..0
/// ```
///
/// ## Algorithm
///
/// 1. Build the **big-endian** generator `g_BE` (reversed from the LE output of
///    `build_generator`).
/// 2. Append `n_check` zero bytes to the message: `shifted = message || 000…0`.
///    In polynomial terms this is `M(x) · x^{n_check}`.
/// 3. Compute `R = shifted mod g_BE` using big-endian long division.
///    `R` has exactly `n_check` bytes (padded with leading zeros if needed).
/// 4. Output `message || R`.
///
/// ## Why this produces a valid codeword
///
/// `C(x) = M(x)·x^{n_check} XOR R(x)` satisfies `C(αⁱ) = 0` for `i=1…n_check`
/// because `R(x) = M(x)·x^{n_check} mod g(x)` by construction:
///
/// ```text
/// C(x) = M(x)·x^{n_check} + R(x)
///       = M(x)·x^{n_check} + (M(x)·x^{n_check} mod g(x))
///       = Q(x)·g(x)    (the quotient times the divisor)
/// ```
///
/// So `C(αⁱ) = Q(αⁱ)·g(αⁱ) = Q(αⁱ)·0 = 0`.
///
/// ## Constraints
///
/// - `n_check` must be even and ≥ 2.
/// - `message.len() + n_check ≤ 255`.
pub fn encode(message: &[u8], n_check: usize) -> Result<Vec<u8>, RSError> {
    if n_check == 0 || !n_check.is_multiple_of(2) {
        return Err(RSError::InvalidInput(format!(
            "n_check must be a positive even number, got {n_check}"
        )));
    }
    let n = message.len() + n_check;
    if n > 255 {
        return Err(RSError::InvalidInput(format!(
            "total codeword length {n} exceeds GF(256) block size limit of 255"
        )));
    }

    // Build generator in big-endian form (reversed from the LE output).
    let g_le = build_generator(n_check)?;
    let g_be: Vec<u8> = g_le.iter().rev().cloned().collect();
    // g_be[0] = 1 (monic, leading coefficient) ✓

    // Shift: append n_check zeros to the message (represents M(x)·x^{n_check}).
    let mut shifted = message.to_vec();
    shifted.resize(n, 0);

    // Compute the remainder R = shifted mod g_be.
    let remainder = poly_mod_be(&shifted, &g_be);
    // remainder has length n_check (exactly n_check bytes; pad leading zeros if shorter).

    // Assemble: message bytes then check bytes.
    let mut codeword = message.to_vec();
    let pad = n_check - remainder.len();
    codeword.resize(codeword.len() + pad, 0);
    codeword.extend_from_slice(&remainder);

    Ok(codeword)
}

// =============================================================================
// Decoding
// =============================================================================

/// Compute the `n_check` syndromes of a received codeword.
///
/// `Sⱼ = received(αʲ)` for `j = 1, …, n_check`.
///
/// If the codeword has no errors, all syndromes are zero (because every valid
/// codeword is divisible by `g(x)`, so it evaluates to zero at each root αⁱ).
///
/// ## Evaluation convention (big-endian)
///
/// `received[0]` is the highest-degree coefficient, `received[n-1]` is the
/// constant term.  Horner's method gives `Sⱼ = received(αʲ)`:
///
/// ```text
/// Sⱼ = received[0]·(αʲ)^{n-1} + received[1]·(αʲ)^{n-2} + … + received[n-1]
/// ```
///
/// An error at position `p` (big-endian index) with magnitude `e` contributes
/// `e · (αʲ)^{n-1-p} = e · Xₚʲ` where the **locator number** `Xₚ = α^{n-1-p}`.
pub fn syndromes(received: &[u8], n_check: usize) -> Vec<u8> {
    syndromes_with_base(received, n_check, 1)
}

/// Compute the `n_check` syndromes of a received codeword with an arbitrary
/// root base `b`: `Sⱼ = received(α^{b+j})` for `j = 0, …, n_check-1`.
///
/// `syndromes(received, n_check)` is exactly `syndromes_with_base(received,
/// n_check, 1)` — this crate's default b=1 convention. QR Code's b=0
/// convention needs `syndromes_with_base(received, n_check, 0)`, matching the
/// root base its own `build_generator` uses (`for i in 0..n`).
pub fn syndromes_with_base(received: &[u8], n_check: usize, b: u32) -> Vec<u8> {
    syndromes_over(&Default11d, received, n_check, b)
}

fn syndromes_over<A: Arithmetic>(f: &A, received: &[u8], n_check: usize, b: u32) -> Vec<u8> {
    (b..(b + n_check as u32))
        .map(|i| {
            let x = f.alpha(i);
            // Horner, big-endian: `received[0]` has the highest degree.
            received.iter().fold(0u8, |acc, &c| add(f.mul(acc, x), c))
        })
        .collect()
}

/// Check if all syndromes are zero (no errors detected).
fn all_zero(s: &[u8]) -> bool {
    s.iter().all(|&x| x == 0)
}

/// Berlekamp-Massey: find the shortest LFSR generating the syndrome sequence.
///
/// Returns `(Λ, L)` where `Λ` is the **error locator polynomial** in
/// **little-endian** form (`Λ[0] = 1`) and `L` is the number of errors found.
///
/// ## Background
///
/// Think of `S₁, S₂, …, S_{2t}` as the output of a linear feedback shift
/// register (LFSR). BM finds the shortest LFSR that generates that sequence.
/// The LFSR *connection polynomial* is `Λ(x)`.
///
/// If the codeword has `v ≤ t` errors with locator numbers `X₁, …, Xᵥ`:
///
/// ```text
/// Λ(x) = ∏_{k=1}^{v} (1 - X_k · x)
/// ```
///
/// The **roots** of `Λ` are `Xₖ⁻¹`.  These are found via Chien search.
///
/// ## Algorithm
///
/// ```text
/// C = [1], B = [1], L = 0, x_shift = 1, b = 1
///
/// for n = 0 to 2t-1:
///     d = S[n] XOR ∑_{j=1}^{L} C[j] · S[n-j]   ← discrepancy
///
///     if d == 0:
///         x_shift += 1
///     elif 2L ≤ n:
///         T = C.clone()
///         C = C XOR (d/b) · x^{x_shift} · B
///         L = n + 1 - L;  B = T;  b = d;  x_shift = 1
///     else:
///         C = C XOR (d/b) · x^{x_shift} · B
///         x_shift += 1
/// ```
fn berlekamp_massey<A: Arithmetic>(f: &A, syndromes: &[u8]) -> (Vec<u8>, usize) {
    let two_t = syndromes.len();

    let mut c = vec![1u8]; // current locator (LE)
    let mut b = vec![1u8]; // previous locator (LE)
    let mut big_l: usize = 0;
    let mut x: usize = 1;
    let mut b_scale: u8 = 1;

    for n in 0..two_t {
        // Discrepancy: d = S[n] + ∑_{j=1}^{L} C[j]·S[n-j]
        let mut d = syndromes[n];
        for j in 1..=big_l {
            if j < c.len() && n >= j {
                d ^= f.mul(c[j], syndromes[n - j]);
            }
        }

        if d == 0 {
            x += 1;
        } else if 2 * big_l <= n {
            let t_save = c.clone();

            let scale = f.div(d, b_scale);
            let shifted_len = x + b.len();
            if c.len() < shifted_len {
                c.resize(shifted_len, 0);
            }
            for (k, &bk) in b.iter().enumerate() {
                c[x + k] ^= f.mul(scale, bk);
            }

            big_l = n + 1 - big_l;
            b = t_save;
            b_scale = d;
            x = 1;
        } else {
            let scale = f.div(d, b_scale);
            let shifted_len = x + b.len();
            if c.len() < shifted_len {
                c.resize(shifted_len, 0);
            }
            for (k, &bk) in b.iter().enumerate() {
                c[x + k] ^= f.mul(scale, bk);
            }
            x += 1;
        }
    }

    (c, big_l)
}

/// Compute the inverse locator for byte position `p` in a codeword of length `n`.
///
/// In the big-endian codeword polynomial, position `p` has degree `n-1-p`.
/// The locator number is `Xₚ = α^{n-1-p}`, so its inverse is:
///
/// ```text
/// Xₚ⁻¹ = α^{-(n-1-p)} = α^{(p + 256 - n) mod 255}
/// ```
///
/// Special cases:
/// - `p = 0` (first byte, highest degree): `Xₚ⁻¹ = α^{256-n mod 255}`
/// - `p = n-1` (last byte, degree 0): `Xₚ⁻¹ = α^{255 mod 255} = α⁰ = 1`
///
/// This formula is used identically in both Chien search and Forney.
#[inline]
fn inv_locator<A: Arithmetic>(f: &A, p: usize, n: usize) -> u8 {
    let exp = (p + 256 - n) % 255;
    f.alpha(exp as u32)
}

/// Chien Search: find which positions are error locations.
///
/// Position `p` is an error location if `Λ(Xₚ⁻¹) = 0`, i.e. if `Xₚ⁻¹` is
/// a root of `Λ`.  We check all `n` positions using `inv_locator(p, n)`.
///
/// ## Return
///
/// Sorted list of error positions `p` (0-indexed, big-endian).
/// If the count of found positions differs from `degree(Λ)`, the codeword is
/// unrecoverable (Chien found fewer roots than expected).
fn chien_search<A: Arithmetic>(f: &A, lambda: &[u8], n: usize) -> Vec<usize> {
    let mut positions = Vec::new();

    for p in 0..n {
        let xi_inv = inv_locator(f, p, n);
        if eval_le(f, lambda, xi_inv) == 0 {
            positions.push(p);
        }
    }

    positions
}

/// Forney Algorithm: compute error magnitudes from positions.
///
/// Given error positions `{p₁, …, pᵥ}`, XOR-ing each received byte with
/// its magnitude recovers the original.
///
/// ## The three polynomials
///
/// **Syndrome polynomial** `S(x)` (little-endian):
/// ```text
/// S(x) = S₁ + S₂x + … + S_{2t}x^{2t-1}
/// ```
///
/// **Error evaluator** `Ω(x) = (S(x) · Λ(x)) mod x^{2t}` (little-endian).
/// Truncating to `2t` terms removes the high-degree part.
///
/// **Forney formula** for position `p` with locator `Xₚ = α^{n-1-p}`, for a
/// syndrome sequence built from consecutive roots starting at `α^b`:
/// ```text
/// eₚ = Xₚ^{1-b} · Ω(Xₚ⁻¹) / Λ'(Xₚ⁻¹)
/// ```
///
/// The `Xₚ^{1-b}` factor is the general Forney correction for an arbitrary
/// root base `b` (see e.g. the Forney algorithm article's generalized
/// formula). At `b=1` — this crate's original, only-ever-used convention —
/// the exponent `1-b` is `0`, so `Xₚ^{1-b} = 1` and the factor silently
/// disappears: this is why the original, uncorrected formula (no `Xₚ`
/// factor at all) was correct for every pre-existing test in this crate,
/// all of which exercise only the implicit `b=1` default. QR Code's `b=0`
/// convention makes the exponent `1-b = 1`, so the factor becomes `Xₚ`
/// itself (the *forward* locator, not its inverse) and is no longer a
/// silent no-op — omitting it produces a value that looks like a magnitude
/// but is off by a factor of `Xₚ`, silently corrupting the "corrected"
/// output instead of raising `TooManyErrors` (caught during this crate's own
/// b=0 corruption-recovery tests, not by inspection alone).
///
/// ## Formal derivative in characteristic 2
///
/// `Λ'(x)` keeps only the odd-indexed coefficients of `Λ`, each reduced in
/// degree by 1 (even terms vanish because `j·Λⱼ = 0` for even `j` in char 2):
///
/// ```text
/// Λ'(x) = Λ₁ + Λ₃x² + Λ₅x⁴ + …
/// ```
///
/// So `Λ'[k] = Λ[k+1]` when `k+1` is odd (k is even), else `0`.
fn forney<A: Arithmetic>(
    f: &A,
    lambda: &[u8],
    syndromes: &[u8],
    positions: &[usize],
    n: usize,
    b: u32,
) -> Result<Vec<u8>, RSError> {
    let two_t = syndromes.len();

    // S(x) in LE: S[0] = S₁, S[1] = S₂, …
    let s_poly: Vec<u8> = syndromes.to_vec();

    // Ω(x) = S(x) · Λ(x) mod x^{2t}: keep only the first 2t coefficients.
    let mut omega_full = vec![0u8; s_poly.len() + lambda.len()];
    for (i, &si) in s_poly.iter().enumerate() {
        for (j, &lj) in lambda.iter().enumerate() {
            omega_full[i + j] ^= f.mul(si, lj);
        }
    }
    let omega: Vec<u8> = omega_full.into_iter().take(two_t).collect();

    // Formal derivative Λ'(x) in char 2.
    // Λ'[k] = Λ[k+1] if k+1 is odd (i.e. k is even), else 0.
    let mut lambda_prime = vec![0u8; lambda.len().saturating_sub(1)];
    for (j, &lj) in lambda.iter().enumerate() {
        if j % 2 == 1 {
            // j is odd → contributes to Λ'[j-1]
            let out_idx = j - 1;
            if out_idx < lambda_prime.len() {
                lambda_prime[out_idx] ^= lj;
            }
        }
    }

    // Compute each error magnitude using the inverse locator.
    let mut magnitudes = Vec::with_capacity(positions.len());
    for &pos in positions {
        let xi_inv = inv_locator(f, pos, n);

        let omega_val = eval_le(f, &omega, xi_inv);
        let lambda_prime_val = eval_le(f, &lambda_prime, xi_inv);

        if lambda_prime_val == 0 {
            return Err(RSError::TooManyErrors);
        }

        let mut mag = f.div(omega_val, lambda_prime_val);

        // General Forney correction factor Xₚ^{1-b}. At b=1 the exponent is 0
        // (Xₚ^0 = 1), a no-op that exactly reproduces this crate's original
        // b=1-only formula. At b=0 (QR Code's convention) the exponent is 1,
        // so this multiplies by the forward locator Xₚ = α^{n-1-p} itself —
        // NOT its inverse `xi_inv` computed above.
        if b != 1 {
            let exponent = (((n - 1 - pos) as i64) * (1i64 - b as i64)).rem_euclid(255) as u32;
            let correction = f.alpha(exponent);
            mag = f.mul(mag, correction);
        }

        magnitudes.push(mag);
    }

    Ok(magnitudes)
}

/// Decode a received Reed-Solomon codeword, correcting up to `t = n_check/2` errors.
///
/// ## Pipeline
///
/// ```text
/// received
///    │
///    ▼ Step 1: Compute syndromes S₁ … S_{n_check}
///    │         all zero? → no errors, return message bytes directly
///    │
///    ▼ Step 2: Berlekamp-Massey → error locator Λ(x), error count L
///    │         L > t? → TooManyErrors
///    │
///    ▼ Step 3: Chien search → error positions {p₁, …, pᵥ}
///    │         |positions| ≠ L? → TooManyErrors
///    │
///    ▼ Step 4: Forney → error magnitudes {e₁, …, eᵥ}
///    │
///    ▼ Step 5: Correct: received[pₖ] XOR= eₖ
///    │
///    ▼ Return first k = len - n_check bytes (strip check bytes)
/// ```
pub fn decode(received: &[u8], n_check: usize) -> Result<Vec<u8>, RSError> {
    if n_check == 0 || !n_check.is_multiple_of(2) {
        return Err(RSError::InvalidInput(format!(
            "n_check must be a positive even number, got {n_check}"
        )));
    }
    decode_with_base(received, n_check, 1)
}

/// Decode a received Reed-Solomon codeword with an arbitrary root base `b`,
/// correcting up to `t = n_check/2` errors.
///
/// `decode(received, n_check)` is exactly `decode_with_base(received,
/// n_check, 1)` — this crate's default b=1 convention. QR Code's own RS codes
/// use `b=0`; decoding real QR codewords requires `decode_with_base(received,
/// n_check, 0)` to match the root base `qr-code`'s own `build_generator` uses.
///
/// Berlekamp-Massey and Chien search are unchanged and b-agnostic — they
/// only ever consume already-computed syndromes and the error-locator
/// polynomial, never a raw root index. Forney is *not* fully b-agnostic: its
/// magnitude formula needs a base-dependent correction factor `Xₚ^{1-b}`
/// that happens to vanish (become `1`) at this crate's original `b=1`
/// convention — which is why the plain, uncorrected formula was correct for
/// every pre-existing test — but not at `b=0`, so `forney` now takes `b`
/// explicitly (see its own doc comment).
///
/// Like `build_generator_with_base`, this does **not** require `n_check` to
/// be even (unlike the b=1-only `decode`) — QR Code's own ECC-per-block
/// table contains odd values (e.g. 7 for version 1 / ECC level L), and
/// `t = n_check/2` (integer division) is still well-defined and correct for
/// odd `n_check`.
pub fn decode_with_base(received: &[u8], n_check: usize, b: u32) -> Result<Vec<u8>, RSError> {
    if n_check == 0 {
        return Err(RSError::InvalidInput(
            "n_check must be a positive number, got 0".to_string(),
        ));
    }
    if received.len() < n_check {
        return Err(RSError::InvalidInput(format!(
            "received length {} < n_check {}",
            received.len(),
            n_check
        )));
    }

    let mut corrected = received.to_vec();
    correct_over(&Default11d, &mut corrected, n_check, b)?;
    corrected.truncate(received.len() - n_check);
    Ok(corrected)
}

/// Correct one codeword in place in a caller-chosen GF(2^8).
///
/// This is [`decode_with_base`] for formats whose field is not this crate's
/// `0x11D`: Data Matrix uses `Field::new(0x12D)` with `b = 1`.
///
/// Returns the number of bytes changed (0 for a clean codeword). On success
/// all `n_check` syndromes of `codeword` are zero: the result is checked, not
/// assumed, because damage beyond `n_check / 2` errors can steer the pipeline
/// to a result that is not a codeword at all. On failure `codeword` is left
/// untouched. Damage beyond capacity can also land within reach of a
/// *different* valid codeword; no Reed-Solomon decoder can detect that.
///
/// # Errors
///
/// [`RSError::InvalidInput`] if `n_check` is 0, `codeword` is shorter than
/// `n_check` or longer than 255, `b > 255`, or 2 does not generate the field
/// (for example `0x11B`); [`RSError::TooManyErrors`] if uncorrectable.
///
/// ```
/// use gf256::Field;
/// use reed_solomon::correct_in_field;
///
/// let field = Field::new(0x12D);
/// // The all-zero word is a codeword of every Reed-Solomon code.
/// let mut word = [0u8; 8];
/// word[3] = 0x5A;
/// assert_eq!(correct_in_field(&mut word, 5, 1, &field), Ok(1));
/// assert_eq!(word, [0u8; 8]);
/// ```
pub fn correct_in_field(
    codeword: &mut [u8],
    n_check: usize,
    b: u32,
    field: &Field,
) -> Result<usize, RSError> {
    if n_check == 0 || codeword.len() < n_check || codeword.len() > 255 || b > 255 {
        return Err(RSError::InvalidInput(format!(
            "codeword length {} with n_check {n_check} and base {b} is out of range",
            codeword.len()
        )));
    }
    // The multiplicative group has order 255 = 3 * 5 * 17. The pipeline needs
    // 2 to generate all of it, so no maximal proper divisor may give 1.
    let generates =
        field.power(2, 255) == 1 && [85, 51, 15].iter().all(|&e| field.power(2, e) != 1);
    if !generates {
        return Err(RSError::InvalidInput(format!(
            "2 does not generate GF(256) over {:#x}",
            field.primitive_polynomial
        )));
    }
    correct_over(field, codeword, n_check, b)
}

/// The decoding pipeline, shared by every field.
fn correct_over<A: Arithmetic>(
    f: &A,
    received: &mut [u8],
    n_check: usize,
    b: u32,
) -> Result<usize, RSError> {
    let t = n_check / 2;
    let n = received.len();

    // --- Step 1: Syndromes ---
    let synds = syndromes_over(f, received, n_check, b);

    if all_zero(&synds) {
        return Ok(0);
    }

    // --- Step 2: Berlekamp-Massey ---
    let (lambda, num_errors) = berlekamp_massey(f, &synds);

    if num_errors > t {
        return Err(RSError::TooManyErrors);
    }

    // --- Step 3: Chien Search ---
    let positions = chien_search(f, &lambda, n);

    if positions.len() != num_errors {
        return Err(RSError::TooManyErrors);
    }

    // --- Step 4: Forney ---
    let magnitudes = forney(f, &lambda, &synds, &positions, n, b)?;

    // --- Step 5: Apply corrections, and believe them only if they check out ---
    let mut corrected = received.to_vec();
    for (&pos, &mag) in positions.iter().zip(magnitudes.iter()) {
        corrected[pos] ^= mag;
    }
    if !all_zero(&syndromes_over(f, &corrected, n_check, b)) {
        return Err(RSError::TooManyErrors);
    }
    received.copy_from_slice(&corrected);
    Ok(num_errors)
}

/// Compute the error locator polynomial directly from syndromes.
///
/// Exposed as a public function for testing and for higher-level tools
/// (e.g. QR decoders) that may want to inspect the LFSR structure.
///
/// Returns `Λ(x)` in **little-endian** form, `Λ[0] = 1`.
pub fn error_locator(syndromes: &[u8]) -> Vec<u8> {
    let (lambda, _) = berlekamp_massey(&Default11d, syndromes);
    lambda
}

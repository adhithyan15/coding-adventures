//! # coding_adventures_vault_auth — VLT05
//!
//! ## What this crate does
//!
//! The pluggable **authentication** layer of the Vault stack.
//! Defines an `Authenticator` trait with implementations for the
//! factors needed across the reference targets:
//!
//! - **End-user password manager** wants password + TOTP +
//!   WebAuthn + passkeys + recovery key.
//! - **Machine-secrets store** wants AppRole + OIDC/JWT + IAM
//!   signed-request + Kubernetes service-account + mTLS.
//!
//! Both reduce to "verify a credential, emit an authenticated
//! session." VLT05 is the trait host; this PR ships two factors
//! (password + TOTP) and the trait machinery so apps can compose
//! more in.
//!
//! ## Two operating modes per factor
//!
//! Every factor has a `mode()` of either:
//!
//! - **`Mode::Gate`** — pass / fail, no key material contributed.
//!   Used by 2FA-style factors that prove possession but don't
//!   widen the unlock-key derivation set: TOTP, WebAuthn (when not
//!   in PRF mode), SMS-OTP, Duo push.
//! - **`Mode::Bind`** — contributes key material to the unlock
//!   derivation. Used by primary factors and bind-mode hardware:
//!   `Password` (the `key_contribution` is the Argon2id-derived
//!   tag), 1Password's "Secret Key", FIDO2-PRF, Shamir shares.
//!
//! Higher layers combine bind-mode contributions through
//! `combine_key_contributions(...)` — an HKDF-extract over the
//! ordered concatenation of contributions, with the vault-id as
//! the salt and a fixed `info` so the derivation is deterministic
//! given the same factor set.
//!
//! ## What's in this crate (v0.1)
//!
//! - `Authenticator` trait + `Mode` + `AuthAssertion`.
//! - `PasswordAuthenticator` (bind-mode) — Argon2id-derived tag is
//!   the key contribution; verify() compares constant-time against
//!   a stored Argon2id-derived verifier.
//! - `TotpAuthenticator` (gate-mode) — RFC 6238 (HOTP under
//!   HMAC-SHA-1/SHA-256/SHA-512, time-based counter), 6 digits,
//!   30-second period default. Verify accepts the current step ± 1
//!   by default; replay-rejection cache is the caller's
//!   responsibility (we provide `verify_at_time` so upper layers can
//!   pin the accepted step into a per-secret last-used record).
//!   `code_at`/`formatted_code_at` also make it usable as a
//!   *generator*, which is what a password manager displaying a
//!   stored seed's current code needs.
//! - `WebAuthnPrfAuthenticator` (bind-mode), per
//!   `code/specs/VLT-PM51-hardware-security-keys.md`. Wires the
//!   registration-time shape (relying-party id, credential id,
//!   stored COSE public key), a real `Ctap2Transport` boundary (VLT-
//!   PM51 slice 2), and, as of slice 3, real ECDSA P-256 assertion-
//!   signature verification: `verify()` performs a live CTAP2
//!   `GetAssertion` with the `hmac-secret` extension against whatever
//!   transport it was built with, checks the response's rpId hash,
//!   credential id, and user-presence flag, and cryptographically
//!   verifies the assertion signature over `authData ||
//!   SHA-256(challenge)` against the credential's registered P-256
//!   public key (via `ring`) before ever returning `Ok`. A COSE key
//!   naming an unsupported type/curve is reported via
//!   `AuthError::Unimplemented` at construction time — the only
//!   remaining case where this authenticator admits a real capability
//!   gap rather than a verification failure. See VLT-PM51 §6/§7
//!   (slice 1), its hardware-transport section (slice 2), and its
//!   ECDSA section (slice 3) for the full reasoning.
//! - `combine_key_contributions(vault_id, factors)` —
//!   HKDF-Extract(salt = vault_id, ikm = ordered concat of bind-
//!   mode factor outputs, info = "VLT05/key/v1") → 32-byte unlock
//!   key.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use coding_adventures_argon2id::{argon2id, Options as ArgonOptions};
use coding_adventures_canonical_cbor::CborValue;
use coding_adventures_ct_compare::ct_eq;
use coding_adventures_hkdf::{hkdf, HashAlgorithm};
use coding_adventures_hmac::{hmac_sha1, hmac_sha256, hmac_sha512};
use coding_adventures_sha256::sha256;
use coding_adventures_zeroize::{Zeroize, Zeroizing};
use std::time::Duration;

// ─────────────────────────────────────────────────────────────────────
// 1. Trait + supporting types
// ─────────────────────────────────────────────────────────────────────

/// Operating mode of an authenticator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Gate mode — pass/fail, no key material contributed.
    Gate,
    /// Bind mode — contributes key material to the unlock
    /// derivation.
    Bind,
}

/// Successful authentication assertion.
///
/// `key_contribution` is `Some(bytes)` only when `mode == Bind`.
pub struct AuthAssertion {
    /// The factor's `kind()` string, copied for logging.
    pub kind: &'static str,
    /// Mode the factor was operating in.
    pub mode: Mode,
    /// Key material contributed by this factor — only present in
    /// bind mode. Wrapped in `Zeroizing` so it wipes on drop.
    pub key_contribution: Option<Zeroizing<Vec<u8>>>,
}

impl AuthAssertion {
    /// Return a credential-safe summary of this assertion.
    ///
    /// The summary reports only factor identity, mode, and whether bind-mode
    /// key material exists. It never exposes the key-contribution bytes.
    pub fn summary(&self) -> AuthAssertionSummary {
        AuthAssertionSummary {
            kind: self.kind,
            mode: self.mode,
            has_key_contribution: self.key_contribution.is_some(),
            key_contribution_len: self
                .key_contribution
                .as_ref()
                .map_or(0, |contribution| contribution.len()),
        }
    }
}

impl Drop for AuthAssertion {
    fn drop(&mut self) {
        if let Some(k) = self.key_contribution.as_mut() {
            k.zeroize();
        }
    }
}

/// Credential-safe read model for a successful authentication assertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthAssertionSummary {
    /// Stable factor kind, such as `"password"` or `"totp"`.
    pub kind: &'static str,
    /// Whether the factor was gate-only or contributed bind material.
    pub mode: Mode,
    /// Whether bind-mode key material is present.
    pub has_key_contribution: bool,
    /// Length of the key contribution, if present.
    pub key_contribution_len: usize,
}

impl AuthAssertionSummary {
    /// Return true when this summary represents a bind-mode factor with key material.
    pub fn contributes_key_material(&self) -> bool {
        self.mode == Mode::Bind && self.has_key_contribution && self.key_contribution_len > 0
    }
}

/// Aggregate read model for a set of successful authentication assertions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AuthAssertionSetSummary {
    /// Number of assertions in the set.
    pub assertion_count: usize,
    /// Number of gate-mode factors.
    pub gate_count: usize,
    /// Number of bind-mode factors.
    pub bind_count: usize,
    /// Number of bind-mode factors that carry key contribution bytes.
    pub key_contribution_count: usize,
    /// Total key-contribution byte length across bind-mode factors.
    pub total_key_contribution_len: usize,
    /// Number of assertions from the built-in password factor.
    pub password_count: usize,
    /// Number of assertions from the built-in TOTP factor.
    pub totp_count: usize,
    /// Number of assertions from extension factors.
    pub extension_count: usize,
    /// Bind-mode factors that did not carry key contribution bytes.
    pub missing_bind_contribution_count: usize,
    /// Gate-mode factors that unexpectedly carried key contribution bytes.
    pub unexpected_gate_contribution_count: usize,
}

impl AuthAssertionSetSummary {
    /// Return true if the assertion set has at least one bind-mode contribution.
    pub fn can_derive_unlock_key(&self) -> bool {
        self.key_contribution_count > 0 && self.total_key_contribution_len > 0
    }

    /// Return true if the assertion set contains both bind and gate factors.
    pub fn is_multi_factor(&self) -> bool {
        self.bind_count > 0 && self.gate_count > 0
    }

    /// Return true if extension factors beyond password/TOTP participated.
    pub fn has_extension_factors(&self) -> bool {
        self.extension_count > 0
    }

    /// Return true if factors obey gate/bind contribution invariants.
    pub fn is_contribution_consistent(&self) -> bool {
        self.missing_bind_contribution_count == 0 && self.unexpected_gate_contribution_count == 0
    }
}

/// Errors from any [`Authenticator`].
///
/// `Display` strings are sourced exclusively from this crate's
/// literals — never from input.
#[derive(Debug)]
pub enum AuthError {
    /// Wrong password / wrong TOTP code / wrong identity. Always
    /// fail-closed; we never reveal *which* condition failed.
    InvalidCredential,
    /// The credential is structurally malformed (e.g. TOTP code
    /// not exactly N digits).
    MalformedCredential,
    /// Constructor parameter validation failed.
    InvalidParameter {
        /// Static description of the bad parameter.
        what: &'static str,
    },
    /// Underlying KDF / HMAC / HKDF / random failure.
    Crypto,
    /// `combine_key_contributions` got an empty factor list.
    NoBindFactors,
    /// A capability this backend needs doesn't exist in this
    /// workspace yet. As of VLT-PM51 slice 3, `WebAuthnPrfAuthenticator`
    /// returns this only when the *registered* COSE public key names a
    /// key type or curve this crate has no verifier for (e.g. OKP/
    /// Ed25519, or an EC2 curve other than P-256) — reported at
    /// construction time, from `WebAuthnPrfAuthenticator::new`/
    /// `with_touch_timeout`, not from `verify()`. This is deliberately
    /// distinct from a forged or malformed assertion
    /// ([`AuthError::InvalidCredential`]): "this crate cannot verify
    /// this credential's algorithm at all" and "this signature is
    /// wrong" are different failures, and conflating them under one
    /// variant would hide a real capability gap behind what looks like
    /// a routine authentication failure (`vault-key-custody::
    /// TpmCustodian` uses the identical variant shape for a
    /// hardware-bound key custodian that is unconditionally
    /// unimplemented).
    Unimplemented {
        /// Static name of the backend that needs implementing.
        backend: &'static str,
    },
    /// No CTAP2 authenticator answered — none is plugged in, or more
    /// than one is and the transport can't disambiguate. Detected by
    /// cheap device enumeration, so a vault with no hardware key
    /// configured never blocks behind this on its normal unlock path.
    HardwareUnavailable,
    /// A CTAP2 authenticator was reached but did not confirm a
    /// physical touch (user presence) within the configured timeout.
    /// CTAP2-over-HID has no signal that reliably distinguishes an
    /// authenticator that was touched-and-declined from one that was
    /// simply never touched, so both surface here.
    HardwareTimeout,
    /// The transport reached a device but the CTAP2 exchange itself
    /// failed for a reason that is neither "no device" nor "no
    /// touch" — a HID I/O error, a malformed or unexpected CTAP2
    /// response, or a protocol-level refusal. `detail` is always a
    /// static classification, never bytes read from the device.
    HardwareTransport {
        /// Static classification of the transport failure.
        detail: &'static str,
    },
}

impl core::fmt::Display for AuthError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let s = match self {
            AuthError::InvalidCredential => "vault-auth: invalid credential",
            AuthError::MalformedCredential => "vault-auth: malformed credential",
            AuthError::InvalidParameter { what } => {
                return write!(f, "vault-auth: invalid parameter: {}", what);
            }
            AuthError::Crypto => "vault-auth: underlying cryptographic operation failed",
            AuthError::NoBindFactors => {
                "vault-auth: combine_key_contributions called with no bind-mode factors"
            }
            AuthError::Unimplemented { backend } => {
                return write!(
                    f,
                    "vault-auth: {} backend not yet implemented in this build",
                    backend
                );
            }
            AuthError::HardwareUnavailable => {
                "vault-auth: no hardware security key responded (none attached, or several are and the transport can't tell them apart)"
            }
            AuthError::HardwareTimeout => {
                "vault-auth: hardware security key did not confirm a touch within the timeout"
            }
            AuthError::HardwareTransport { detail } => {
                return write!(f, "vault-auth: hardware security key transport failed: {}", detail);
            }
        };
        write!(f, "{}", s)
    }
}

impl std::error::Error for AuthError {}

/// Pluggable authentication factor. Implementations: this crate
/// ships `PasswordAuthenticator` (bind) and `TotpAuthenticator`
/// (gate); follow-up PRs add WebAuthn / FIDO2-PRF / OPAQUE / OIDC
/// / mTLS / SMS / Duo / AppRole / AWS-STS / Kubernetes-SA / etc.
pub trait Authenticator {
    /// Stable string identifying the factor kind, e.g.
    /// `"password"`, `"totp"`, `"webauthn-prf"`.
    fn kind(&self) -> &'static str;

    /// Bind / gate.
    fn mode(&self) -> Mode;

    /// Verify the supplied `credential` against the factor's
    /// stored verifier. The credential is opaque bytes — for
    /// password it's the password text, for TOTP it's the 6-digit
    /// code as ASCII, for WebAuthn it's the assertion CBOR, etc.
    ///
    /// Returns an `AuthAssertion` on success. The shape of the
    /// assertion's `key_contribution` is factor-specific; bind-
    /// mode factors fill it, gate-mode leave it `None`.
    fn verify(&self, credential: &[u8]) -> Result<AuthAssertion, AuthError>;
}

/// Combine the key-material from bind-mode factors into a single
/// 32-byte unlock key.
///
/// `vault_id` is the per-vault salt — distinct vaults derive
/// distinct unlock keys from the same credential set. `factors`
/// is the ordered list of `AuthAssertion`s; only `Mode::Bind`
/// entries contribute. Empty list → [`AuthError::NoBindFactors`].
///
/// Returns `Zeroizing<[u8; 32]>` so the unlock key wipes on drop.
pub fn combine_key_contributions(
    vault_id: &[u8],
    factors: &[&AuthAssertion],
) -> Result<Zeroizing<[u8; 32]>, AuthError> {
    let mut ikm = Zeroizing::new(Vec::<u8>::new());
    for f in factors {
        if f.mode == Mode::Bind {
            if let Some(k) = f.key_contribution.as_ref() {
                ikm.extend_from_slice(k);
            }
        }
    }
    if ikm.is_empty() {
        return Err(AuthError::NoBindFactors);
    }
    let okm = hkdf(vault_id, &ikm, b"VLT05/key/v1", 32, HashAlgorithm::Sha256)
        .map_err(|_| AuthError::Crypto)?;
    if okm.len() != 32 {
        return Err(AuthError::Crypto);
    }
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(&okm);
    let mut okm_z = Zeroizing::new(okm);
    okm_z.zeroize();
    Ok(out)
}

/// Summarize successful authentication assertions without exposing credentials.
pub fn summarize_auth_assertions(factors: &[&AuthAssertion]) -> AuthAssertionSetSummary {
    let mut summary = AuthAssertionSetSummary {
        assertion_count: factors.len(),
        ..AuthAssertionSetSummary::default()
    };
    for assertion in factors {
        let assertion_summary = assertion.summary();
        match assertion_summary.mode {
            Mode::Gate => {
                summary.gate_count += 1;
                if assertion_summary.has_key_contribution {
                    summary.unexpected_gate_contribution_count += 1;
                }
            }
            Mode::Bind => {
                summary.bind_count += 1;
                if !assertion_summary.has_key_contribution {
                    summary.missing_bind_contribution_count += 1;
                }
            }
        }
        match assertion_summary.kind {
            "password" => summary.password_count += 1,
            "totp" => summary.totp_count += 1,
            _ => summary.extension_count += 1,
        }
        if assertion_summary.contributes_key_material() {
            summary.key_contribution_count += 1;
            summary.total_key_contribution_len += assertion_summary.key_contribution_len;
        }
    }
    summary
}

// ─────────────────────────────────────────────────────────────────────
// 2. PasswordAuthenticator
// ─────────────────────────────────────────────────────────────────────

/// Argon2id-backed password authenticator. Bind-mode: the derived
/// 32-byte tag is the `key_contribution` for the unlock derivation.
///
/// Construct with `with_verifier(...)` — i.e. you already
/// computed the Argon2id verifier at registration time and stored
/// `(salt, params, verifier)`. `verify(password)` re-derives and
/// constant-time-compares.
pub struct PasswordAuthenticator {
    salt: Vec<u8>,
    time_cost: u32,
    memory_cost: u32,
    parallelism: u32,
    /// Stored Argon2id output (the verifier).
    verifier: Vec<u8>,
}

impl PasswordAuthenticator {
    /// Build with the four pieces persisted at registration time.
    pub fn with_verifier(
        salt: Vec<u8>,
        time_cost: u32,
        memory_cost: u32,
        parallelism: u32,
        verifier: Vec<u8>,
    ) -> Result<Self, AuthError> {
        if salt.len() < 8 {
            return Err(AuthError::InvalidParameter {
                what: "salt < 8 bytes",
            });
        }
        if verifier.is_empty() {
            return Err(AuthError::InvalidParameter {
                what: "verifier empty",
            });
        }
        if time_cost == 0 || memory_cost < 8 || parallelism == 0 {
            return Err(AuthError::InvalidParameter {
                what: "Argon2id parameters too small",
            });
        }
        Ok(Self {
            salt,
            time_cost,
            memory_cost,
            parallelism,
            verifier,
        })
    }

    /// Helper: derive a verifier at registration time. Caller
    /// stores `(salt, params, verifier)` and later passes them to
    /// `with_verifier`.
    pub fn derive_verifier(
        password: &[u8],
        salt: &[u8],
        time_cost: u32,
        memory_cost: u32,
        parallelism: u32,
        tag_length: u32,
    ) -> Result<Vec<u8>, AuthError> {
        let opts = ArgonOptions {
            key: None,
            associated_data: None,
            version: None,
        };
        argon2id(
            password,
            salt,
            time_cost,
            memory_cost,
            parallelism,
            tag_length,
            &opts,
        )
        .map_err(|_| AuthError::Crypto)
    }
}

impl Authenticator for PasswordAuthenticator {
    fn kind(&self) -> &'static str {
        "password"
    }
    fn mode(&self) -> Mode {
        Mode::Bind
    }
    fn verify(&self, credential: &[u8]) -> Result<AuthAssertion, AuthError> {
        if credential.is_empty() {
            return Err(AuthError::MalformedCredential);
        }
        let opts = ArgonOptions {
            key: None,
            associated_data: None,
            version: None,
        };
        let candidate = argon2id(
            credential,
            &self.salt,
            self.time_cost,
            self.memory_cost,
            self.parallelism,
            self.verifier.len() as u32,
            &opts,
        )
        .map_err(|_| AuthError::Crypto)?;
        if !ct_eq(&candidate, &self.verifier) {
            // Wipe the candidate before returning — even on failure.
            let mut c = Zeroizing::new(candidate);
            c.zeroize();
            return Err(AuthError::InvalidCredential);
        }
        // Success: the tag IS our key contribution. Move it into
        // the assertion wrapped in Zeroizing.
        let mut k = Zeroizing::new(candidate);
        // Defensive — make sure it's non-empty.
        if k.is_empty() {
            k.zeroize();
            return Err(AuthError::Crypto);
        }
        Ok(AuthAssertion {
            kind: "password",
            mode: Mode::Bind,
            key_contribution: Some(k),
        })
    }
}

// ─────────────────────────────────────────────────────────────────────
// 3. TotpAuthenticator (RFC 6238)
// ─────────────────────────────────────────────────────────────────────
//
// HOTP per RFC 4226: code = truncate(HMAC-H(secret, counter)) mod 10^digits
// TOTP per RFC 6238: counter = floor((unix_time - T0) / period)
//
// RFC 6238 §1.2 names three HMAC variants — SHA-1, SHA-256, and
// SHA-512 — and its Appendix B publishes test vectors for all
// three. SHA-1 is what every authenticator app on the planet
// defaults to, but "default" is not "only": a stored seed carries
// its algorithm with it, so a verifier or generator that assumed
// SHA-1 would silently produce plausible, wrong digits for the
// other two. `TotpAlgorithm` therefore has no `Default` impl and
// the constructor takes it explicitly.

/// HMAC hash underlying one TOTP secret, per RFC 6238 §1.2.
///
/// There is deliberately no `Default`. Six wrong digits look exactly
/// like six right ones, so the one parameter that decides which is
/// which is never chosen on a caller's behalf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotpAlgorithm {
    /// HMAC-SHA-1. The RFC 6238 default and the near-universal choice.
    Sha1,
    /// HMAC-SHA-256.
    Sha256,
    /// HMAC-SHA-512.
    Sha512,
}

impl TotpAlgorithm {
    /// Compute the HMAC of `message` under `key` for this algorithm.
    ///
    /// The three hashes have different output widths (20, 32, and 64
    /// bytes), so the tag is returned as a `Vec` and the dynamic
    /// truncation below indexes it by its actual length rather than
    /// by a hard-wired 20.
    ///
    /// Each arm copies the fixed-size array into the returned
    /// `Zeroizing` buffer and then wipes the array. Writing this as
    /// `hmac_sha1(...)?.into()` would be shorter and would leave a
    /// live authentication tag on the stack: `into()` *copies* into a
    /// fresh allocation, so the `Zeroizing` wrapper would own the
    /// second copy while the first went out of scope untouched. From
    /// a TOTP tag an observer reads the code directly, so the copy
    /// that nobody wipes is the one that matters.
    fn mac(self, key: &[u8], message: &[u8]) -> Result<Zeroizing<Vec<u8>>, AuthError> {
        fn take<const N: usize>(tag: Result<[u8; N], impl Sized>) -> Result<Vec<u8>, AuthError> {
            let mut tag = tag.map_err(|_| AuthError::Crypto)?;
            let owned = tag.to_vec();
            tag.zeroize();
            Ok(owned)
        }
        let tag = match self {
            Self::Sha1 => take(hmac_sha1(key, message))?,
            Self::Sha256 => take(hmac_sha256(key, message))?,
            Self::Sha512 => take(hmac_sha512(key, message))?,
        };
        Ok(Zeroizing::new(tag))
    }
}

/// RFC 6238 TOTP authenticator. Gate-mode (no key contribution).
pub struct TotpAuthenticator {
    secret: Zeroizing<Vec<u8>>,
    /// HMAC hash the seed was provisioned under.
    algorithm: TotpAlgorithm,
    /// Time step in seconds (RFC 6238 default 30).
    period: u64,
    /// Number of digits in the code (typically 6 or 8).
    digits: u32,
    /// Number of time-step skew the verifier accepts on each side
    /// (default 1 — accept current ± 1 step).
    window: u32,
}

impl TotpAuthenticator {
    /// Build a TOTP authenticator. `digits` must be in 4..=10.
    pub fn new(
        secret: impl Into<Vec<u8>>,
        algorithm: TotpAlgorithm,
        period: u64,
        digits: u32,
        window: u32,
    ) -> Result<Self, AuthError> {
        let secret: Zeroizing<Vec<u8>> = Zeroizing::new(secret.into());
        if secret.is_empty() {
            return Err(AuthError::InvalidParameter {
                what: "TOTP secret empty",
            });
        }
        if period == 0 {
            return Err(AuthError::InvalidParameter {
                what: "TOTP period 0",
            });
        }
        if !(4..=10).contains(&digits) {
            return Err(AuthError::InvalidParameter {
                what: "TOTP digits must be 4..=10",
            });
        }
        Ok(Self {
            secret,
            algorithm,
            period,
            digits,
            window,
        })
    }

    /// Number of digits this authenticator's codes are rendered in.
    pub const fn digits(&self) -> u32 {
        self.digits
    }

    /// Compute the TOTP code at the given UNIX time (seconds).
    /// Useful for testing and replay-cache integration.
    pub fn code_at(&self, unix_time_sec: u64) -> Result<u32, AuthError> {
        let counter = unix_time_sec / self.period;
        self.code_at_counter(counter)
    }

    /// Render the TOTP code at the given UNIX time as the decimal
    /// string a person actually types, zero-padded to `digits`.
    ///
    /// Padding is not cosmetic. Roughly one code in ten has a leading
    /// zero, and `042311` and `42311` are different strings to paste;
    /// only one of them is the code. Returning the integer and
    /// letting each caller remember to pad is an invitation for one
    /// of them to forget, so the padding lives here.
    ///
    /// The result is wipe-on-drop because it is a live credential.
    pub fn formatted_code_at(&self, unix_time_sec: u64) -> Result<Zeroizing<String>, AuthError> {
        let code = self.code_at(unix_time_sec)?;
        Ok(Zeroizing::new(format!(
            "{code:0width$}",
            width = self.digits as usize
        )))
    }

    /// Seconds until the step containing `unix_time_sec` ends.
    ///
    /// Always in `1..=period`: at the first second of a step the
    /// answer is the whole period, and it is never `0`, because a
    /// code with zero seconds left has already been replaced by the
    /// next one — "0 seconds remaining" would describe a code this
    /// function's caller was never given.
    pub const fn remaining_seconds(&self, unix_time_sec: u64) -> u64 {
        self.period - (unix_time_sec % self.period)
    }

    fn code_at_counter(&self, counter: u64) -> Result<u32, AuthError> {
        let counter_be = counter.to_be_bytes();
        let mac = self.algorithm.mac(&self.secret, &counter_be)?;
        // Dynamic truncation — RFC 4226 §5.3. The offset comes from
        // the low nibble of the *last* byte, which is byte 19 for
        // SHA-1 and 31/63 for the wider hashes; RFC 6238's reference
        // implementation indexes from the end for exactly this
        // reason, so the four bytes it selects always exist.
        //
        // Both lookups are checked rather than indexed. A nibble is
        // at most 15, and the narrowest tag here is 20 bytes, so a
        // panic is unreachable today — but "unreachable" rests on a
        // fact about three hash functions declared in another crate,
        // and this function cannot see it. A `Crypto` error costs
        // nothing and turns a future 4-byte digest from a panic in a
        // password manager into a refusal.
        let last = *mac.last().ok_or(AuthError::Crypto)?;
        let offset = (last & 0x0F) as usize;
        let window: [u8; 4] = mac
            .get(offset..offset + 4)
            .ok_or(AuthError::Crypto)?
            .try_into()
            .map_err(|_| AuthError::Crypto)?;
        let bin = ((window[0] as u32 & 0x7F) << 24)
            | ((window[1] as u32) << 16)
            | ((window[2] as u32) << 8)
            | (window[3] as u32);
        // The modulus is computed in u64, not u32. `digits` is
        // permitted up to 10 and 10^10 is 10_000_000_000, which
        // exceeds u32::MAX — `10u32.pow(10)` panics in a debug build
        // and wraps in a release one. `bin` is only 31 bits, so for
        // digits 10 the modulus is a no-op, which is the correct
        // answer and now also a reachable one.
        let modulus = 10u64.pow(self.digits);
        Ok((u64::from(bin) % modulus) as u32)
    }

    /// Verify a code at a specific UNIX time, applying the
    /// configured `window` (accept current ± window steps). Returns
    /// the matched step counter on success (so the caller can
    /// store-and-reject-replays at a higher layer); returns
    /// `InvalidCredential` if no step in the window matches.
    pub fn verify_at_time(&self, code: u32, unix_time_sec: u64) -> Result<u64, AuthError> {
        let center = unix_time_sec / self.period;
        let w = self.window as i64;
        for d in -w..=w {
            let counter = match (center as i64).checked_add(d) {
                Some(c) if c >= 0 => c as u64,
                _ => continue,
            };
            let cand = self.code_at_counter(counter)?;
            // Constant-time compare of the digits-as-bytes
            // representations to avoid timing leaks across
            // off-by-one matches.
            let cand_bytes = cand.to_be_bytes();
            let code_bytes = code.to_be_bytes();
            if ct_eq(&cand_bytes, &code_bytes) {
                return Ok(counter);
            }
        }
        Err(AuthError::InvalidCredential)
    }
}

impl Authenticator for TotpAuthenticator {
    fn kind(&self) -> &'static str {
        "totp"
    }
    fn mode(&self) -> Mode {
        Mode::Gate
    }
    /// Verifies a TOTP code against the *current* UNIX time
    /// (`SystemTime::now()`). Caller-supplied time is available
    /// via `verify_at_time`.
    ///
    /// `credential` is the ASCII-decimal code, e.g. `b"123456"`.
    fn verify(&self, credential: &[u8]) -> Result<AuthAssertion, AuthError> {
        let s = core::str::from_utf8(credential).map_err(|_| AuthError::MalformedCredential)?;
        if s.len() != self.digits as usize {
            return Err(AuthError::MalformedCredential);
        }
        let code: u32 = s.parse().map_err(|_| AuthError::MalformedCredential)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| AuthError::Crypto)?
            .as_secs();
        let _step = self.verify_at_time(code, now)?;
        Ok(AuthAssertion {
            kind: "totp",
            mode: Mode::Gate,
            key_contribution: None,
        })
    }
}

// ─────────────────────────────────────────────────────────────────────
// 4. Ctap2Transport — the hardware I/O boundary (VLT-PM51 slice 2)
// ─────────────────────────────────────────────────────────────────────
//
// `WebAuthnPrfAuthenticator::verify()` needs to obtain a live CTAP2
// `GetAssertion` (with the `hmac-secret` extension) from a physical
// FIDO2 authenticator. This crate does not talk to USB HID devices
// itself — `vault-auth` is the trust-sensitive KDF/authentication
// crate every other factor in this file lives in, and giving it a
// native, hardware-touching dependency (`ctap-hid-fido2` + `hidapi`)
// would mean every consumer of `PasswordAuthenticator`/
// `TotpAuthenticator` also inherits that dependency's build and
// runtime footprint whether or not it ever plugs in a hardware key.
//
// So the boundary is a trait, not a concrete transport:
// `Ctap2Transport` is "however we talk to a physical authenticator,"
// and the real `hidapi`-backed implementation lives in the sibling
// crate `coding_adventures_vault_webauthn_ctap2_hid` — the same split
// `VLT-PM48` already uses for the local agent (a protocol crate plus
// a separate transport/host crate). Tests in this crate use a small
// in-process fake instead of real hardware.

/// A request for a live CTAP2 `GetAssertion` with the `hmac-secret`
/// extension, addressed to one specific registered credential.
pub struct Ctap2AssertionRequest<'a> {
    /// Relying-party id the credential was registered under.
    pub relying_party_id: &'a str,
    /// The credential id from registration — tells the authenticator
    /// which credential to assert with.
    pub credential_id: &'a [u8],
    /// Raw challenge bytes for this specific attempt — analogous to
    /// WebAuthn's `challenge`. The transport hashes this itself to
    /// form the assertion's signed clientDataHash-equivalent (this
    /// crate has no browser and therefore no `clientDataJSON` to
    /// build; a native CTAP2 caller signs over a hash of the
    /// challenge directly, the same simplification `ctap-hid-fido2`
    /// itself makes). Freshness here protects the eventual signature
    /// check; it deliberately does **not** feed the
    /// `hmac_secret_salt` below, which must stay fixed across
    /// attempts (see [`WebAuthnPrfAuthenticator::verify`]).
    pub challenge: [u8; 32],
    /// The `hmac-secret` salt. Fixed per registered credential so the
    /// authenticator derives the *same* secret on every unlock —
    /// `PasswordAuthenticator`'s Argon2id tag has the identical
    /// same-input-same-output property, and `combine_key_
    /// contributions`'s stability depends on it here too.
    pub hmac_secret_salt: [u8; 32],
    /// Upper bound on how long to wait for the physical touch / user
    /// presence check before giving up.
    pub touch_timeout: Duration,
}

/// A live CTAP2 `GetAssertion` response, transport-agnostic.
pub struct Ctap2AssertionResponse {
    /// SHA-256(relying_party_id) as reported inside the
    /// authenticator's signed `authData`.
    pub rpid_hash: [u8; 32],
    /// The credential id the authenticator actually asserted with.
    pub credential_id: Vec<u8>,
    /// Whether `authData`'s flags report user presence — a physical
    /// touch happened for this specific assertion.
    pub user_present: bool,
    /// Raw ECDSA signature over `authData || SHA-256(challenge)`.
    /// Kept so a future ECDSA verifier has something to check;
    /// unused until then.
    pub signature: Vec<u8>,
    /// Raw `authData`, needed alongside the request's `challenge` to
    /// reconstruct the signed message once ECDSA lands.
    pub auth_data: Vec<u8>,
    /// The `hmac-secret` extension output when the authenticator
    /// honored the extension for this credential; `None` if it
    /// doesn't support `hmac-secret` at all.
    pub hmac_secret_output: Option<Zeroizing<Vec<u8>>>,
}

/// Errors from the CTAP2 transport boundary. Every variant is a
/// static classification — never bytes read from the device — for
/// the same reason every other `AuthError` avoids echoing input.
#[derive(Debug, Clone, Copy)]
pub enum Ctap2TransportError {
    /// No CTAP2 authenticator was found, or more than one was and the
    /// transport can't disambiguate. Detected via cheap enumeration —
    /// implementations must return this fast, without ever entering
    /// a blocking wait, so the software-only unlock path is never
    /// slowed down by "is there hardware plugged in?".
    NoDeviceAvailable,
    /// A device was reached but did not confirm user presence inside
    /// the request's `touch_timeout`.
    TouchTimedOut,
    /// The exchange reached a device but failed for a reason that
    /// isn't "no device" or "no touch" — a HID I/O error, a malformed
    /// or unexpected CTAP2 response, or a protocol-level refusal.
    Failed {
        /// Static description of what went wrong.
        detail: &'static str,
    },
}

/// The narrow boundary between [`WebAuthnPrfAuthenticator`]'s
/// verification logic and physical FIDO2 hardware I/O. See the
/// section comment above for why this is a trait rather than a
/// direct `ctap-hid-fido2` dependency of this crate.
pub trait Ctap2Transport {
    /// Perform a live CTAP2 `GetAssertion` with the `hmac-secret`
    /// extension for the credential named in `request`. May block —
    /// up to `request.touch_timeout` — while waiting for the
    /// physical touch; enumeration failing outright (no device found)
    /// must return fast rather than entering that wait.
    fn get_hmac_secret_assertion(
        &self,
        request: &Ctap2AssertionRequest<'_>,
    ) -> Result<Ctap2AssertionResponse, Ctap2TransportError>;
}

// ─────────────────────────────────────────────────────────────────────
// 4.5. ECDSA P-256 assertion-signature verification (VLT-PM51 slice 3)
// ─────────────────────────────────────────────────────────────────────
//
// The one primitive slices 1 and 2 both named as missing:
// `WebAuthnPrfAuthenticator::verify()` can obtain a real CTAP2
// assertion and check every structural property of the response, but
// cannot yet prove the assertion was actually produced by the
// registered credential's private key. That proof is an ECDSA
// signature over `authenticatorData || SHA-256(clientDataHash-
// equivalent)` under the credential's registered P-256 public key —
// see `code/specs/VLT-PM51-hardware-security-keys.md` §19/§20 for the
// full survey (which library, why `ring` over `p256`, exactly what
// bytes are signed — confirmed by reading `ctap-hid-fido2`'s own
// source rather than assumed) and §21 for the check-by-check design
// this section implements.
//
// Two pieces, kept as separate functions because they answer separate
// questions and fail in separate ways:
//
// 1. `parse_es256_cose_public_key` — decode the COSE_Key bytes
//    recorded at registration into the raw point `ring` verifies
//    against. Fails on malformed input (`InvalidParameter`) or on an
//    unsupported key type/curve (`Unimplemented` — a capability gap,
//    not bad input).
// 2. `verify_es256_signature` — the actual cryptographic check, via
//    `ring::signature::ECDSA_P256_SHA256_ASN1`. Fails exactly one way
//    (`InvalidCredential`) no matter *why* the signature doesn't
//    check out, for the same reason every other assertion check in
//    this file collapses its failures into one answer.

/// COSE key type (label `1`) value for "EC2" — an elliptic-curve key
/// carrying explicit `x`/`y` coordinates, per RFC 9053 §7.1.1. The
/// only key type [`parse_es256_cose_public_key`] accepts.
const COSE_KTY_EC2: u64 = 2;

/// COSE EC curve identifier (label `-1`) for P-256, per RFC 9053
/// §7.1.1 Table 20 / the IANA COSE Elliptic Curves registry. The only
/// curve [`parse_es256_cose_public_key`] accepts.
const COSE_CRV_P256: u64 = 1;

/// Uncompressed SEC1 point encoding of a P-256 public key —
/// `0x04 || X (32 bytes) || Y (32 bytes)` — the format `ring`'s ECDSA
/// verification expects its public key argument in.
type P256UncompressedPoint = [u8; 65];

/// Decode a COSE_Key (RFC 9053 §7) into the raw uncompressed SEC1
/// point [`verify_es256_signature`] checks a signature against,
/// accepting only an EC2/P-256 key — the only shape this
/// authenticator's registered credentials are expected to have.
///
/// ## Why this lives here and not in `canonical-cbor`
///
/// `canonical-cbor` decodes generic canonical CBOR; it has no notion
/// of COSE's key-type registry or of what any particular integer
/// label *means* once decoded (RFC 9053 §7's label assignments are
/// this crate's business, not a generic CBOR decoder's). Keeping the
/// interpretation here also means the one place that ever needs to
/// answer "is this a COSE key my ECDSA verifier understands" sits
/// right next to the verifier that consumes its answer.
///
/// ## What is checked, in order, and why each answer is what it is
///
/// - The bytes must decode as valid canonical CBOR (RFC 8949 §4.2.3).
///   Real CTAP2 authenticators emit COSE_Key structures in exactly
///   this canonical form — `canonical-cbor`'s own module doc already
///   names CTAP2/COSE/WebAuthn as its target ordering — so this is not
///   an extra restriction beyond what a real device would ever
///   produce; a failure here is genuinely malformed registration data
///   (`InvalidParameter`).
/// - The decoded value must be a CBOR map (`InvalidParameter` if not).
/// - `kty` (label `1`) must be `2` (EC2). Anything else — most
///   plausibly an OKP/Ed25519 key, which some CTAP2 authenticators
///   also support — is a capability gap, not malformed input: this
///   authenticator has never claimed to verify a key type other than
///   EC2, so it says so via [`AuthError::Unimplemented`], distinct
///   from [`AuthError::InvalidParameter`], the same way every other
///   refusal in this crate keeps "I cannot do this" separate from "you
///   gave me garbage."
/// - `crv` (label `-1`) must be `1` (P-256), for the identical reason
///   (`Unimplemented`, not `InvalidParameter`, for e.g. P-384/P-521).
/// - `x` (label `-2`) and `y` (label `-3`) must both be present and
///   each exactly 32 bytes. A P-256 EC2 key missing either coordinate,
///   or with a coordinate of the wrong length, is not a different
///   curve or key type — it is malformed data claiming to be a P-256
///   key (`InvalidParameter`).
///
/// ## What this function deliberately does not check
///
/// Whether `(x, y)` is actually a point on the P-256 curve. `ring`'s
/// own ECDSA verification path performs that check
/// (`verify_jacobian_point_is_on_the_curve`, confirmed by reading
/// `ring` 0.17.14's own source before relying on it, not assumed from
/// its docs) as an integral, non-panicking part of every `verify()`
/// call. Re-checking curve membership here would be exactly the kind
/// of hand-rolled elliptic-curve arithmetic this design avoided by
/// choosing an audited library in the first place — see VLT-PM51 §19.
fn parse_es256_cose_public_key(cose: &[u8]) -> Result<P256UncompressedPoint, AuthError> {
    let value = coding_adventures_canonical_cbor::decode(cose).map_err(|_| {
        AuthError::InvalidParameter {
            what: "public_key_cose is not valid canonical CBOR",
        }
    })?;
    let CborValue::Map(entries) = value else {
        return Err(AuthError::InvalidParameter {
            what: "public_key_cose is not a CBOR map (COSE_Key, RFC 9053 §7)",
        });
    };

    let mut kty: Option<u64> = None;
    let mut crv: Option<u64> = None;
    let mut x: Option<Vec<u8>> = None;
    let mut y: Option<Vec<u8>> = None;

    for (key, val) in entries {
        match (key, val) {
            (CborValue::Unsigned(1), CborValue::Unsigned(k)) => kty = Some(k),
            (CborValue::Negative(0), CborValue::Unsigned(c)) => crv = Some(c),
            (CborValue::Negative(1), CborValue::Bytes(b)) => x = Some(b),
            (CborValue::Negative(2), CborValue::Bytes(b)) => y = Some(b),
            // alg (label 3), kid (label 2), and any other COSE label
            // this authenticator has no use for. Ignored, not
            // rejected — a well-formed COSE key legitimately carries
            // more than the four labels this function needs.
            _ => {}
        }
    }

    if kty != Some(COSE_KTY_EC2) {
        return Err(AuthError::Unimplemented {
            backend: "COSE key type other than EC2 (WebAuthn PRF public key)",
        });
    }
    if crv != Some(COSE_CRV_P256) {
        return Err(AuthError::Unimplemented {
            backend: "COSE EC curve other than P-256 (WebAuthn PRF public key)",
        });
    }

    let x = x.ok_or(AuthError::InvalidParameter {
        what: "COSE key missing EC x-coordinate (label -2)",
    })?;
    let y = y.ok_or(AuthError::InvalidParameter {
        what: "COSE key missing EC y-coordinate (label -3)",
    })?;
    if x.len() != 32 || y.len() != 32 {
        return Err(AuthError::InvalidParameter {
            what: "COSE key x/y coordinate is not 32 bytes",
        });
    }

    let mut point = [0u8; 65];
    point[0] = 0x04;
    point[1..33].copy_from_slice(&x);
    point[33..65].copy_from_slice(&y);
    Ok(point)
}

/// Verify a WebAuthn/CTAP2 assertion signature — `der_signature`,
/// ASN.1 DER-encoded ECDSA, exactly the form CTAP2 authenticators
/// produce and `ctap-hid-fido2` passes through unmodified (confirmed
/// by reading its response-parsing source: the signature field is
/// copied through as opaque bytes, never reformatted) — over `message`
/// (`authenticatorData || clientDataHash-equivalent`), under the
/// registered credential's P-256 public key.
///
/// Uses `ring::signature::ECDSA_P256_SHA256_ASN1`: `ring` hashes
/// `message` with SHA-256 itself as part of verification (confirmed by
/// reading `ring`'s own source — `EcdsaVerificationAlgorithm::verify`
/// computes `digest::digest(self.digest_alg, msg)` before checking the
/// signature), so callers must pass the raw concatenation, never a
/// pre-hashed digest — hashing it again here would verify the wrong
/// message against a real signature and silently accept a signature
/// over a *different* wrong message, which is exactly the kind of bug
/// this crate's own design principles call out as worth getting
/// right rather than assuming.
///
/// Returns `Ok(())` only when the signature is valid for exactly this
/// message under exactly this public key. Every failure mode — wrong
/// key, wrong message, corrupted signature bytes, a public key that
/// isn't a valid curve point — comes back as the same
/// `Err(AuthError::InvalidCredential)`, deliberately not distinguished,
/// matching every other check in [`WebAuthnPrfAuthenticator::verify`].
fn verify_es256_signature(
    public_key_point: &P256UncompressedPoint,
    message: &[u8],
    der_signature: &[u8],
) -> Result<(), AuthError> {
    let key = ring::signature::UnparsedPublicKey::new(
        &ring::signature::ECDSA_P256_SHA256_ASN1,
        public_key_point.as_slice(),
    );
    key.verify(message, der_signature)
        .map_err(|_| AuthError::InvalidCredential)
}

// ─────────────────────────────────────────────────────────────────────
// 5. WebAuthnPrfAuthenticator (VLT-PM51)
// ─────────────────────────────────────────────────────────────────────
//
// A FIDO2 hardware security key (YubiKey and any other CTAP2-compliant
// authenticator — this is a standards-based factor, not a YubiKey-only
// one) can contribute key material to the unlock derivation through the
// CTAP2 `hmac-secret` extension, surfaced to browsers as the WebAuthn
// `prf` extension. `code/specs/VLT-PM51-hardware-security-keys.md`
// covers the full design and the reasoning behind every choice below;
// the short version:
//
// * This is a **bind-mode, additive, second factor** — exactly the same
//   shape `PasswordAuthenticator` already has, composed the same way
//   through `combine_key_contributions`. It never replaces the
//   passphrase path; VLT-PM51 §4 works through why an unlock-time
//   hardware requirement without a software fallback would violate
//   this product's existing "the CLI always works without the agent /
//   without a keychain" design language.
// * `verify()` performs real CTAP2 hardware I/O through whatever
//   `Ctap2Transport` this instance was built with, checks the rpId
//   hash, the credential id, and the user-presence flag, and then
//   cryptographically verifies the assertion signature (ECDSA P-256,
//   via `ring`) over `authData || SHA-256(challenge)` against the
//   credential's registered public key — see §4.5 above for the
//   verifier itself. Only a credential that passes every one of those
//   checks, including the signature, ever produces `Ok(...)`.
//   `hmac_secret_output` becomes the assertion's `key_contribution`
//   only once the signature has been proven to come from the
//   registered credential's private key — trusting it any earlier
//   would mean "a device plugged in, this credential id, physical
//   touch, and it returned *something*" stood in for a real proof,
//   which is exactly the shortcut slices 1 and 2 both refused to take.
//   A registered COSE key naming an unsupported type/curve is the one
//   remaining honest capability gap, reported via
//   `AuthError::Unimplemented` — `vault-key-custody::TpmCustodian`
//   makes the identical "say what's actually missing" call for a
//   still-fully-deferred custody provider.

/// FIDO2/WebAuthn hardware security key authenticator using the CTAP2
/// `hmac-secret` extension (WebAuthn's `prf` extension) as a bind-mode
/// unlock factor. Works with any CTAP2-compliant authenticator that
/// implements `hmac-secret` — YubiKey 5-series and many others, not a
/// vendor-specific integration.
///
/// See the module-level comment above and
/// `code/specs/VLT-PM51-hardware-security-keys.md`. `verify()` performs
/// real hardware I/O through its `Ctap2Transport`, checks the rpId
/// hash, credential id, and user-presence flag, and cryptographically
/// verifies the assertion signature (ECDSA P-256) against the
/// credential's registered public key before ever returning `Ok`. A
/// registered public key of an unsupported COSE key type/curve is
/// reported via [`AuthError::Unimplemented`] at construction time.
pub struct WebAuthnPrfAuthenticator {
    /// Relying-party id this credential was registered under (e.g.
    /// `"vault-pm"`). Bound into every real assertion's `authData` as
    /// `SHA-256(rpId)`; a mismatch there is what stops a credential
    /// registered for one vault from authenticating a different one.
    relying_party_id: String,
    /// Opaque credential id returned by the authenticator at
    /// registration time. Sent back to the authenticator to select
    /// which resident/non-resident credential to assert with.
    credential_id: Vec<u8>,
    /// COSE-encoded public key (`canonical-cbor`-shaped, RFC 8949
    /// §4.2.3) recorded at registration, kept verbatim so
    /// [`public_key_cose`](Self::public_key_cose) can hand back exactly
    /// what was stored. [`p256_public_key`](Self field, private) is the
    /// value actually used for verification, parsed from this once at
    /// construction time.
    public_key_cose: Vec<u8>,
    /// The registered credential's P-256 public key, as the
    /// uncompressed SEC1 point `ring`'s ECDSA verifier expects —
    /// parsed from `public_key_cose` once, at construction time, by
    /// [`parse_es256_cose_public_key`], so a malformed or unsupported
    /// registered key is rejected up front rather than on the first
    /// `verify()` call (and so `verify()` itself never re-parses CBOR
    /// on every attempt).
    p256_public_key: P256UncompressedPoint,
    /// However this instance talks to a physical authenticator. Real
    /// callers pass a `coding_adventures_vault_webauthn_ctap2_hid`
    /// transport; tests pass a small in-process fake.
    transport: Box<dyn Ctap2Transport + Send + Sync>,
    /// Upper bound on how long `verify()` waits for a physical touch.
    touch_timeout: Duration,
}

/// Default upper bound on how long [`WebAuthnPrfAuthenticator::verify`]
/// waits for a physical touch before giving up. FIDO2 authenticators
/// commonly enforce their own internal timeout in this neighborhood
/// for a `GetAssertion` request; this doesn't invent a new number, it
/// matches that ceiling.
pub const DEFAULT_TOUCH_TIMEOUT: Duration = Duration::from_secs(30);

/// Smallest touch timeout [`WebAuthnPrfAuthenticator::with_touch_timeout`]
/// accepts. Below one second there is no realistic window for a human
/// to react to a blinking device.
pub const MIN_TOUCH_TIMEOUT: Duration = Duration::from_secs(1);

/// Largest touch timeout [`WebAuthnPrfAuthenticator::with_touch_timeout`]
/// accepts. Above two minutes a caller almost certainly meant a
/// background job, not an interactive unlock waiting on a touch — and
/// `verify()`'s "clear, fast, non-hanging" failure mode for hardware
/// problems depends on this staying a bounded, human-scale wait.
pub const MAX_TOUCH_TIMEOUT: Duration = Duration::from_secs(120);

impl WebAuthnPrfAuthenticator {
    /// Build from the pieces a registration ceremony records
    /// (relying-party id, credential id, the credential's COSE public
    /// key) plus the transport this instance uses to reach hardware.
    /// Uses [`DEFAULT_TOUCH_TIMEOUT`]; use
    /// [`with_touch_timeout`](Self::with_touch_timeout) to override.
    pub fn new(
        relying_party_id: impl Into<String>,
        credential_id: impl Into<Vec<u8>>,
        public_key_cose: impl Into<Vec<u8>>,
        transport: impl Ctap2Transport + Send + Sync + 'static,
    ) -> Result<Self, AuthError> {
        Self::with_touch_timeout(
            relying_party_id,
            credential_id,
            public_key_cose,
            transport,
            DEFAULT_TOUCH_TIMEOUT,
        )
    }

    /// As [`new`](Self::new), with an explicit touch timeout in
    /// [`MIN_TOUCH_TIMEOUT`]..=[`MAX_TOUCH_TIMEOUT`].
    pub fn with_touch_timeout(
        relying_party_id: impl Into<String>,
        credential_id: impl Into<Vec<u8>>,
        public_key_cose: impl Into<Vec<u8>>,
        transport: impl Ctap2Transport + Send + Sync + 'static,
        touch_timeout: Duration,
    ) -> Result<Self, AuthError> {
        let relying_party_id = relying_party_id.into();
        let credential_id = credential_id.into();
        let public_key_cose = public_key_cose.into();
        if relying_party_id.is_empty() {
            return Err(AuthError::InvalidParameter {
                what: "relying_party_id is empty",
            });
        }
        if credential_id.is_empty() {
            return Err(AuthError::InvalidParameter {
                what: "credential_id is empty",
            });
        }
        if public_key_cose.is_empty() {
            return Err(AuthError::InvalidParameter {
                what: "public_key_cose is empty",
            });
        }
        // Parsed once, here, rather than on every `verify()` call: a
        // registered key this authenticator cannot verify (malformed
        // COSE, or a key type/curve other than EC2/P-256) is a
        // property of the registration, not of any particular unlock
        // attempt, so it belongs in constructor validation alongside
        // the empty-field checks above.
        let p256_public_key = parse_es256_cose_public_key(&public_key_cose)?;
        if touch_timeout < MIN_TOUCH_TIMEOUT || touch_timeout > MAX_TOUCH_TIMEOUT {
            return Err(AuthError::InvalidParameter {
                what: "touch_timeout outside MIN_TOUCH_TIMEOUT..=MAX_TOUCH_TIMEOUT",
            });
        }
        Ok(Self {
            relying_party_id,
            credential_id,
            public_key_cose,
            p256_public_key,
            transport: Box::new(transport),
            touch_timeout,
        })
    }

    /// The relying-party id this credential was registered under.
    pub fn relying_party_id(&self) -> &str {
        &self.relying_party_id
    }

    /// The opaque credential id recorded at registration.
    pub fn credential_id(&self) -> &[u8] {
        &self.credential_id
    }

    /// The COSE-encoded public key recorded at registration.
    pub fn public_key_cose(&self) -> &[u8] {
        &self.public_key_cose
    }

    /// The touch timeout this instance was built with.
    pub const fn touch_timeout(&self) -> Duration {
        self.touch_timeout
    }

    /// Domain-separated `hmac-secret` salt, derived from registration-
    /// time data only (rpId + credential id) — never from the
    /// per-attempt `credential` bytes `verify()` receives. Stable
    /// across every unlock attempt for the same registered hardware
    /// key, which is what makes the eventual `key_contribution`
    /// reproducible the same way `PasswordAuthenticator`'s Argon2id
    /// tag is reproducible for the same password.
    fn hmac_secret_salt(&self) -> [u8; 32] {
        let mut buf =
            Vec::with_capacity(self.relying_party_id.len() + self.credential_id.len() + 40);
        buf.extend_from_slice(b"VLT05/webauthn-prf/hmac-secret-salt/v1");
        buf.extend_from_slice(self.relying_party_id.as_bytes());
        buf.extend_from_slice(&self.credential_id);
        sha256(&buf)
    }
}

impl Authenticator for WebAuthnPrfAuthenticator {
    fn kind(&self) -> &'static str {
        "webauthn-prf"
    }
    fn mode(&self) -> Mode {
        Mode::Bind
    }

    /// Performs a live CTAP2 `GetAssertion` (with `hmac-secret`) via
    /// this instance's transport, using `credential` as caller-chosen
    /// challenge/context bytes — typically a fresh random nonce
    /// generated per unlock attempt, analogous to WebAuthn's
    /// `challenge`. This is the one authenticator in this crate where
    /// `credential` is *not* a password/code the caller already had;
    /// it's freshness material for the hardware round-trip `verify()`
    /// performs itself.
    ///
    /// Checks (in order): the credential bytes are non-empty; the
    /// transport reaches a device and gets an assertion within the
    /// configured touch timeout; the response's rpId hash matches
    /// `SHA-256(relying_party_id)`; the response's credential id
    /// matches the registered one; the response reports user
    /// presence; the response carries an `hmac-secret` output; and,
    /// finally, `response.signature` is a valid ECDSA P-256 signature
    /// over `response.auth_data || SHA-256(request.challenge)` under
    /// the registered credential's public key. Only a credential that
    /// passes every one of those — including the signature — ever
    /// produces `Ok(...)`; every failure among them (other than the
    /// transport-level and empty-credential cases, which get their own
    /// distinct variants) reports the same
    /// [`AuthError::InvalidCredential`], so a caller cannot learn from
    /// the error alone which specific check a forged or malformed
    /// response failed.
    fn verify(&self, credential: &[u8]) -> Result<AuthAssertion, AuthError> {
        if credential.is_empty() {
            return Err(AuthError::MalformedCredential);
        }
        let request = Ctap2AssertionRequest {
            relying_party_id: &self.relying_party_id,
            credential_id: &self.credential_id,
            // `credential` may be any length; collapse it to the
            // fixed 32 bytes `Ctap2AssertionRequest::challenge`
            // expects. The transport hashes this once more itself —
            // see that field's doc for why hashing it here too isn't
            // a correctness problem, only a naming one to get right.
            challenge: sha256(credential),
            hmac_secret_salt: self.hmac_secret_salt(),
            touch_timeout: self.touch_timeout,
        };
        let response =
            self.transport
                .get_hmac_secret_assertion(&request)
                .map_err(|err| match err {
                    Ctap2TransportError::NoDeviceAvailable => AuthError::HardwareUnavailable,
                    Ctap2TransportError::TouchTimedOut => AuthError::HardwareTimeout,
                    Ctap2TransportError::Failed { detail } => {
                        AuthError::HardwareTransport { detail }
                    }
                })?;

        let expected_rpid_hash = sha256(self.relying_party_id.as_bytes());
        if !ct_eq(&response.rpid_hash, &expected_rpid_hash) {
            return Err(AuthError::InvalidCredential);
        }
        if response.credential_id != self.credential_id {
            return Err(AuthError::InvalidCredential);
        }
        if !response.user_present {
            return Err(AuthError::InvalidCredential);
        }
        let hmac_secret_output = response
            .hmac_secret_output
            .ok_or(AuthError::InvalidCredential)?;

        // The one piece that turns "a device answered for this
        // credential id" into "the registered credential's private
        // key produced this": ECDSA P-256 verification of
        // `response.signature` over `response.auth_data ||
        // SHA-256(request.challenge)` — exactly the bytes a CTAP2
        // authenticator signs (confirmed against `ctap-hid-fido2`'s
        // own source, not assumed: it forms `clientDataHash` as
        // `SHA-256(challenge)` and signs `authData || clientDataHash`,
        // see VLT-PM51 §19/§21). `request.challenge` — not
        // `response`'s own bytes — is what's re-hashed here, because
        // it is this call's request, not anything the transport could
        // have substituted.
        let client_data_hash = sha256(&request.challenge);
        let mut signed_message =
            Vec::with_capacity(response.auth_data.len() + client_data_hash.len());
        signed_message.extend_from_slice(&response.auth_data);
        signed_message.extend_from_slice(&client_data_hash);
        verify_es256_signature(&self.p256_public_key, &signed_message, &response.signature)?;

        // Only now — after rpId, credential id, user presence, the
        // `hmac-secret` extension, and a real cryptographic signature
        // check have all passed — is `hmac_secret_output` trustworthy
        // enough to become key material. A defensive non-empty check
        // mirrors `PasswordAuthenticator::verify`'s identical guard on
        // its own tag: an empty contribution would silently widen
        // `combine_key_contributions`'s input by zero bytes rather
        // than failing loudly.
        if hmac_secret_output.is_empty() {
            return Err(AuthError::Crypto);
        }
        Ok(AuthAssertion {
            kind: "webauthn-prf",
            mode: Mode::Bind,
            key_contribution: Some(hmac_secret_output),
        })
    }
}

// ─────────────────────────────────────────────────────────────────────
// 6. Tests
// ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;

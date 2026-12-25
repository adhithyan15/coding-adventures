#!/usr/bin/env bash
# =============================================================================
# miri-gc-core.sh -- run gc-core's tests under Miri outside PR CI (#22809).
# =============================================================================
#
# `gc-core` is the collector every LANG backend links against, and it is full
# of raw-pointer work.  Miri (Rust's interpreter for unsafe code) checks those
# tests for undefined behaviour.  It is NOT part of per-PR CI (#22957).  It runs:
#
#   * here, on your machine, before you push a change that touches gc-core;
#   * on `main` only, from .github/workflows/iir-main-reconcile.yml.
#
# Usage:
#   code/scripts/miri-gc-core.sh
#
# Set CARGO_TARGET_DIR to build somewhere else (Miri output is large).
#
# Exit status: 0 pass, non-zero failure, 2 bad usage, 3 missing toolchain.
#
# Nothing is installed for you: if the pinned nightly or one of its components
# is absent, the script says which command to run and stops.

set -euo pipefail

if [[ $# -gt 0 ]]; then
  echo "usage: code/scripts/miri-gc-core.sh (no arguments)" >&2
  exit 2
fi

# The same dated nightly CI uses (code/specs/data/toolchain-pins.json).
MIRI_NIGHTLY="nightly-2026-11-10"

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

# A relative CARGO_TARGET_DIR means "relative to where you ran this", not to
# the workspace directory the script changes into below.
if [[ -n "${CARGO_TARGET_DIR:-}" && "$CARGO_TARGET_DIR" != /* ]]; then
  export CARGO_TARGET_DIR="$PWD/$CARGO_TARGET_DIR"
fi

# ── Pre-flight: rustup, the nightly, miri and rust-src ──────────────────────

missing() {
  echo "Error: $1" >&2
  echo "Install it with:" >&2
  echo "  rustup toolchain install ${MIRI_NIGHTLY} --component miri,rust-src" >&2
  exit 3
}

command -v rustup >/dev/null 2>&1 || missing "rustup not found in PATH (https://rustup.rs/)."

# Ask for the toolchain list first: `component list` on an absent toolchain
# may try to install it.
toolchains="$(rustup toolchain list)"
grep -q "^${MIRI_NIGHTLY}" <<<"$toolchains" ||
  missing "the pinned toolchain ${MIRI_NIGHTLY} is not installed."

components="$(rustup component list --toolchain "${MIRI_NIGHTLY}" --installed)"
grep -q '^miri' <<<"$components" ||
  missing "the miri component is not installed for ${MIRI_NIGHTLY}."
grep -q '^rust-src' <<<"$components" ||
  missing "the rust-src component is not installed for ${MIRI_NIGHTLY}."

# ── Run ─────────────────────────────────────────────────────────────────────

# Leaks are ignored, as in lang-runtime-safety.yml: the signal wanted here is
# undefined behaviour (bounds, use-after-free, aliasing, uninitialised reads).
export MIRIFLAGS="-Zmiri-ignore-leaks"
export CARGO_INCREMENTAL="0"
export RUST_BACKTRACE="1"

cd "${repo_root}/code/packages/rust"
cargo "+${MIRI_NIGHTLY}" miri test -p gc-core --no-fail-fast

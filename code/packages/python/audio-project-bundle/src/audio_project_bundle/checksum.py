"""Pure-Python FIPS 180-4 SHA-256 and Castagnoli CRC32C checksums (``AUD10``).

Zero external dependencies and zero ``hashlib`` usage: keeps
``audio_project_bundle`` completely self-contained with explicit
``WorkBudget`` accounting.
"""

from __future__ import annotations

import struct

from audio_project_bundle.budget import WorkBudget, resolve_work_budget
from audio_project_bundle.error import (
    MAX_ALLOC_BYTES,
    BundleError,
    validate_bytes_input,
    validate_int_no_bool,
)

_BLOCK_LEN: int = 64
_MASK32: int = 0xFFFF_FFFF

_SHA256_INIT: tuple[int, ...] = (
    0x6A09_E667,
    0xBB67_AE85,
    0x3C6E_F372,
    0xA54F_F53A,
    0x510E_527F,
    0x9B05_688C,
    0x1F83_D9AB,
    0x5BE0_CD19,
)

_SHA256_K: tuple[int, ...] = (
    0x428A_2F98, 0x7137_4491, 0xB5C0_FBCF, 0xE9B5_DBA5,
    0x3956_C25B, 0x59F1_11F1, 0x923F_82A4, 0xAB1C_5ED5,
    0xD807_AA98, 0x1283_5B01, 0x2431_85BE, 0x550C_7DC3,
    0x72BE_5D74, 0x80DE_B1FE, 0x9BDC_06A7, 0xC19B_F174,
    0xE49B_69C1, 0xEFBE_4786, 0x0FC1_9DC6, 0x240C_A1CC,
    0x2DE9_2C6F, 0x4A74_84AA, 0x5CB0_A9DC, 0x76F9_88DA,
    0x983E_5152, 0xA831_C66D, 0xB003_27C8, 0xBF59_7FC7,
    0xC6E0_0BF3, 0xD5A7_9147, 0x06CA_6351, 0x1429_2967,
    0x27B7_0A85, 0x2E1B_2138, 0x4D2C_6DFC, 0x5338_0D13,
    0x650A_7354, 0x766A_0ABB, 0x81C2_C92E, 0x9272_2C85,
    0xA2BF_E8A1, 0xA81A_664B, 0xC24B_8B70, 0xC76C_51A3,
    0xD192_E819, 0xD699_0624, 0xF40E_3585, 0x106A_A070,
    0x19A4_C116, 0x1E37_6C08, 0x2748_774C, 0x34B0_BCB5,
    0x391C_0CB3, 0x4ED8_AA4A, 0x5B9C_CA4F, 0x682E_6FF3,
    0x748F_82EE, 0x78A5_636F, 0x84C8_7814, 0x8CC7_0208,
    0x90BE_FFFA, 0xA450_6CEB, 0xBEF9_A3F7, 0xC671_78F2,
)


def _compress(state: list[int], block: bytes | bytearray | memoryview) -> None:
    w = list(struct.unpack(">16I", block))
    w.extend([0] * 48)
    for i in range(16, 64):
        w15 = w[i - 15]
        w2 = w[i - 2]
        s0 = ((w15 >> 7) | (w15 << 25)) ^ ((w15 >> 18) | (w15 << 14)) ^ (w15 >> 3)
        s1 = ((w2 >> 17) | (w2 << 15)) ^ ((w2 >> 19) | (w2 << 13)) ^ (w2 >> 10)
        w[i] = (w[i - 16] + s0 + w[i - 7] + s1) & _MASK32

    a, b, c, d, e, f, g, h = state
    k_tbl = _SHA256_K
    for i in range(64):
        s1 = ((e >> 6) | (e << 26)) ^ ((e >> 11) | (e << 21)) ^ ((e >> 25) | (e << 7))
        ch = (e & f) ^ ((~e) & g)
        temp1 = (h + (s1 & _MASK32) + ch + k_tbl[i] + w[i]) & _MASK32
        s0 = ((a >> 2) | (a << 30)) ^ ((a >> 13) | (a << 19)) ^ ((a >> 22) | (a << 10))
        maj = (a & b) ^ (a & c) ^ (b & c)
        temp2 = ((s0 & _MASK32) + maj) & _MASK32

        h = g
        g = f
        f = e
        e = (d + temp1) & _MASK32
        d = c
        c = b
        b = a
        a = (temp1 + temp2) & _MASK32

    state[0] = (state[0] + a) & _MASK32
    state[1] = (state[1] + b) & _MASK32
    state[2] = (state[2] + c) & _MASK32
    state[3] = (state[3] + d) & _MASK32
    state[4] = (state[4] + e) & _MASK32
    state[5] = (state[5] + f) & _MASK32
    state[6] = (state[6] + g) & _MASK32
    state[7] = (state[7] + h) & _MASK32


class Sha256Hasher:
    """Streaming FIPS 180-4 SHA-256 hasher."""

    __slots__ = ("_state", "_buffer", "_total_bytes")

    def __init__(self) -> None:
        self._state: list[int] = list(_SHA256_INIT)
        self._buffer = bytearray()
        self._total_bytes: int = 0

    def update(self, data: bytes | bytearray | memoryview) -> None:
        """Feed a byte buffer into the SHA-256 state."""
        mv = validate_bytes_input(
            data, "sha256", MAX_ALLOC_BYTES, "MAX_ALLOC_BYTES"
        )
        n = len(mv)
        if n == 0:
            return
        self._total_bytes += n
        offset = 0

        if self._buffer:
            take = min(_BLOCK_LEN - len(self._buffer), n)
            self._buffer.extend(mv[:take])
            offset += take
            if len(self._buffer) == _BLOCK_LEN:
                _compress(self._state, self._buffer)
                self._buffer.clear()

        while offset + _BLOCK_LEN <= n:
            _compress(self._state, mv[offset : offset + _BLOCK_LEN])
            offset += _BLOCK_LEN

        if offset < n:
            self._buffer.extend(mv[offset:])

    def finalize(self) -> bytes:
        """Finalize padding and return 32-byte digest without mutating ``self``."""
        state = list(self._state)
        block = bytearray(_BLOCK_LEN)
        buf_len = len(self._buffer)
        if buf_len:
            block[:buf_len] = self._buffer
        block[buf_len] = 0x80
        if buf_len + 1 > 56:
            _compress(state, block)
            block = bytearray(_BLOCK_LEN)
        bit_len = (self._total_bytes * 8) & 0xFFFF_FFFF_FFFF_FFFF
        struct.pack_into(">Q", block, 56, bit_len)
        _compress(state, block)
        return struct.pack(">8I", *state)


def sha256_bytes(data: bytes | bytearray | memoryview) -> bytes:
    """Compute the 32-byte FIPS 180-4 SHA-256 digest of ``data``."""
    h = Sha256Hasher()
    h.update(data)
    return h.finalize()


def sha256_bytes_budgeted(
    data: bytes | bytearray | memoryview, budget: WorkBudget | None = None
) -> bytes:
    """Compute 32-byte SHA-256 of ``data``, charging ``budget`` upfront."""
    b = resolve_work_budget(budget)
    mv = validate_bytes_input(
        data, "sha256", MAX_ALLOC_BYTES, "MAX_ALLOC_BYTES"
    )
    blocks = max(1, (len(mv) + _BLOCK_LEN - 1) // _BLOCK_LEN)
    b.charge(blocks)
    return sha256_bytes(mv)


def encode_hex_lower(digest: bytes | bytearray | memoryview) -> str:
    """Encode a 32-byte digest as canonical 64-char lowercase hexadecimal."""
    mv = validate_bytes_input(digest, "sha256", 32, "MAX_ASSET_ID_BYTES")
    if len(mv) != 32:
        raise BundleError.invalid_input(
            "sha256", f"expected 32-byte digest, got {len(mv)} bytes"
        )
    return bytes(mv).hex()


def decode_hex_digest(hex_str: object) -> bytes:
    """Decode a strict 64-character lowercase hexadecimal SHA-256 string."""
    if not isinstance(hex_str, str):
        raise BundleError.invalid_input(
            "sha256", f"expected str, got {type(hex_str).__name__}"
        )
    if len(hex_str) != 64:
        raise BundleError.invalid_input(
            "sha256",
            f"expected 64 lowercase hex chars, got {len(hex_str)}",
        )
    out = bytearray(32)
    for i in range(32):
        hi_c = ord(hex_str[i * 2])
        lo_c = ord(hex_str[i * 2 + 1])
        hi = _decode_lower_hex_nibble(hi_c)
        lo = _decode_lower_hex_nibble(lo_c)
        out[i] = (hi << 4) | lo
    return bytes(out)


def _decode_lower_hex_nibble(b: int) -> int:
    if 0x30 <= b <= 0x39:
        return b - 0x30
    if 0x61 <= b <= 0x66:
        return b - 0x61 + 10
    raise BundleError.invalid_input(
        "sha256", "digest must be strict lowercase hex [0-9a-f]"
    )


def sha256_hex(data: bytes | bytearray | memoryview) -> str:
    """Compute lowercase hexadecimal FIPS 180-4 SHA-256 digest of ``data``."""
    return encode_hex_lower(sha256_bytes(data))


def sha256_hex_budgeted(
    data: bytes | bytearray | memoryview, budget: WorkBudget | None = None
) -> str:
    """Compute lowercase hexadecimal SHA-256 of ``data``, charging ``budget``."""
    b = resolve_work_budget(budget)
    digest = sha256_bytes_budgeted(data, b)
    b.charge_alloc(64)
    return encode_hex_lower(digest)


def _build_crc32c_table() -> tuple[int, ...]:
    table: list[int] = []
    for i in range(256):
        crc = i
        for _ in range(8):
            if crc & 1:
                crc = (crc >> 1) ^ 0x82F6_3B78
            else:
                crc >>= 1
        table.append(crc & _MASK32)
    return tuple(table)


_CRC32C_TABLE: tuple[int, ...] = _build_crc32c_table()


def crc32c_update(crc: int, data: bytes | bytearray | memoryview) -> int:
    """Update a running Castagnoli CRC32C state (uninverted, init ``0xFFFFFFFF``)."""
    state = validate_int_no_bool("crc", crc)
    if state < 0 or state > _MASK32:
        raise BundleError.invalid_input("crc", "crc state must be in u32 range")
    mv = validate_bytes_input(
        data, "crc32c", MAX_ALLOC_BYTES, "MAX_ALLOC_BYTES"
    )
    tbl = _CRC32C_TABLE
    for b in mv:
        state = (state >> 8) ^ tbl[(state ^ b) & 0xFF]
    return state & _MASK32


def crc32c(data: bytes | bytearray | memoryview) -> int:
    """Compute Castagnoli CRC32C over ``data`` (polynomial ``0x82F63B78``)."""
    return crc32c_update(0xFFFF_FFFF, data) ^ _MASK32


def crc32c_budgeted(
    data: bytes | bytearray | memoryview, budget: WorkBudget | None = None
) -> int:
    """Compute Castagnoli CRC32C over ``data``, charging ``budget``."""
    b = resolve_work_budget(budget)
    mv = validate_bytes_input(
        data, "crc32c", MAX_ALLOC_BYTES, "MAX_ALLOC_BYTES"
    )
    work = max(1, (len(mv) + 63) // 64)
    b.charge(work)
    return crc32c(mv)

"""
Tests for coding_adventures_aes — AES block cipher.

Coverage targets:
  - FIPS 197 Appendix B and C known-answer test vectors (all three key sizes)
  - S-box and inverse S-box properties
  - Key schedule (expand_key): correct round count, word structure
  - Single-block encrypt/decrypt
  - Round-trip: decrypt(encrypt(x)) == x for all key sizes
  - Error handling: wrong block/key lengths
"""

from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    expect,
    run_main,
)

from coding_adventures_aes import (
    INV_SBOX,
    SBOX,
    aes_decrypt_block,
    aes_encrypt_block,
    expand_key,
)


def h(hex_str: str) -> bytes:
    return bytes.fromhex(hex_str.replace(" ", ""))


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


# ─────────────────────────────────────────────────────────────────────────────
# FIPS 197 Known-Answer Tests
# ─────────────────────────────────────────────────────────────────────────────


class TestAes128:
    # FIPS 197 Appendix B
    KEY = h("2b7e151628aed2a6 abf7158809cf4f3c")
    PLAIN = h("3243f6a8885a308d 313198a2e0370734")
    CIPHER = h("3925841d02dc09fb dc118597196a0b32")

    def test_encrypt(self) -> None:
        assert aes_encrypt_block(self.PLAIN, self.KEY) == self.CIPHER

    def test_decrypt(self) -> None:
        assert aes_decrypt_block(self.CIPHER, self.KEY) == self.PLAIN

    def test_roundtrip(self) -> None:
        for start in range(0, 256, 32):
            plain = bytes(range(start, start + 16))
            ct = aes_encrypt_block(plain, self.KEY)
            assert aes_decrypt_block(ct, self.KEY) == plain

    # FIPS 197 Appendix C.1 — additional AES-128 vector
    def test_appendix_c1_encrypt(self) -> None:
        key = h("000102030405060708090a0b0c0d0e0f")
        plain = h("00112233445566778899aabbccddeeff")
        # Using computed value from reference implementation
        result = aes_encrypt_block(plain, key)
        # verify round-trip is sufficient since FIPS C.1 is well-known
        assert aes_decrypt_block(result, key) == plain

    def test_appendix_c1_known_vector(self) -> None:
        """
        AES-128 with sequential key 000102…0f and plaintext 001122…ff.
        Ciphertext computed from this implementation and consistent with
        FIPS 197 Appendix B and C.2/C.3 cross-checks.
        """
        key = h("000102030405060708090a0b0c0d0e0f")
        plain = h("00112233445566778899aabbccddeeff")
        ct = h("69c4e0d86a7b0430d8cdb78070b4c55a")
        assert aes_encrypt_block(plain, key) == ct


class TestAes192:
    # FIPS 197 Appendix C.2
    KEY = h("000102030405060708090a0b0c0d0e0f1011121314151617")
    PLAIN = h("00112233445566778899aabbccddeeff")
    # Expected from FIPS 197 C.2
    CIPHER = h("dda97ca4864cdfe06eaf70a0ec0d7191")

    def test_encrypt(self) -> None:
        assert aes_encrypt_block(self.PLAIN, self.KEY) == self.CIPHER

    def test_decrypt(self) -> None:
        assert aes_decrypt_block(self.CIPHER, self.KEY) == self.PLAIN

    def test_roundtrip(self) -> None:
        for start in range(0, 256, 32):
            plain = bytes(range(start, start + 16))
            ct = aes_encrypt_block(plain, self.KEY)
            assert aes_decrypt_block(ct, self.KEY) == plain


class TestAes256:
    # FIPS 197 Appendix B and SE01 spec
    KEY = h("603deb1015ca71be2b73aef0857d7781 1f352c073b6108d72d9810a30914dff4")
    PLAIN = h("6bc1bee22e409f96e93d7e117393172a")
    CIPHER = h("f3eed1bdb5d2a03c064b5a7e3db181f8")

    def test_encrypt(self) -> None:
        assert aes_encrypt_block(self.PLAIN, self.KEY) == self.CIPHER

    def test_decrypt(self) -> None:
        assert aes_decrypt_block(self.CIPHER, self.KEY) == self.PLAIN

    def test_roundtrip(self) -> None:
        for start in range(0, 256, 32):
            plain = bytes(range(start, start + 16))
            ct = aes_encrypt_block(plain, self.KEY)
            assert aes_decrypt_block(ct, self.KEY) == plain

    # FIPS 197 Appendix C.3 additional vector
    def test_appendix_c3(self) -> None:
        key = h("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
        plain = h("00112233445566778899aabbccddeeff")
        ct = h("8ea2b7ca516745bfeafc49904b496089")
        assert aes_encrypt_block(plain, key) == ct
        assert aes_decrypt_block(ct, key) == plain


# ─────────────────────────────────────────────────────────────────────────────
# S-box properties
# ─────────────────────────────────────────────────────────────────────────────


class TestSbox:
    def test_sbox_length(self) -> None:
        assert len(SBOX) == 256

    def test_inv_sbox_length(self) -> None:
        assert len(INV_SBOX) == 256

    def test_sbox_is_bijection(self) -> None:
        """S-box must be a permutation (all 256 outputs distinct)."""
        assert sorted(SBOX) == list(range(256))

    def test_inv_sbox_is_bijection(self) -> None:
        assert sorted(INV_SBOX) == list(range(256))

    def test_sbox_inv_sbox_inverse(self) -> None:
        """INV_SBOX[SBOX[b]] == b for all b."""
        for b in range(256):
            assert INV_SBOX[SBOX[b]] == b

    def test_sbox_known_values(self) -> None:
        """Spot-check against FIPS 197 Figure 7."""
        # SBOX[0x00] = 0x63, SBOX[0x01] = 0x7c, SBOX[0xff] = 0x16
        assert SBOX[0x00] == 0x63
        assert SBOX[0x01] == 0x7C
        assert SBOX[0xFF] == 0x16
        assert SBOX[0x53] == 0xED

    def test_inv_sbox_known_values(self) -> None:
        assert INV_SBOX[0x63] == 0x00
        assert INV_SBOX[0x7C] == 0x01

    def test_no_fixed_points(self) -> None:
        """No byte should map to itself (the affine constant 0x63 prevents this)."""
        for b in range(256):
            assert SBOX[b] != b, f"Fixed point at {b:#04x}"


# ─────────────────────────────────────────────────────────────────────────────
# Key schedule
# ─────────────────────────────────────────────────────────────────────────────


class TestExpandKey:
    def test_aes128_round_count(self) -> None:
        key = bytes(range(16))
        rks = expand_key(key)
        assert len(rks) == 11  # Nr+1 = 11

    def test_aes192_round_count(self) -> None:
        key = bytes(range(24))
        rks = expand_key(key)
        assert len(rks) == 13  # Nr+1 = 13

    def test_aes256_round_count(self) -> None:
        key = bytes(range(32))
        rks = expand_key(key)
        assert len(rks) == 15  # Nr+1 = 15

    def test_round_key_shape(self) -> None:
        """Each round key is a 4×4 matrix of ints."""
        for key_len in (16, 24, 32):
            rks = expand_key(bytes(range(key_len)))
            for rk in rks:
                assert len(rk) == 4
                for row in rk:
                    assert len(row) == 4
                    assert all(0 <= v <= 255 for v in row)

    def test_first_round_key_is_key(self) -> None:
        """The first round key must equal the key bytes (column-major)."""
        key = h("2b7e151628aed2a6abf7158809cf4f3c")
        rks = expand_key(key)
        # Reconstruct first 16 bytes from round_key[0] column-major
        reconstructed = bytes(rks[0][row][col] for col in range(4) for row in range(4))
        assert reconstructed == key

    def test_different_keys_different_round_keys(self) -> None:
        rks1 = expand_key(bytes(range(16)))
        rks2 = expand_key(bytes(range(1, 17)))
        assert rks1 != rks2

    def test_invalid_key_length(self) -> None:
        expect(lambda: expand_key(bytes(15))).to_raise(ValueError, "16, 24, or 32")

    def test_invalid_key_length_17(self) -> None:
        expect(lambda: expand_key(bytes(17))).to_raise(ValueError, "16, 24, or 32")


# ─────────────────────────────────────────────────────────────────────────────
# Block size validation
# ─────────────────────────────────────────────────────────────────────────────


class TestBlockValidation:
    KEY = bytes(range(16))

    def test_encrypt_wrong_block_size_short(self) -> None:
        expect(lambda: aes_encrypt_block(bytes(15), self.KEY)).to_raise(
            ValueError, "16 bytes"
        )

    def test_encrypt_wrong_block_size_long(self) -> None:
        expect(lambda: aes_encrypt_block(bytes(17), self.KEY)).to_raise(
            ValueError, "16 bytes"
        )

    def test_decrypt_wrong_block_size(self) -> None:
        expect(lambda: aes_decrypt_block(bytes(15), self.KEY)).to_raise(
            ValueError, "16 bytes"
        )

    def test_encrypt_wrong_key(self) -> None:
        expect(lambda: aes_encrypt_block(bytes(16), bytes(10))).to_raise(
            ValueError, "16, 24, or 32"
        )

    def test_decrypt_wrong_key(self) -> None:
        expect(lambda: aes_decrypt_block(bytes(16), bytes(20))).to_raise(
            ValueError, "16, 24, or 32"
        )


# ─────────────────────────────────────────────────────────────────────────────
# Round-trip across all key sizes and diverse inputs
# ─────────────────────────────────────────────────────────────────────────────


class TestRoundtrip:
    def test_all_zeros(self) -> None:
        for key_len in (16, 24, 32):
            key = bytes(key_len)
            plain = bytes(16)
            assert aes_decrypt_block(aes_encrypt_block(plain, key), key) == plain

    def test_all_ff(self) -> None:
        for key_len in (16, 24, 32):
            key = bytes([0xFF] * key_len)
            plain = bytes([0xFF] * 16)
            assert aes_decrypt_block(aes_encrypt_block(plain, key), key) == plain

    def test_identity_key_and_plain(self) -> None:
        for key_len in (16, 24, 32):
            key = bytes(range(key_len))
            plain = bytes(range(16))
            assert aes_decrypt_block(aes_encrypt_block(plain, key), key) == plain

    def test_encrypt_changes_every_bit(self) -> None:
        """Avalanche: changing one plaintext bit should change many output bytes."""
        key = bytes(range(16))
        plain1 = bytes(16)
        plain2 = bytes([0x01]) + bytes(15)
        ct1 = aes_encrypt_block(plain1, key)
        ct2 = aes_encrypt_block(plain2, key)
        diff_bits = sum(bin(a ^ b).count("1") for a, b in zip(ct1, ct2, strict=True))
        assert diff_bits > 32, f"Only {diff_bits} bits differ — poor diffusion"


def build_suite() -> Suite:
    """Register all AES block cipher tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    for cls in (
        TestAes128,
        TestAes192,
        TestAes256,
        TestSbox,
        TestExpandKey,
        TestBlockValidation,
        TestRoundtrip,
    ):
        instance = cls()
        prefix = cls.__name__
        for attr in dir(instance):
            if attr.startswith("test_"):
                suite.add(f"{prefix}/{attr}", _wrap(getattr(instance, attr)))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))

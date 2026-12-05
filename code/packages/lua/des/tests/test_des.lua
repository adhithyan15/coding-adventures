-- Tests for coding_adventures.des — DES and 3DES block cipher.
--
-- Test vectors from FIPS 46-3, SP 800-20, and NIST SP 800-67.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local des = require("coding_adventures.des")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- Convenience: decode a hex string to a byte string
local function h(hex)
    return (hex:gsub("..", function(x) return string.char(tonumber(x, 16)) end))
end

-- ============================================================================
-- DES encrypt block
-- ============================================================================

suite:add("des_encrypt_block/fips_worked_example", function()
    local key   = h("133457799BBCDFF1")
    local plain = h("0123456789ABCDEF")
    expect(des.des_encrypt_block(plain, key)).to_be(h("85E813540F0AB405"))
    return Verdict.pass()
end)

suite:add("des_encrypt_block/sp800_20_t1_row0", function()
    local key = h("0101010101010101")
    expect(des.des_encrypt_block(h("95F8A5E5DD31D900"), key)).to_be(h("8000000000000000"))
    return Verdict.pass()
end)

suite:add("des_encrypt_block/sp800_20_t1_row1", function()
    local key = h("0101010101010101")
    expect(des.des_encrypt_block(h("DD7F121CA5015619"), key)).to_be(h("4000000000000000"))
    return Verdict.pass()
end)

suite:add("des_encrypt_block/sp800_20_t2_row0", function()
    expect(des.des_encrypt_block(h("0000000000000000"), h("8001010101010101"))).to_be(h("95A8D72813DAA94D"))
    return Verdict.pass()
end)

suite:add("des_encrypt_block/sp800_20_t2_row1", function()
    expect(des.des_encrypt_block(h("0000000000000000"), h("4001010101010101"))).to_be(h("0EEC1487DD8C26D5"))
    return Verdict.pass()
end)

suite:add("des_encrypt_block/returns_8_bytes", function()
    local ct = des.des_encrypt_block(h("0000000000000000"), h("0101010101010101"))
    expect(#ct).to_be(8)
    return Verdict.pass()
end)

suite:add("des_encrypt_block/deterministic", function()
    local key   = h("FEDCBA9876543210")
    local plain = h("0123456789ABCDEF")
    expect(des.des_encrypt_block(plain, key)).to_be(des.des_encrypt_block(plain, key))
    return Verdict.pass()
end)

suite:add("des_encrypt_block/wrong_block_size", function()
    expect(function()
        des.des_encrypt_block(h("0102030405060708FF"), h("0101010101010101"))
    end).to_throw()
    return Verdict.pass()
end)

suite:add("des_encrypt_block/wrong_key_size", function()
    expect(function()
        des.des_encrypt_block(h("0102030405060708"), h("0101010101"))
    end).to_throw()
    return Verdict.pass()
end)

-- ============================================================================
-- DES decrypt block
-- ============================================================================

suite:add("des_decrypt_block/decrypts_fips_vector_1", function()
    local key    = h("133457799BBCDFF1")
    local cipher = h("85E813540F0AB405")
    expect(des.des_decrypt_block(cipher, key)).to_be(h("0123456789ABCDEF"))
    return Verdict.pass()
end)

suite:add("des_decrypt_block/round_trip_multiple_keys", function()
    local plain = h("0123456789ABCDEF")
    local keys = {
        h("133457799BBCDFF0"),
        h("FFFFFFFFFFFFFFFF"),
        h("0000000000000000"),
        h("FEDCBA9876543210"),
    }
    for _, key in ipairs(keys) do
        local ct = des.des_encrypt_block(plain, key)
        expect(des.des_decrypt_block(ct, key)).to_be(plain)
    end
    return Verdict.pass()
end)

-- ============================================================================
-- expand_key
-- ============================================================================

suite:add("expand_key/returns_16_subkeys", function()
    local subkeys = des.expand_key(h("0133457799BBCDFF"))
    expect(#subkeys).to_be(16)
    return Verdict.pass()
end)

suite:add("expand_key/each_subkey_6_bytes", function()
    local subkeys = des.expand_key(h("0133457799BBCDFF"))
    for _, sk in ipairs(subkeys) do
        expect(#sk).to_be(6)
    end
    return Verdict.pass()
end)

suite:add("expand_key/different_keys_different_subkeys", function()
    local sk1 = des.expand_key(h("0133457799BBCDFF"))
    local sk2 = des.expand_key(h("FEDCBA9876543210"))
    expect(sk1[1]).is_not.to_be(sk2[1])
    return Verdict.pass()
end)

suite:add("expand_key/wrong_key_size_7_bytes", function()
    expect(function() des.expand_key(h("01020304050607")) end).to_throw()
    return Verdict.pass()
end)

suite:add("expand_key/wrong_key_size_9_bytes", function()
    expect(function() des.expand_key(h("010203040506070809")) end).to_throw()
    return Verdict.pass()
end)

-- ============================================================================
-- ECB mode
-- ============================================================================

local ECB_KEY = h("0133457799BBCDFF")

suite:add("ecb/8_byte_to_16", function()
    local ct = des.des_ecb_encrypt(h("0123456789ABCDEF"), ECB_KEY)
    expect(#ct).to_be(16)
    return Verdict.pass()
end)

suite:add("ecb/sub_block_to_8", function()
    local ct = des.des_ecb_encrypt("hello", ECB_KEY)
    expect(#ct).to_be(8)
    return Verdict.pass()
end)

suite:add("ecb/16_byte_to_24", function()
    local plain = string.rep("\x00", 16)
    local ct = des.des_ecb_encrypt(plain, ECB_KEY)
    expect(#ct).to_be(24)
    return Verdict.pass()
end)

suite:add("ecb/empty_to_8", function()
    local ct = des.des_ecb_encrypt("", ECB_KEY)
    expect(#ct).to_be(8)
    return Verdict.pass()
end)

suite:add("ecb/round_trip_short", function()
    local plain = "hello"
    expect(des.des_ecb_decrypt(des.des_ecb_encrypt(plain, ECB_KEY), ECB_KEY)).to_be(plain)
    return Verdict.pass()
end)

suite:add("ecb/round_trip_exact_block", function()
    local plain = "ABCDEFGH"
    expect(des.des_ecb_decrypt(des.des_ecb_encrypt(plain, ECB_KEY), ECB_KEY)).to_be(plain)
    return Verdict.pass()
end)

suite:add("ecb/round_trip_multi_block", function()
    local plain = "The quick brown fox jumps"
    expect(des.des_ecb_decrypt(des.des_ecb_encrypt(plain, ECB_KEY), ECB_KEY)).to_be(plain)
    return Verdict.pass()
end)

suite:add("ecb/round_trip_empty", function()
    expect(des.des_ecb_decrypt(des.des_ecb_encrypt("", ECB_KEY), ECB_KEY)).to_be("")
    return Verdict.pass()
end)

suite:add("ecb/decrypt_non_multiple_of_8", function()
    expect(function()
        des.des_ecb_decrypt("1234567", ECB_KEY)
    end).to_throw()
    return Verdict.pass()
end)

suite:add("ecb/decrypt_empty", function()
    expect(function()
        des.des_ecb_decrypt("", ECB_KEY)
    end).to_throw()
    return Verdict.pass()
end)

-- ============================================================================
-- 3DES / TDEA
-- ============================================================================

local TDEA_K1 = h("0123456789ABCDEF")
local TDEA_K2 = h("23456789ABCDEF01")
local TDEA_K3 = h("456789ABCDEF0123")
local TDEA_PLAIN  = h("6BC1BEE22E409F96")
local TDEA_CIPHER = h("3B6423D418DEFC23")

suite:add("tdea/encrypt_nist_sp800_67", function()
    expect(des.tdea_encrypt_block(TDEA_PLAIN, TDEA_K1, TDEA_K2, TDEA_K3)).to_be(TDEA_CIPHER)
    return Verdict.pass()
end)

suite:add("tdea/decrypt_nist_sp800_67", function()
    expect(des.tdea_decrypt_block(TDEA_CIPHER, TDEA_K1, TDEA_K2, TDEA_K3)).to_be(TDEA_PLAIN)
    return Verdict.pass()
end)

suite:add("tdea/round_trip_random_keys", function()
    local k1 = h("FEDCBA9876543210")
    local k2 = h("0F1E2D3C4B5A6978")
    local k3 = h("7869584A3B2C1D0E")
    local plain = h("0123456789ABCDEF")
    local ct = des.tdea_encrypt_block(plain, k1, k2, k3)
    expect(des.tdea_decrypt_block(ct, k1, k2, k3)).to_be(plain)
    return Verdict.pass()
end)

suite:add("tdea/k1_k2_k3_reduces_to_des_encrypt", function()
    local key   = h("0133457799BBCDFF")
    local plain = h("0123456789ABCDEF")
    expect(des.tdea_encrypt_block(plain, key, key, key)).to_be(des.des_encrypt_block(plain, key))
    return Verdict.pass()
end)

suite:add("tdea/k1_k2_k3_reduces_to_des_decrypt", function()
    local key = h("FEDCBA9876543210")
    local ct  = h("0123456789ABCDEF")
    expect(des.tdea_decrypt_block(ct, key, key, key)).to_be(des.des_decrypt_block(ct, key))
    return Verdict.pass()
end)

suite:add("tdea/round_trip_all_same_byte_blocks", function()
    local k1 = h("1234567890ABCDEF")
    local k2 = h("FEDCBA0987654321")
    local k3 = h("0F0F0F0F0F0F0F0F")
    for _, val in ipairs({0x00, 0xFF, 0xA5, 0x5A}) do
        local plain = string.rep(string.char(val), 8)
        local ct = des.tdea_encrypt_block(plain, k1, k2, k3)
        expect(des.tdea_decrypt_block(ct, k1, k2, k3)).to_be(plain)
    end
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)

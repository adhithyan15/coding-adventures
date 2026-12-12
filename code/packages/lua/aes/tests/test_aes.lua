-- Tests for coding_adventures.aes — AES block cipher.
-- Test vectors from FIPS 197 Appendix B and C, and NIST SP 800-38A.
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local aes = require("coding_adventures.aes")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

local function h(hex)
    return (hex:gsub("..", function(x) return string.char(tonumber(x, 16)) end))
end

local suite = Harness.Suite.new()

-- ============================================================================
-- AES-128
-- ============================================================================

suite:add("aes-128/fips-197-appendix-b-encrypt", function()
    local key   = h("2b7e151628aed2a6abf7158809cf4f3c")
    local plain = h("3243f6a8885a308d313198a2e0370734")
    expect(aes.aes_encrypt_block(plain, key)).to_be(h("3925841d02dc09fbdc118597196a0b32"))
    return Verdict.pass()
end)

suite:add("aes-128/fips-197-appendix-b-decrypt", function()
    local key    = h("2b7e151628aed2a6abf7158809cf4f3c")
    local cipher = h("3925841d02dc09fbdc118597196a0b32")
    expect(aes.aes_decrypt_block(cipher, key)).to_be(h("3243f6a8885a308d313198a2e0370734"))
    return Verdict.pass()
end)

suite:add("aes-128/fips-197-appendix-c1-encrypt", function()
    local key   = h("000102030405060708090a0b0c0d0e0f")
    local plain = h("00112233445566778899aabbccddeeff")
    expect(aes.aes_encrypt_block(plain, key)).to_be(h("69c4e0d86a7b0430d8cdb78070b4c55a"))
    return Verdict.pass()
end)

suite:add("aes-128/fips-197-appendix-c1-decrypt", function()
    local key    = h("000102030405060708090a0b0c0d0e0f")
    local cipher = h("69c4e0d86a7b0430d8cdb78070b4c55a")
    expect(aes.aes_decrypt_block(cipher, key)).to_be(h("00112233445566778899aabbccddeeff"))
    return Verdict.pass()
end)

suite:add("aes-128/round-trip-multiple-blocks", function()
    local key = h("2b7e151628aed2a6abf7158809cf4f3c")
    for start = 0, 240, 16 do
        local bytes = {}
        for i = start, start + 15 do bytes[#bytes + 1] = string.char(i % 256) end
        local plain = table.concat(bytes)
        local ct = aes.aes_encrypt_block(plain, key)
        expect(aes.aes_decrypt_block(ct, key)).to_be(plain)
    end
    return Verdict.pass()
end)

suite:add("aes-128/encrypt-returns-16-bytes", function()
    local key   = h("000102030405060708090a0b0c0d0e0f")
    local plain = h("00112233445566778899aabbccddeeff")
    expect(aes.aes_encrypt_block(plain, key)).to_have_length(16)
    return Verdict.pass()
end)

-- ============================================================================
-- AES-192
-- ============================================================================

suite:add("aes-192/fips-197-appendix-c2-encrypt", function()
    local key   = h("000102030405060708090a0b0c0d0e0f1011121314151617")
    local plain = h("00112233445566778899aabbccddeeff")
    expect(aes.aes_encrypt_block(plain, key)).to_be(h("dda97ca4864cdfe06eaf70a0ec0d7191"))
    return Verdict.pass()
end)

suite:add("aes-192/fips-197-appendix-c2-decrypt", function()
    local key    = h("000102030405060708090a0b0c0d0e0f1011121314151617")
    local cipher = h("dda97ca4864cdfe06eaf70a0ec0d7191")
    expect(aes.aes_decrypt_block(cipher, key)).to_be(h("00112233445566778899aabbccddeeff"))
    return Verdict.pass()
end)

suite:add("aes-192/round-trip", function()
    local key   = h("000102030405060708090a0b0c0d0e0f1011121314151617")
    local plain = h("6bc1bee22e409f96e93d7e117393172a")
    local ct = aes.aes_encrypt_block(plain, key)
    expect(aes.aes_decrypt_block(ct, key)).to_be(plain)
    return Verdict.pass()
end)

-- ============================================================================
-- AES-256
-- ============================================================================

suite:add("aes-256/fips-197-appendix-c3-encrypt", function()
    local key   = h("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
    local plain = h("00112233445566778899aabbccddeeff")
    expect(aes.aes_encrypt_block(plain, key)).to_be(h("8ea2b7ca516745bfeafc49904b496089"))
    return Verdict.pass()
end)

suite:add("aes-256/fips-197-appendix-c3-decrypt", function()
    local key    = h("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
    local cipher = h("8ea2b7ca516745bfeafc49904b496089")
    expect(aes.aes_decrypt_block(cipher, key)).to_be(h("00112233445566778899aabbccddeeff"))
    return Verdict.pass()
end)

suite:add("aes-256/sp-800-38a-encrypt", function()
    local key   = h("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4")
    local plain = h("6bc1bee22e409f96e93d7e117393172a")
    expect(aes.aes_encrypt_block(plain, key)).to_be(h("f3eed1bdb5d2a03c064b5a7e3db181f8"))
    return Verdict.pass()
end)

suite:add("aes-256/sp-800-38a-decrypt", function()
    local key    = h("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4")
    local cipher = h("f3eed1bdb5d2a03c064b5a7e3db181f8")
    expect(aes.aes_decrypt_block(cipher, key)).to_be(h("6bc1bee22e409f96e93d7e117393172a"))
    return Verdict.pass()
end)

suite:add("aes-256/round-trip", function()
    local key = h("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
    for start = 0, 240, 16 do
        local bytes = {}
        for i = start, start + 15 do bytes[#bytes + 1] = string.char(i % 256) end
        local plain = table.concat(bytes)
        local ct = aes.aes_encrypt_block(plain, key)
        expect(aes.aes_decrypt_block(ct, key)).to_be(plain)
    end
    return Verdict.pass()
end)

-- ============================================================================
-- Key Schedule
-- ============================================================================

suite:add("expand-key/aes-128-produces-11-round-keys", function()
    local rks = aes.expand_key(h("2b7e151628aed2a6abf7158809cf4f3c"))
    expect(rks).to_have_length(11)
    return Verdict.pass()
end)

suite:add("expand-key/aes-192-produces-13-round-keys", function()
    local rks = aes.expand_key(h("000102030405060708090a0b0c0d0e0f1011121314151617"))
    expect(rks).to_have_length(13)
    return Verdict.pass()
end)

suite:add("expand-key/aes-256-produces-15-round-keys", function()
    local rks = aes.expand_key(h("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"))
    expect(rks).to_have_length(15)
    return Verdict.pass()
end)

suite:add("expand-key/raises-on-invalid-15-byte-key", function()
    expect(function()
        aes.expand_key(string.rep("\x00", 15))
    end).to_throw()
    return Verdict.pass()
end)

suite:add("expand-key/raises-on-invalid-33-byte-key", function()
    expect(function()
        aes.expand_key(string.rep("\x00", 33))
    end).to_throw()
    return Verdict.pass()
end)

-- ============================================================================
-- S-box Properties
-- ============================================================================

suite:add("sbox/has-256-entries", function()
    expect(aes.SBOX).to_have_length(256)
    return Verdict.pass()
end)

suite:add("sbox/inv-sbox-has-256-entries", function()
    expect(aes.INV_SBOX).to_have_length(256)
    return Verdict.pass()
end)

suite:add("sbox/mutual-inverses", function()
    for b = 0, 255 do
        expect(aes.INV_SBOX[aes.SBOX[b + 1] + 1]).to_be(b)
    end
    return Verdict.pass()
end)

suite:add("sbox/first-entry-is-0x63", function()
    expect(aes.SBOX[1]).to_be(0x63)
    return Verdict.pass()
end)

-- ============================================================================
-- Invalid Inputs
-- ============================================================================

suite:add("invalid-inputs/encrypt-raises-on-wrong-block-size", function()
    expect(function()
        aes.aes_encrypt_block(string.rep("\x00", 15), string.rep("\x00", 16))
    end).to_throw()
    return Verdict.pass()
end)

suite:add("invalid-inputs/decrypt-raises-on-wrong-block-size", function()
    expect(function()
        aes.aes_decrypt_block(string.rep("\x00", 17), string.rep("\x00", 16))
    end).to_throw()
    return Verdict.pass()
end)

suite:add("invalid-inputs/encrypt-raises-on-wrong-key-size", function()
    expect(function()
        aes.aes_encrypt_block(string.rep("\x00", 16), string.rep("\x00", 10))
    end).to_throw()
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)

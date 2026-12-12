-- Comprehensive tests for the Vigenere cipher implementation.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local vigenere = require("coding_adventures.vigenere_cipher")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()
local function test(id, fn)
    suite:add(id, function()
        fn()
        return Verdict.pass()
    end)
end

-- A long English text for cryptanalysis testing. Needs to be 200+ characters
-- to give the IC analysis enough statistical data to work with.
local LONG_ENGLISH_TEXT = "The Vigenere cipher was long considered unbreakable and was known as "
    .. "le chiffre indechiffrable for three hundred years until Friedrich "
    .. "Kasiski published a general method of cryptanalysis in eighteen "
    .. "sixty three which exploits the repeating nature of the keyword to "
    .. "determine the key length and then uses frequency analysis on each "
    .. "group of letters encrypted with the same key letter to recover the "
    .. "original plaintext message without knowing the secret keyword at all "
    .. "this technique works because each group of letters encrypted with the "
    .. "same key letter forms a simple caesar cipher which can be broken by "
    .. "comparing the frequency distribution of letters against the expected "
    .. "frequencies found in normal english language text passages and "
    .. "selecting the shift value that produces the closest match"

-- =====================================================================
-- Encryption Tests
-- =====================================================================

test("VigenereCipher/encrypt/attackatdawn-lemon", function()
    expect(vigenere.encrypt("ATTACKATDAWN", "LEMON")).to_be("LXFOPVEFRNHR")
end)

test("VigenereCipher/encrypt/mixed-case-with-punctuation", function()
    expect(vigenere.encrypt("Hello, World!", "key")).to_be("Rijvs, Uyvjn!")
end)

test("VigenereCipher/encrypt/preserves-non-alpha", function()
    expect(vigenere.encrypt("A-T-T", "LEM")).to_be("L-X-F")
end)

test("VigenereCipher/encrypt/key-wraps-around", function()
    -- Key "AB" means shifts of [0,1,0,1,...]
    -- A(+0)=A, B(+1)=C, B(+0)=B, A(+1)=B
    expect(vigenere.encrypt("ABBA", "AB")).to_be("ACBB")
end)

test("VigenereCipher/encrypt/single-character", function()
    expect(vigenere.encrypt("A", "B")).to_be("B")
end)

test("VigenereCipher/encrypt/lowercase-key-uppercase-plaintext", function()
    expect(vigenere.encrypt("ATTACKATDAWN", "lemon")).to_be("LXFOPVEFRNHR")
end)

test("VigenereCipher/encrypt/uppercase-key-lowercase-plaintext", function()
    expect(vigenere.encrypt("attackatdawn", "LEMON")).to_be("lxfopvefrnhr")
end)

test("VigenereCipher/encrypt/empty-plaintext", function()
    expect(vigenere.encrypt("", "key")).to_be("")
end)

test("VigenereCipher/encrypt/errors-on-empty-key", function()
    expect(function() vigenere.encrypt("hello", "") end).to_throw()
end)

test("VigenereCipher/encrypt/errors-on-non-alpha-key", function()
    expect(function() vigenere.encrypt("hello", "key1") end).to_throw()
end)

-- =====================================================================
-- Decryption Tests
-- =====================================================================

test("VigenereCipher/decrypt/lxfopvefrnhr-lemon", function()
    expect(vigenere.decrypt("LXFOPVEFRNHR", "LEMON")).to_be("ATTACKATDAWN")
end)

test("VigenereCipher/decrypt/mixed-case-with-punctuation", function()
    expect(vigenere.decrypt("Rijvs, Uyvjn!", "key")).to_be("Hello, World!")
end)

test("VigenereCipher/decrypt/preserves-non-alpha", function()
    expect(vigenere.decrypt("L-X-F", "LEM")).to_be("A-T-T")
end)

test("VigenereCipher/decrypt/single-character", function()
    expect(vigenere.decrypt("B", "B")).to_be("A")
end)

test("VigenereCipher/decrypt/empty-ciphertext", function()
    expect(vigenere.decrypt("", "key")).to_be("")
end)

test("VigenereCipher/decrypt/errors-on-empty-key", function()
    expect(function() vigenere.decrypt("hello", "") end).to_throw()
end)

-- =====================================================================
-- Round Trip Tests
-- =====================================================================

test("VigenereCipher/round-trip/uppercase", function()
    local text = "ATTACKATDAWN"
    expect(vigenere.decrypt(vigenere.encrypt(text, "LEMON"), "LEMON")).to_be(text)
end)

test("VigenereCipher/round-trip/mixed-case-and-punct", function()
    local text = "Hello, World! This is a test of the Vigenere cipher."
    expect(vigenere.decrypt(vigenere.encrypt(text, "secret"), "secret")).to_be(text)
end)

test("VigenereCipher/round-trip/long-text-various-keys", function()
    local keys = {"A", "KEY", "LONGER", "VERYLONGKEYWORD"}
    for _, k in ipairs(keys) do
        local ct = vigenere.encrypt(LONG_ENGLISH_TEXT, k)
        local pt = vigenere.decrypt(ct, k)
        expect(pt).to_be(LONG_ENGLISH_TEXT)
    end
end)

-- =====================================================================
-- Key Length Detection Tests
-- =====================================================================

test("VigenereCipher/find_key_length/known-encryption", function()
    local ct = vigenere.encrypt(LONG_ENGLISH_TEXT, "SECRET")
    local detected = vigenere.find_key_length(ct)
    expect(detected % 6).to_be(0)
end)

test("VigenereCipher/find_key_length/key-length-3", function()
    local ct = vigenere.encrypt(LONG_ENGLISH_TEXT, "KEY")
    local detected = vigenere.find_key_length(ct)
    expect(detected % 3).to_be(0)
end)

test("VigenereCipher/find_key_length/respects-max-length", function()
    local ct = vigenere.encrypt(LONG_ENGLISH_TEXT, "SECRET")
    local detected = vigenere.find_key_length(ct, 4)
    expect(detected >= 1 and detected <= 4).to_be(true)
end)

-- =====================================================================
-- Key Finding Tests
-- =====================================================================

test("VigenereCipher/find_key/given-correct-length", function()
    local ct = vigenere.encrypt(LONG_ENGLISH_TEXT, "SECRET")
    local key = vigenere.find_key(ct, 6)
    expect(key).to_be("SECRET")
end)

test("VigenereCipher/find_key/three-letter-key", function()
    local ct = vigenere.encrypt(LONG_ENGLISH_TEXT, "KEY")
    local key = vigenere.find_key(ct, 3)
    expect(key).to_be("KEY")
end)

-- =====================================================================
-- Full Break Tests
-- =====================================================================

test("VigenereCipher/break_cipher/recovers-plaintext", function()
    local ct = vigenere.encrypt(LONG_ENGLISH_TEXT, "SECRET")
    local key, pt = vigenere.break_cipher(ct)
    expect(pt).to_be(LONG_ENGLISH_TEXT)
    expect(#key % 6).to_be(0)
end)

test("VigenereCipher/break_cipher/three-letter-key", function()
    local ct = vigenere.encrypt(LONG_ENGLISH_TEXT, "KEY")
    local key, pt = vigenere.break_cipher(ct)
    expect(pt).to_be(LONG_ENGLISH_TEXT)
    expect(#key % 3).to_be(0)
end)

-- =====================================================================
-- Edge Cases
-- =====================================================================

test("VigenereCipher/edge-cases/key-A-is-identity", function()
    local text = "Hello, World!"
    expect(vigenere.encrypt(text, "A")).to_be(text)
end)

test("VigenereCipher/edge-cases/key-Z-shifts-25", function()
    expect(vigenere.encrypt("A", "Z")).to_be("Z")
    expect(vigenere.encrypt("B", "Z")).to_be("A")
end)

test("VigenereCipher/edge-cases/numbers-and-symbols-pass-through", function()
    local text = "Test 123 !@# end"
    local ct = vigenere.encrypt(text, "KEY")
    local pt = vigenere.decrypt(ct, "KEY")
    expect(pt).to_be(text)
end)

test("VigenereCipher/edge-cases/key-does-not-advance-on-non-alpha", function()
    expect(vigenere.encrypt("A B", "AB")).to_be("A C")
end)

-- =====================================================================
-- CR03 Conformance
-- =====================================================================

test("VigenereCipher/cr03-conformance/ascii-only-and-preserves-key-length", function()
    local plaintext = "Hello, 😀Wörld!"
    local ciphertext = "Rijvs, 😀Uöbpb!"
    expect(vigenere.encrypt(plaintext, "kEy")).to_be(ciphertext)
    expect(vigenere.decrypt(ciphertext, "kEy")).to_be(plaintext)
    expect(function() vigenere.decrypt("", "KÉY") end).to_throw()
    expect(vigenere.find_key_length("AéA😀AЖAéABB", 4)).to_be(2)
    expect(vigenere.find_key("Eé😀Ж", 40)).to_be(string.rep("A", 40))
end)

test("VigenereCipher/cr03-conformance/orders-scalar-and-key-length-preflights", function()
    local at_limit = string.rep("😀", 8192)
    local over_limit = at_limit .. "😀"
    expect(vigenere.find_key_length(at_limit, 40)).to_be(1)
    expect(function() vigenere.find_key_length(over_limit, 20) end).to_throw()
    expect(function() vigenere.find_key_length(over_limit, 41) end).to_throw()
    expect(vigenere.find_key(over_limit, 0)).to_be("")
    expect(function() vigenere.find_key(over_limit, 1) end).to_throw()
    expect(function() vigenere.find_key(over_limit, 41) end).to_throw()
end)

os.exit(Harness.run_main(suite), true)

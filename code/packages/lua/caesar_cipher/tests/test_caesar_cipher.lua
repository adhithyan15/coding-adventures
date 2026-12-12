-- ============================================================================
-- Tests for Caesar Cipher
-- ============================================================================
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).
--
-- The test suite covers:
--   - Basic encryption and decryption
--   - Round-trip (encrypt then decrypt returns original)
--   - Case preservation
--   - Non-alphabetic character passthrough
--   - Empty string handling
--   - Negative shifts
--   - Shift wrapping (shifts > 26 or < -26)
--   - ROT13 self-inverse property
--   - Brute-force attack
--   - Frequency analysis
--   - Edge cases
-- ============================================================================

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local expect = tb.Expect.expect
local Harness = tb.Harness
local Verdict = tb.Verdict

local caesar = require("coding_adventures.caesar_cipher")

local suite = Harness.Suite.new()

-- ============================================================================
-- Version
-- ============================================================================

suite:add("version/has-version-string", function()
    expect(caesar.VERSION).to_be_defined()
    expect(caesar.VERSION).to_be("0.1.0")
    return Verdict.pass()
end)

-- ============================================================================
-- encrypt
-- ============================================================================

suite:add("encrypt/shifts-uppercase-letters", function()
    expect(caesar.encrypt("HELLO", 3)).to_be("KHOOR")
    return Verdict.pass()
end)

suite:add("encrypt/shifts-lowercase-letters", function()
    expect(caesar.encrypt("hello", 3)).to_be("khoor")
    return Verdict.pass()
end)

suite:add("encrypt/preserves-case", function()
    local result = caesar.encrypt("HeLLo", 3)
    expect(result).to_be("KhOOr")
    return Verdict.pass()
end)

suite:add("encrypt/passes-through-non-alphabetic", function()
    expect(caesar.encrypt("Hello, World!", 3)).to_be("Khoor, Zruog!")
    return Verdict.pass()
end)

suite:add("encrypt/handles-digits-and-special-chars", function()
    expect(caesar.encrypt("123 !@#", 5)).to_be("123 !@#")
    return Verdict.pass()
end)

suite:add("encrypt/handles-empty-string", function()
    expect(caesar.encrypt("", 3)).to_be("")
    return Verdict.pass()
end)

suite:add("encrypt/handles-shift-0", function()
    expect(caesar.encrypt("Hello", 0)).to_be("Hello")
    return Verdict.pass()
end)

suite:add("encrypt/handles-shift-26", function()
    expect(caesar.encrypt("Hello", 26)).to_be("Hello")
    return Verdict.pass()
end)

suite:add("encrypt/handles-negative-shifts", function()
    expect(caesar.encrypt("HELLO", -3)).to_be("EBIIL")
    return Verdict.pass()
end)

suite:add("encrypt/handles-large-positive-shifts", function()
    expect(caesar.encrypt("HELLO", 29)).to_be("KHOOR")
    return Verdict.pass()
end)

suite:add("encrypt/handles-large-negative-shifts", function()
    expect(caesar.encrypt("HELLO", -29)).to_be("EBIIL")
    return Verdict.pass()
end)

suite:add("encrypt/wraps-z-to-a-with-shift-1", function()
    expect(caesar.encrypt("Z", 1)).to_be("A")
    expect(caesar.encrypt("z", 1)).to_be("a")
    return Verdict.pass()
end)

suite:add("encrypt/wraps-a-to-z-with-shift-neg-1", function()
    expect(caesar.encrypt("A", -1)).to_be("Z")
    expect(caesar.encrypt("a", -1)).to_be("z")
    return Verdict.pass()
end)

suite:add("encrypt/encrypts-full-alphabet", function()
    expect(caesar.encrypt("ABCDEFGHIJKLMNOPQRSTUVWXYZ", 3)).to_be("DEFGHIJKLMNOPQRSTUVWXYZABC")
    return Verdict.pass()
end)

suite:add("encrypt/handles-single-character", function()
    expect(caesar.encrypt("A", 3)).to_be("D")
    return Verdict.pass()
end)

suite:add("encrypt/handles-only-non-alpha-characters", function()
    expect(caesar.encrypt("12345!!! ???", 7)).to_be("12345!!! ???")
    return Verdict.pass()
end)

-- ============================================================================
-- decrypt
-- ============================================================================

suite:add("decrypt/reverses-encryption", function()
    expect(caesar.decrypt("KHOOR", 3)).to_be("HELLO")
    return Verdict.pass()
end)

suite:add("decrypt/handles-lowercase", function()
    expect(caesar.decrypt("khoor", 3)).to_be("hello")
    return Verdict.pass()
end)

suite:add("decrypt/preserves-case", function()
    expect(caesar.decrypt("KhOOr", 3)).to_be("HeLLo")
    return Verdict.pass()
end)

suite:add("decrypt/passes-through-non-alpha", function()
    expect(caesar.decrypt("Khoor, Zruog!", 3)).to_be("Hello, World!")
    return Verdict.pass()
end)

suite:add("decrypt/handles-empty-string", function()
    expect(caesar.decrypt("", 5)).to_be("")
    return Verdict.pass()
end)

suite:add("decrypt/handles-shift-0", function()
    expect(caesar.decrypt("test", 0)).to_be("test")
    return Verdict.pass()
end)

suite:add("decrypt/handles-negative-shifts", function()
    expect(caesar.decrypt("HELLO", -3)).to_be("KHOOR")
    return Verdict.pass()
end)

-- ============================================================================
-- Round-trip (encrypt then decrypt)
-- ============================================================================

suite:add("round-trip/shift-3", function()
    local original = "The quick brown fox jumps over the lazy dog!"
    local encrypted = caesar.encrypt(original, 3)
    local decrypted = caesar.decrypt(encrypted, 3)
    expect(decrypted).to_be(original)
    return Verdict.pass()
end)

suite:add("round-trip/shift-13", function()
    local original = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
    local encrypted = caesar.encrypt(original, 13)
    local decrypted = caesar.decrypt(encrypted, 13)
    expect(decrypted).to_be(original)
    return Verdict.pass()
end)

suite:add("round-trip/shift-25", function()
    local original = "Zebra 123"
    local encrypted = caesar.encrypt(original, 25)
    local decrypted = caesar.decrypt(encrypted, 25)
    expect(decrypted).to_be(original)
    return Verdict.pass()
end)

suite:add("round-trip/all-shifts-0-to-25", function()
    local original = "Test message with CAPS and 123!"
    for shift = 0, 25 do
        local encrypted = caesar.encrypt(original, shift)
        local decrypted = caesar.decrypt(encrypted, shift)
        expect(decrypted).to_be(original)
    end
    return Verdict.pass()
end)

-- ============================================================================
-- rot13
-- ============================================================================

suite:add("rot13/shifts-by-13", function()
    expect(caesar.rot13("HELLO")).to_be("URYYB")
    return Verdict.pass()
end)

suite:add("rot13/is-self-inverse", function()
    local original = "Hello, World!"
    expect(caesar.rot13(caesar.rot13(original))).to_be(original)
    return Verdict.pass()
end)

suite:add("rot13/handles-full-alphabet", function()
    expect(caesar.rot13("ABCDEFGHIJKLMNOPQRSTUVWXYZ")).to_be("NOPQRSTUVWXYZABCDEFGHIJKLM")
    return Verdict.pass()
end)

suite:add("rot13/preserves-case", function()
    expect(caesar.rot13("Hello")).to_be("Uryyb")
    return Verdict.pass()
end)

suite:add("rot13/passes-through-non-alpha", function()
    expect(caesar.rot13("123 !@#")).to_be("123 !@#")
    return Verdict.pass()
end)

suite:add("rot13/handles-empty-string", function()
    expect(caesar.rot13("")).to_be("")
    return Verdict.pass()
end)

-- ============================================================================
-- brute_force
-- ============================================================================

suite:add("brute_force/returns-25-results", function()
    local results = caesar.brute_force("KHOOR")
    expect(#results).to_be(25)
    return Verdict.pass()
end)

suite:add("brute_force/each-result-has-shift-and-plaintext", function()
    local results = caesar.brute_force("KHOOR")
    for _, entry in ipairs(results) do
        expect(entry.shift).to_be_defined()
        expect(entry.plaintext).to_be_defined()
    end
    return Verdict.pass()
end)

suite:add("brute_force/shifts-numbered-1-through-25", function()
    local results = caesar.brute_force("KHOOR")
    for i, entry in ipairs(results) do
        expect(entry.shift).to_be(i)
    end
    return Verdict.pass()
end)

suite:add("brute_force/contains-correct-plaintext-at-right-shift", function()
    local results = caesar.brute_force("KHOOR")
    expect(results[3].plaintext).to_be("HELLO")
    return Verdict.pass()
end)

suite:add("brute_force/handles-lowercase-ciphertext", function()
    local results = caesar.brute_force("khoor")
    expect(results[3].plaintext).to_be("hello")
    return Verdict.pass()
end)

suite:add("brute_force/handles-mixed-case-ciphertext", function()
    local results = caesar.brute_force("KhOOr")
    expect(results[3].plaintext).to_be("HeLLo")
    return Verdict.pass()
end)

suite:add("brute_force/handles-empty-string", function()
    local results = caesar.brute_force("")
    expect(#results).to_be(25)
    for _, entry in ipairs(results) do
        expect(entry.plaintext).to_be("")
    end
    return Verdict.pass()
end)

-- ============================================================================
-- frequency_analysis
-- ============================================================================

suite:add("frequency_analysis/returns-shift-and-plaintext", function()
    local result = caesar.frequency_analysis("KHOOR")
    expect(result.shift).to_be_defined()
    expect(result.plaintext).to_be_defined()
    return Verdict.pass()
end)

suite:add("frequency_analysis/identifies-shift-3", function()
    local plaintext = "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG"
    local ciphertext = caesar.encrypt(plaintext, 3)
    local result = caesar.frequency_analysis(ciphertext)
    expect(result.shift).to_be(3)
    expect(result.plaintext).to_be(plaintext)
    return Verdict.pass()
end)

suite:add("frequency_analysis/identifies-shift-0-for-plain-english", function()
    local text = "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG"
    local result = caesar.frequency_analysis(text)
    expect(result.shift).to_be(0)
    return Verdict.pass()
end)

suite:add("frequency_analysis/identifies-shift-13-for-rot13", function()
    local plaintext = "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG"
    local ciphertext = caesar.rot13(plaintext)
    local result = caesar.frequency_analysis(ciphertext)
    expect(result.shift).to_be(13)
    expect(result.plaintext).to_be(plaintext)
    return Verdict.pass()
end)

suite:add("frequency_analysis/works-on-longer-text-with-shift-7", function()
    local plaintext = "IN CRYPTOGRAPHY A CAESAR CIPHER IS ONE OF THE SIMPLEST " ..
                      "AND MOST WIDELY KNOWN ENCRYPTION TECHNIQUES IT IS A TYPE " ..
                      "OF SUBSTITUTION CIPHER IN WHICH EACH LETTER IN THE PLAINTEXT " ..
                      "IS REPLACED BY A LETTER SOME FIXED NUMBER OF POSITIONS DOWN " ..
                      "THE ALPHABET"
    local ciphertext = caesar.encrypt(plaintext, 7)
    local result = caesar.frequency_analysis(ciphertext)
    expect(result.shift).to_be(7)
    expect(result.plaintext).to_be(plaintext)
    return Verdict.pass()
end)

suite:add("frequency_analysis/handles-only-non-alpha", function()
    local result = caesar.frequency_analysis("12345!!! ???")
    expect(result.shift).to_be(0)
    return Verdict.pass()
end)

suite:add("frequency_analysis/handles-empty-string", function()
    local result = caesar.frequency_analysis("")
    expect(result.shift).to_be(0)
    expect(result.plaintext).to_be("")
    return Verdict.pass()
end)

-- ============================================================================
-- ENGLISH_FREQUENCIES
-- ============================================================================

suite:add("english_frequencies/contains-26-entries", function()
    local count = 0
    for _ in pairs(caesar.ENGLISH_FREQUENCIES) do
        count = count + 1
    end
    expect(count).to_be(26)
    return Verdict.pass()
end)

suite:add("english_frequencies/has-entries-for-all-a-z", function()
    for c = string.byte("A"), string.byte("Z") do
        local letter = string.char(c)
        expect(caesar.ENGLISH_FREQUENCIES[letter]).to_be_defined()
    end
    return Verdict.pass()
end)

suite:add("english_frequencies/all-frequencies-positive-numbers", function()
    for _, freq in pairs(caesar.ENGLISH_FREQUENCIES) do
        expect(type(freq)).to_be("number")
        expect(freq).to_be_greater_than(0)
    end
    return Verdict.pass()
end)

suite:add("english_frequencies/frequencies-sum-to-approx-100", function()
    local sum = 0
    for _, freq in pairs(caesar.ENGLISH_FREQUENCIES) do
        sum = sum + freq
    end
    expect(sum).to_be_greater_than(99.9)
    expect(sum).to_be_less_than(100.1)
    return Verdict.pass()
end)

suite:add("english_frequencies/e-is-most-frequent-letter", function()
    local max_freq = 0
    local max_letter = ""
    for letter, freq in pairs(caesar.ENGLISH_FREQUENCIES) do
        if freq > max_freq then
            max_freq = freq
            max_letter = letter
        end
    end
    expect(max_letter).to_be("E")
    return Verdict.pass()
end)

-- ============================================================================
-- SEC-010: integer extremes
-- ============================================================================

suite:add("sec-010/decrypts-with-math-mininteger-correctly", function()
    expect(caesar.decrypt("ABC", math.mininteger)).to_be("IJK")
    expect(caesar.decrypt("abc", math.mininteger)).to_be("ijk")
    return Verdict.pass()
end)

suite:add("sec-010/encrypts-with-math-maxinteger-correctly", function()
    expect(caesar.encrypt("ABC", math.maxinteger)).to_be("HIJ")
    return Verdict.pass()
end)

suite:add("sec-010/decrypt-inverts-encrypt-at-integer-extremes", function()
    local text = "Hello, World! xyz XYZ"
    local shifts = { math.mininteger, math.mininteger + 1, -1, 0, 25, 26, math.maxinteger }
    for _, shift in ipairs(shifts) do
        expect(caesar.decrypt(caesar.encrypt(text, shift), shift)).to_be(text)
    end
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)

-- Comprehensive tests for the Scytale cipher implementation.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local scytale = require("coding_adventures.scytale_cipher")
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

-- Encryption tests
test("ScytaleCipher/encrypt/hello-world-key-3", function()
    expect(scytale.encrypt("HELLO WORLD", 3)).to_be("HLWLEOODL R ")
end)

test("ScytaleCipher/encrypt/abcdef-key-2", function()
    expect(scytale.encrypt("ABCDEF", 2)).to_be("ACEBDF")
end)

test("ScytaleCipher/encrypt/abcdef-key-3", function()
    expect(scytale.encrypt("ABCDEF", 3)).to_be("ADBECF")
end)

test("ScytaleCipher/encrypt/key-equals-length", function()
    expect(scytale.encrypt("ABCD", 4)).to_be("ABCD")
end)

test("ScytaleCipher/encrypt/empty-string", function()
    expect(scytale.encrypt("", 2)).to_be("")
end)

test("ScytaleCipher/encrypt/raises-on-key-lt-2", function()
    expect(function() scytale.encrypt("HELLO", 1) end).to_throw()
end)

test("ScytaleCipher/encrypt/raises-on-key-gt-length", function()
    expect(function() scytale.encrypt("HI", 3) end).to_throw()
end)

test("ScytaleCipher/encrypt/unicode-scalar-cells-with-combining-marks", function()
    expect(scytale.encrypt("A😀Bé", 3)).to_be("Aé😀 B ")
    expect(scytale.encrypt("Ae\u{0301}B", 3)).to_be("ABe \u{0301} ")
end)

-- Decryption tests
test("ScytaleCipher/decrypt/hello-world-key-3", function()
    expect(scytale.decrypt("HLWLEOODL R ", 3)).to_be("HELLO WORLD")
end)

test("ScytaleCipher/decrypt/acebdf-key-2", function()
    expect(scytale.decrypt("ACEBDF", 2)).to_be("ABCDEF")
end)

test("ScytaleCipher/decrypt/empty-string", function()
    expect(scytale.decrypt("", 2)).to_be("")
end)

test("ScytaleCipher/decrypt/raises-on-invalid-key", function()
    expect(function() scytale.decrypt("HELLO", 0) end).to_throw()
    expect(function() scytale.decrypt("HI", 3) end).to_throw()
end)

test("ScytaleCipher/decrypt/ragged-unicode-and-literal-spaces", function()
    expect(scytale.decrypt("Aé😀 B ", 3)).to_be("A😀Bé")
    expect(scytale.decrypt("ABe \u{0301} ", 3)).to_be("Ae\u{0301}B")
    expect(scytale.decrypt("ABCDEF", 4)).to_be("ACEFBD")
    expect(scytale.decrypt("A\tB ", 2)).to_be("AB\t")
    expect(scytale.decrypt("A\u{00A0}\t \n ", 3)).to_be("A\t\n\u{00A0}")
end)

-- Round trip tests
test("ScytaleCipher/round-trip/hello-world", function()
    local text = "HELLO WORLD"
    expect(scytale.decrypt(scytale.encrypt(text, 3), 3)).to_be(text)
end)

test("ScytaleCipher/round-trip/various-keys", function()
    local text = "The quick brown fox jumps over the lazy dog!"
    local n = #text
    for key = 2, math.floor(n / 2) do
        local ct = scytale.encrypt(text, key)
        local pt = scytale.decrypt(ct, key)
        expect(pt).to_be(text)
    end
end)

-- Brute force tests
test("ScytaleCipher/brute-force/finds-original-text", function()
    local original = "HELLO WORLD"
    local ct = scytale.encrypt(original, 3)
    local results = scytale.brute_force(ct)
    local found = false
    for _, r in ipairs(results) do
        if r.key == 3 and r.text == original then
            found = true
            break
        end
    end
    expect(found).to_be(true)
end)

test("ScytaleCipher/brute-force/returns-all-keys-2-to-n-half", function()
    local results = scytale.brute_force("ABCDEFGHIJ")
    expect(#results).to_be(4)
    expect(results[1].key).to_be(2)
    expect(results[2].key).to_be(3)
    expect(results[3].key).to_be(4)
    expect(results[4].key).to_be(5)
end)

test("ScytaleCipher/brute-force/empty-for-short-text", function()
    expect(#scytale.brute_force("AB")).to_be(0)
end)

test("ScytaleCipher/brute-force/rejects-quadratic-output-limit", function()
    local oversized = string.rep("A", scytale.MAX_BRUTE_FORCE_TEXT_LENGTH + 1)
    expect(function() scytale.brute_force(oversized) end).to_throw("scytale-brute-force-limit")
end)

-- Padding tests
test("ScytaleCipher/padding/strips-padding-on-decrypt", function()
    local ct = scytale.encrypt("HELLO", 3)
    expect(scytale.decrypt(ct, 3)).to_be("HELLO")
end)

test("ScytaleCipher/padding/no-padding-when-evenly-divisible", function()
    local ct = scytale.encrypt("ABCDEF", 2)
    expect(#ct).to_be(6)
end)

os.exit(Harness.run_main(suite), true)

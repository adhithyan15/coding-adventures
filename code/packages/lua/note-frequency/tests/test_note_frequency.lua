package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local note_frequency = require("coding_adventures.note_frequency")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Expect = tb.Expect
local Verdict = tb.Verdict
local expect = Expect.expect

local suite = Harness.Suite.new()

local function add_test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if ok then
            return Verdict.pass()
        end
        if type(err) == "table" and getmetatable(err) == Expect.AssertionError then
            return Verdict.fail("not-deep-equal", tostring(err))
        end
        error(err, 0)
    end)
end

add_test("note_frequency/parses_note_fields", function()
    local note = note_frequency.parse_note("C#5")
    expect(note.letter).to_be("C")
    expect(note.accidental).to_be("#")
    expect(note.octave).to_be(5)
end)

add_test("note_frequency/normalizes_lowercase_note_letters", function()
    expect(tostring(note_frequency.parse_note("g4"))).to_be("G4")
end)

add_test("note_frequency/rejects_malformed_note_strings", function()
    for _, value in ipairs({"", "A", "H4", "#4", "4A", "A##4", "Bb"}) do
        expect(function()
            note_frequency.parse_note(value)
        end).to_throw("Invalid note")
    end
end)

add_test("note_frequency/rejects_unsupported_spellings", function()
    expect(function()
        note_frequency.Note.new("E", "#", 4)
    end).to_throw("Unsupported note spelling")
end)

add_test("note_frequency/matches_semitone_reference_examples", function()
    expect(note_frequency.parse_note("A4"):semitones_from_a4()).to_be(0)
    expect(note_frequency.parse_note("A5"):semitones_from_a4()).to_be(12)
    expect(note_frequency.parse_note("A3"):semitones_from_a4()).to_be(-12)
    expect(note_frequency.parse_note("C4"):semitones_from_a4()).to_be(-9)
end)

add_test("note_frequency/matches_frequency_reference_examples", function()
    expect(math.abs(note_frequency.parse_note("A4"):frequency() - 440.0) < 1e-12).to_be(true)
    expect(math.abs(note_frequency.parse_note("A5"):frequency() - 880.0) < 1e-12).to_be(true)
    expect(math.abs(note_frequency.parse_note("A3"):frequency() - 220.0) < 1e-12).to_be(true)
    expect(math.abs(note_frequency.note_to_frequency("C4") - 261.6255653005986) < 1e-12).to_be(true)
    expect(math.abs(note_frequency.note_to_frequency("C#4") - note_frequency.note_to_frequency("Db4")) < 1e-12).to_be(true)
end)

os.exit(Harness.run_main(suite), true)

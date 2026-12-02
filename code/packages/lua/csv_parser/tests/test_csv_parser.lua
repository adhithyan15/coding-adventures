-- Tests for csv_parser
--
-- Comprehensive test suite covering the four-state RFC 4180 automaton:
-- basic parsing, quoted fields, escaped quotes, all line-ending conventions,
-- custom delimiters, empty fields, edge cases.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local m = require("coding_adventures.csv_parser")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- ---------------------------------------------------------------------------
-- Meta / version
-- ---------------------------------------------------------------------------

suite:add("meta/has_version", function()
    expect(m.VERSION).to_be_defined()
    expect(m.VERSION).to_be("0.1.0")
    return Verdict.pass()
end)

suite:add("meta/exposes_parse_function", function()
    expect(type(m.parse)).to_be("function")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Empty / trivial inputs
-- ---------------------------------------------------------------------------

suite:add("empty/empty_string", function()
    local rows = m.parse("")
    expect(#rows).to_be(0)
    return Verdict.pass()
end)

suite:add("empty/single_field_no_newline", function()
    local rows = m.parse("hello")
    expect(#rows).to_be(1)
    expect(#rows[1]).to_be(1)
    expect(rows[1][1]).to_be("hello")
    return Verdict.pass()
end)

suite:add("empty/single_row_no_trailing_newline", function()
    local rows = m.parse("a,b,c")
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"a", "b", "c"})
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Basic multi-row parsing
-- ---------------------------------------------------------------------------

suite:add("multi_row/lf_separator", function()
    local rows = m.parse("a,b,c\n1,2,3")
    expect(#rows).to_be(2)
    expect(rows[1]).to_equal({"a", "b", "c"})
    expect(rows[2]).to_equal({"1", "2", "3"})
    return Verdict.pass()
end)

suite:add("multi_row/crlf_separator", function()
    local rows = m.parse("a,b,c\r\n1,2,3")
    expect(#rows).to_be(2)
    expect(rows[1]).to_equal({"a", "b", "c"})
    expect(rows[2]).to_equal({"1", "2", "3"})
    return Verdict.pass()
end)

suite:add("multi_row/cr_separator", function()
    local rows = m.parse("a,b,c\r1,2,3")
    expect(#rows).to_be(2)
    expect(rows[1]).to_equal({"a", "b", "c"})
    expect(rows[2]).to_equal({"1", "2", "3"})
    return Verdict.pass()
end)

suite:add("multi_row/trailing_lf", function()
    local rows = m.parse("a,b\n1,2\n")
    expect(#rows).to_be(2)
    expect(rows[1]).to_equal({"a", "b"})
    expect(rows[2]).to_equal({"1", "2"})
    return Verdict.pass()
end)

suite:add("multi_row/trailing_crlf", function()
    local rows = m.parse("a,b\r\n1,2\r\n")
    expect(#rows).to_be(2)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Empty fields
-- ---------------------------------------------------------------------------

suite:add("empty_fields/leading", function()
    local rows = m.parse(",b,c")
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"", "b", "c"})
    return Verdict.pass()
end)

suite:add("empty_fields/trailing", function()
    local rows = m.parse("a,b,")
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"a", "b", ""})
    return Verdict.pass()
end)

suite:add("empty_fields/consecutive", function()
    local rows = m.parse("a,,c")
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"a", "", "c"})
    return Verdict.pass()
end)

suite:add("empty_fields/all_empty", function()
    local rows = m.parse(",,")
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"", "", ""})
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Quoted fields
-- ---------------------------------------------------------------------------

suite:add("quoted/single_field", function()
    local rows = m.parse('"hello"')
    expect(#rows).to_be(1)
    expect(rows[1][1]).to_be("hello")
    return Verdict.pass()
end)

suite:add("quoted/embedded_comma", function()
    local rows = m.parse('"a,b",c')
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"a,b", "c"})
    return Verdict.pass()
end)

suite:add("quoted/embedded_newline", function()
    local rows = m.parse('"line1\nline2",end')
    expect(#rows).to_be(1)
    expect(rows[1][1]).to_be("line1\nline2")
    expect(rows[1][2]).to_be("end")
    return Verdict.pass()
end)

suite:add("quoted/escaped_quote", function()
    -- RFC 4180: a literal " is represented as "" inside a quoted field
    local rows = m.parse('"say ""hi"""')
    expect(#rows).to_be(1)
    expect(rows[1][1]).to_be('say "hi"')
    return Verdict.pass()
end)

suite:add("quoted/empty_quoted_field", function()
    local rows = m.parse('""')
    expect(#rows).to_be(1)
    expect(rows[1][1]).to_be("")
    return Verdict.pass()
end)

suite:add("quoted/quoted_then_unquoted", function()
    local rows = m.parse('"foo",bar')
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"foo", "bar"})
    return Verdict.pass()
end)

suite:add("quoted/multiple_quoted_fields", function()
    local rows = m.parse('"a","b","c"')
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"a", "b", "c"})
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Custom delimiter
-- ---------------------------------------------------------------------------

suite:add("delimiter/semicolon", function()
    local rows = m.parse("a;b;c\n1;2;3", {delimiter = ";"})
    expect(#rows).to_be(2)
    expect(rows[1]).to_equal({"a", "b", "c"})
    expect(rows[2]).to_equal({"1", "2", "3"})
    return Verdict.pass()
end)

suite:add("delimiter/tab", function()
    local rows = m.parse("a\tb\tc", {delimiter = "\t"})
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"a", "b", "c"})
    return Verdict.pass()
end)

suite:add("delimiter/comma_literal_with_semicolon", function()
    local rows = m.parse("a,b;c", {delimiter = ";"})
    expect(#rows).to_be(1)
    expect(rows[1]).to_equal({"a,b", "c"})
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Multi-row realistic data
-- ---------------------------------------------------------------------------

suite:add("realistic/header_and_data_rows", function()
    local csv = "name,age,city\nAlice,30,\"New York\"\nBob,25,London"
    local rows = m.parse(csv)
    expect(#rows).to_be(3)
    expect(rows[1]).to_equal({"name", "age", "city"})
    expect(rows[2]).to_equal({"Alice", "30", "New York"})
    expect(rows[3]).to_equal({"Bob", "25", "London"})
    return Verdict.pass()
end)

suite:add("realistic/numeric_fields_as_strings", function()
    local rows = m.parse("1,2.5,-3,1e10")
    expect(rows[1]).to_equal({"1", "2.5", "-3", "1e10"})
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Error cases
-- ---------------------------------------------------------------------------

suite:add("errors/multi_char_delimiter", function()
    expect(function()
        m.parse("a,b", {delimiter = ",,"})
    end).to_throw()
    return Verdict.pass()
end)

suite:add("errors/non_string_delimiter", function()
    expect(function()
        m.parse("a,b", {delimiter = 44})
    end).to_throw()
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)

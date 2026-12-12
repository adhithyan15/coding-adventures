-- Tests for coding_adventures.display
--
-- Covers: DisplayConfig, DisplayDriver construction, put_char, puts_str,
--         snapshot, clear, newline, carriage return, tab, backspace,
--         cursor wrapping, and scrolling.
--
-- Lua 5.4 test_bootstrap suite.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local Display = require("coding_adventures.display")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- Helper: create a fresh driver with a zeroed memory buffer.
local function make_driver(cols, rows)
    cols = cols or 80
    rows = rows or 25
    local config = Display.DisplayConfig.new({columns=cols, rows=rows})
    local memory = {}
    for i = 1, cols * rows * 2 do memory[i] = 0 end
    local driver = Display.DisplayDriver.new(config, memory)
    return driver
end

-- ---------------------------------------------------------------------------
-- Version
-- ---------------------------------------------------------------------------

suite:add("version/has_version", function()
    expect(Display.VERSION).to_be_defined()
    expect(Display.VERSION).to_be("0.1.0")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- DisplayConfig
-- ---------------------------------------------------------------------------

suite:add("config/defaults_80x25", function()
    local cfg = Display.DisplayConfig.new()
    expect(cfg.columns).to_be(80)
    expect(cfg.rows).to_be(25)
    return Verdict.pass()
end)

suite:add("config/custom_dimensions", function()
    local cfg = Display.DisplayConfig.new({columns=40, rows=10})
    expect(cfg.columns).to_be(40)
    expect(cfg.rows).to_be(10)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- DisplayDriver construction
-- ---------------------------------------------------------------------------

suite:add("driver/initial_cursor_zero", function()
    local drv = make_driver()
    expect(drv.cursor_row).to_be(0)
    expect(drv.cursor_col).to_be(0)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- put_char — basic printable character
-- ---------------------------------------------------------------------------

suite:add("put_char/writes_character", function()
    local drv = make_driver(80, 25)
    drv:put_char(string.byte("H"))
    local snap = drv:snapshot()
    expect(snap.lines[1]).to_be("H")
    return Verdict.pass()
end)

suite:add("put_char/advances_cursor", function()
    local drv = make_driver(80, 25)
    drv:put_char(string.byte("A"))
    expect(drv.cursor_row).to_be(0)
    expect(drv.cursor_col).to_be(1)
    return Verdict.pass()
end)

suite:add("put_char/writes_sequence", function()
    local drv = make_driver(80, 25)
    drv:put_char(string.byte("H"))
    drv:put_char(string.byte("i"))
    local snap = drv:snapshot()
    expect(snap.lines[1]).to_be("Hi")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- puts_str
-- ---------------------------------------------------------------------------

suite:add("puts_str/writes_full_string", function()
    local drv = make_driver(80, 25)
    drv:puts_str("Hello World")
    local snap = drv:snapshot()
    expect(snap.lines[1]).to_be("Hello World")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- snapshot line count
-- ---------------------------------------------------------------------------

suite:add("snapshot/one_entry_per_row", function()
    local drv = make_driver(80, 25)
    local snap = drv:snapshot()
    expect(#snap.lines).to_be(25)
    return Verdict.pass()
end)

suite:add("snapshot/blank_rows_empty_strings", function()
    local drv = make_driver(80, 25)
    local snap = drv:snapshot()
    for _, line in ipairs(snap.lines) do
        expect(line).to_be("")
    end
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Newline (0x0A)
-- ---------------------------------------------------------------------------

suite:add("newline/moves_cursor_next_row", function()
    local drv = make_driver(80, 25)
    drv:puts_str("Hi")
    drv:put_char(0x0A)
    expect(drv.cursor_row).to_be(1)
    expect(drv.cursor_col).to_be(0)
    return Verdict.pass()
end)

suite:add("newline/writes_second_row", function()
    local drv = make_driver(80, 25)
    drv:puts_str("Row1")
    drv:put_char(0x0A)
    drv:puts_str("Row2")
    local snap = drv:snapshot()
    expect(snap.lines[1]).to_be("Row1")
    expect(snap.lines[2]).to_be("Row2")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Carriage return (0x0D)
-- ---------------------------------------------------------------------------

suite:add("cr/moves_cursor_col_zero", function()
    local drv = make_driver(80, 25)
    drv:puts_str("ABC")
    drv:put_char(0x0D)
    expect(drv.cursor_row).to_be(0)
    expect(drv.cursor_col).to_be(0)
    return Verdict.pass()
end)

suite:add("cr/overwrites_from_col_zero", function()
    local drv = make_driver(80, 25)
    drv:puts_str("XXXX")
    drv:put_char(0x0D)
    drv:puts_str("Hi")
    local snap = drv:snapshot()
    -- "Hi" overwrites the first two chars of "XXXX"
    expect(snap.lines[1]).to_be("HiXX")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Tab (0x09)
-- ---------------------------------------------------------------------------

suite:add("tab/next_multiple_of_8", function()
    local drv = make_driver(80, 25)
    drv:puts_str("AB")       -- cursor at col 2
    drv:put_char(0x09)       -- next tab stop is 8
    expect(drv.cursor_col).to_be(8)
    return Verdict.pass()
end)

suite:add("tab/from_col_zero", function()
    local drv = make_driver(80, 25)
    drv:put_char(0x09)
    expect(drv.cursor_col).to_be(8)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Backspace (0x08)
-- ---------------------------------------------------------------------------

suite:add("backspace/moves_left_one", function()
    local drv = make_driver(80, 25)
    drv:puts_str("AB")
    drv:put_char(0x08)
    expect(drv.cursor_col).to_be(1)
    return Verdict.pass()
end)

suite:add("backspace/clamps_at_col_zero", function()
    local drv = make_driver(80, 25)
    drv:put_char(0x08)
    expect(drv.cursor_col).to_be(0)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Line wrap
-- ---------------------------------------------------------------------------

suite:add("wrap/wraps_past_last_col", function()
    local drv = make_driver(5, 10)   -- only 5 columns wide
    drv:puts_str("ABCDE")            -- fills row 0 columns 0-4
    -- cursor should now be at row 1, col 0
    expect(drv.cursor_row).to_be(1)
    expect(drv.cursor_col).to_be(0)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Scrolling
-- ---------------------------------------------------------------------------

suite:add("scroll/shifts_content_up", function()
    local drv = make_driver(10, 3)   -- 3 rows, 10 cols
    drv:puts_str("Row0")
    drv:put_char(0x0A)
    drv:puts_str("Row1")
    drv:put_char(0x0A)
    drv:puts_str("Row2")
    drv:put_char(0x0A)  -- trigger scroll
    drv:puts_str("Row3")

    local snap = drv:snapshot()
    expect(snap.lines[1]).to_be("Row1")
    expect(snap.lines[2]).to_be("Row2")
    expect(snap.lines[3]).to_be("Row3")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- clear
-- ---------------------------------------------------------------------------

suite:add("clear/resets_cursor", function()
    local drv = make_driver(80, 25)
    drv:puts_str("stuff")
    drv:clear()
    expect(drv.cursor_row).to_be(0)
    expect(drv.cursor_col).to_be(0)
    return Verdict.pass()
end)

suite:add("clear/makes_all_lines_blank", function()
    local drv = make_driver(80, 5)
    drv:puts_str("Line 0")
    drv:put_char(0x0A)
    drv:puts_str("Line 1")
    drv:clear()
    local snap = drv:snapshot()
    for _, line in ipairs(snap.lines) do
        expect(line).to_be("")
    end
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)

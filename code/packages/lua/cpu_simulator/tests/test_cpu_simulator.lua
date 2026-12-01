-- test_cpu_simulator.lua — Tests for the cpu_simulator package
--
-- Tests cover:
--   1. Memory — read/write byte and word, bounds checking, load/dump
--   2. SparseMemory — same API, sparse behavior
--   3. RegisterFile — read/write, bit masking, dump

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local cpu_sim      = require("coding_adventures.cpu_simulator")
local Memory       = cpu_sim.Memory
local SparseMemory = cpu_sim.SparseMemory
local RegisterFile = cpu_sim.RegisterFile

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- ========================================================================
-- Memory tests
-- ========================================================================

suite:add("memory/initializes_to_0", function()
    local m = Memory.new(64)
    for i = 0, 63 do
        expect(m:read_byte(i)).to_be(0)
    end
    return Verdict.pass()
end)

suite:add("memory/read_write_byte_round_trip", function()
    local m = Memory.new(16)
    m:write_byte(0, 0xFF)
    m:write_byte(1, 0xAB)
    m:write_byte(15, 0x42)
    expect(m:read_byte(0)).to_be(0xFF)
    expect(m:read_byte(1)).to_be(0xAB)
    expect(m:read_byte(15)).to_be(0x42)
    return Verdict.pass()
end)

suite:add("memory/write_byte_masks_8_bits", function()
    local m = Memory.new(8)
    m:write_byte(0, 0x1FF)  -- should store 0xFF
    expect(m:read_byte(0)).to_be(0xFF)
    return Verdict.pass()
end)

suite:add("memory/read_word_little_endian", function()
    local m = Memory.new(8)
    -- Store 0x12345678 in little-endian at address 0
    m:write_byte(0, 0x78)
    m:write_byte(1, 0x56)
    m:write_byte(2, 0x34)
    m:write_byte(3, 0x12)
    expect(m:read_word(0)).to_be(0x12345678)
    return Verdict.pass()
end)

suite:add("memory/write_word_little_endian", function()
    local m = Memory.new(8)
    m:write_word(0, 0xDEADBEEF)
    expect(m:read_byte(0)).to_be(0xEF)  -- LSB first
    expect(m:read_byte(1)).to_be(0xBE)
    expect(m:read_byte(2)).to_be(0xAD)
    expect(m:read_byte(3)).to_be(0xDE)  -- MSB last
    return Verdict.pass()
end)

suite:add("memory/word_round_trip", function()
    local m = Memory.new(16)
    m:write_word(0, 0xCAFEBABE)
    m:write_word(4, 0x00000001)
    m:write_word(8, 0xFFFFFFFF)
    expect(m:read_word(0)).to_be(0xCAFEBABE)
    expect(m:read_word(4)).to_be(0x00000001)
    expect(m:read_word(8)).to_be(0xFFFFFFFF)
    return Verdict.pass()
end)

suite:add("memory/load_bytes_sequential", function()
    local m = Memory.new(16)
    m:load_bytes(4, { 0x01, 0x02, 0x03, 0x04 })
    expect(m:read_byte(4)).to_be(0x01)
    expect(m:read_byte(5)).to_be(0x02)
    expect(m:read_byte(6)).to_be(0x03)
    expect(m:read_byte(7)).to_be(0x04)
    return Verdict.pass()
end)

suite:add("memory/dump_slice", function()
    local m = Memory.new(16)
    m:load_bytes(2, { 0xAA, 0xBB, 0xCC })
    local bytes = m:dump(2, 3)
    expect(bytes).to_equal({ 0xAA, 0xBB, 0xCC })
    return Verdict.pass()
end)

suite:add("memory/oob_read_raises", function()
    local m = Memory.new(8)
    expect(function() m:read_byte(8) end).to_throw()
    return Verdict.pass()
end)

suite:add("memory/oob_write_raises", function()
    local m = Memory.new(8)
    expect(function() m:write_byte(-1, 0) end).to_throw()
    return Verdict.pass()
end)

suite:add("memory/new_rejects_size_lt_1", function()
    expect(function() Memory.new(0) end).to_throw()
    return Verdict.pass()
end)

-- ========================================================================
-- SparseMemory tests
-- ========================================================================

suite:add("sparse_memory/reads_0_unwritten", function()
    local m = SparseMemory.new(1024 * 1024)
    expect(m:read_byte(0)).to_be(0)
    expect(m:read_byte(65535)).to_be(0)
    expect(m:read_word(0)).to_be(0)
    return Verdict.pass()
end)

suite:add("sparse_memory/byte_round_trip", function()
    local m = SparseMemory.new(1024)
    m:write_byte(500, 0x7F)
    expect(m:read_byte(500)).to_be(0x7F)
    return Verdict.pass()
end)

suite:add("sparse_memory/writing_0_removes_entry", function()
    local m = SparseMemory.new(1024)
    m:write_byte(100, 0x42)
    m:write_byte(100, 0x00)  -- should remove the entry
    expect(m:read_byte(100)).to_be(0)
    expect(m.data[100]).to_be_nil()  -- verify sparse behavior
    return Verdict.pass()
end)

suite:add("sparse_memory/word_round_trip", function()
    local m = SparseMemory.new(65536)
    m:write_word(1000, 0xABCDEF01)
    expect(m:read_word(1000)).to_be(0xABCDEF01)
    return Verdict.pass()
end)

suite:add("sparse_memory/load_bytes_and_dump", function()
    local m = SparseMemory.new(65536)
    m:load_bytes(200, { 0x11, 0x22, 0x33 })
    local bytes = m:dump(200, 3)
    expect(bytes).to_equal({ 0x11, 0x22, 0x33 })
    return Verdict.pass()
end)

-- ========================================================================
-- RegisterFile tests
-- ========================================================================

suite:add("register_file/initializes_to_0", function()
    local rf = RegisterFile.new(16, 32)
    for i = 0, 15 do
        expect(rf:read(i)).to_be(0)
    end
    return Verdict.pass()
end)

suite:add("register_file/read_write_round_trip", function()
    local rf = RegisterFile.new(16, 32)
    rf:write(0,  0xDEADBEEF)
    rf:write(7,  12345)
    rf:write(15, 0)
    expect(rf:read(0)).to_be(0xDEADBEEF)
    expect(rf:read(7)).to_be(12345)
    expect(rf:read(15)).to_be(0)
    return Verdict.pass()
end)

suite:add("register_file/masks_32_bit", function()
    local rf = RegisterFile.new(4, 32)
    -- Write a value larger than 32 bits
    rf:write(0, 0x1FFFFFFFF)  -- only lower 32 bits should be stored
    expect(rf:read(0)).to_be(0xFFFFFFFF)
    return Verdict.pass()
end)

suite:add("register_file/masks_8_bit", function()
    local rf = RegisterFile.new(4, 8)
    rf:write(0, 0x1FF)  -- 511 decimal; only 0xFF should be kept
    expect(rf:read(0)).to_be(0xFF)
    return Verdict.pass()
end)

suite:add("register_file/num_regs_count", function()
    local rf = RegisterFile.new(32, 64)
    expect(rf:num_regs()).to_be(32)
    return Verdict.pass()
end)

suite:add("register_file/dump_keyed_by_name", function()
    local rf = RegisterFile.new(4, 32)
    rf:write(0, 10)
    rf:write(1, 20)
    rf:write(2, 30)
    rf:write(3, 40)
    local d = rf:dump()
    expect(d["R0"]).to_be(10)
    expect(d["R1"]).to_be(20)
    expect(d["R2"]).to_be(30)
    expect(d["R3"]).to_be(40)
    return Verdict.pass()
end)

suite:add("register_file/oob_read_raises", function()
    local rf = RegisterFile.new(4, 32)
    expect(function() rf:read(4) end).to_throw()
    return Verdict.pass()
end)

suite:add("register_file/oob_write_raises", function()
    local rf = RegisterFile.new(4, 32)
    expect(function() rf:write(-1, 0) end).to_throw()
    return Verdict.pass()
end)

suite:add("register_file/default_constructor_16x32", function()
    local rf = RegisterFile.new()
    expect(rf:num_regs()).to_be(16)
    expect(rf.bit_width).to_be(32)
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)

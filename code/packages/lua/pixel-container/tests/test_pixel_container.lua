-- Tests for coding_adventures.pixel_container (IC00)
--
-- Covers:
--   1. new            — dimensions stored, data length, initial values
--   2. pixel_at       — in-bounds reads, out-of-bounds returns 0,0,0,0
--   3. set_pixel      — write and read back, out-of-bounds no-op
--   4. fill_pixels    — all pixels overwritten
--   5. clone          — deep copy, no aliasing
--   6. equals         — pixel-exact comparison, dimension mismatch
--   7. error handling — invalid constructor arguments
--   8. edge cases     — 1x1 images, corner pixels, boundary pixels

package.path = table.concat({
    "../src/?.lua",
    "../src/?/init.lua",
    "../../test_bootstrap/src/?.lua",
    "../../test_bootstrap/src/?/init.lua",
    package.path,
}, ";")

local pc = require("coding_adventures.pixel_container")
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

-- ============================================================================
-- new
-- ============================================================================

add_test("new/stores_width_and_height", function()
    local c = pc.new(10, 20)
    expect(c.width).to_be(10)
    expect(c.height).to_be(20)
end)

add_test("new/data_table_has_width_times_height_times_4_entries", function()
    local c = pc.new(5, 3)
    expect(#c.data).to_be(5 * 3 * 4)
end)

add_test("new/all_bytes_are_initialised_to_0", function()
    local c = pc.new(4, 4)
    for i = 1, #c.data do
        expect(c.data[i]).to_be(0)
    end
end)

add_test("new/one_by_one_container_has_exactly_4_bytes", function()
    local c = pc.new(1, 1)
    expect(#c.data).to_be(4)
end)

add_test("new/raises_error_for_width_0", function()
    expect(function() pc.new(0, 1) end).to_throw()
end)

add_test("new/raises_error_for_height_0", function()
    expect(function() pc.new(1, 0) end).to_throw()
end)

add_test("new/raises_error_for_negative_width", function()
    expect(function() pc.new(-1, 1) end).to_throw()
end)

add_test("new/raises_error_for_non_integer_width", function()
    expect(function() pc.new(2.5, 1) end).to_throw()
end)

add_test("new/exports_version_string", function()
    expect(type(pc.VERSION)).to_be("string")
end)

add_test("new/uses_compact_logical_byte_storage", function()
    local c = pc.new(512, 512)
    expect(#c.data).to_be(512 * 512 * 4)
    expect(next(c.data)).to_be_nil()
    expect(c.data[1]).to_be(0)
    expect(c.data[#c.data]).to_be(0)
end)

add_test("new/constructs_compact_storage_from_exact_binary_byte_string", function()
    local c = pc.from_bytes(2, 1, string.char(1, 2, 3, 4, 5, 6, 7, 8))
    expect(#c.data).to_be(8)
    expect(next(c.data)).to_be_nil()
    expect({pc.pixel_at(c, 0, 0)}).to_equal({1, 2, 3, 4})
    expect({pc.pixel_at(c, 1, 0)}).to_equal({5, 6, 7, 8})
    c.data[8] = 99
    expect(select(4, pc.pixel_at(c, 1, 0))).to_be(99)
end)

add_test("new/rejects_binary_storage_with_mismatched_byte_length", function()
    expect(function() pc.from_bytes(1, 1, "\0\0\0") end).to_throw()
end)

add_test("new/constructs_compact_storage_from_byte_chunks_without_full_join", function()
    local c = pc.from_byte_chunks(2, 1, {
        string.char(1, 2, 3),
        string.char(4, 5),
        string.char(6, 7, 8),
    })
    expect(#c.data).to_be(8)
    expect({pc.pixel_at(c, 0, 0)}).to_equal({1, 2, 3, 4})
    expect({pc.pixel_at(c, 1, 0)}).to_equal({5, 6, 7, 8})
end)

-- ============================================================================
-- pixel_at
-- ============================================================================

add_test("pixel_at/fresh_container_returns_zeros_for_in_bounds_pixel", function()
    local c = pc.new(8, 8)
    local r, g, b, a = pc.pixel_at(c, 3, 5)
    expect(r).to_be(0)
    expect(g).to_be(0)
    expect(b).to_be(0)
    expect(a).to_be(0)
end)

add_test("pixel_at/returns_zeros_for_x_out_of_bounds_right", function()
    local c = pc.new(4, 4)
    local r, g, b, a = pc.pixel_at(c, 4, 0)
    expect(r).to_be(0)
    expect(g).to_be(0)
    expect(b).to_be(0)
    expect(a).to_be(0)
end)

add_test("pixel_at/returns_zeros_for_y_out_of_bounds_bottom", function()
    local c = pc.new(4, 4)
    local r, g, b, a = pc.pixel_at(c, 0, 4)
    expect(r).to_be(0)
    expect(g).to_be(0)
    expect(b).to_be(0)
    expect(a).to_be(0)
end)

add_test("pixel_at/returns_zeros_for_negative_x", function()
    local c = pc.new(4, 4)
    local r, g, b, a = pc.pixel_at(c, -1, 0)
    expect(r).to_be(0)
    expect(g).to_be(0)
    expect(b).to_be(0)
    expect(a).to_be(0)
end)

add_test("pixel_at/returns_zeros_for_negative_y", function()
    local c = pc.new(4, 4)
    local r, g, b, a = pc.pixel_at(c, 0, -1)
    expect(r).to_be(0)
    expect(g).to_be(0)
    expect(b).to_be(0)
    expect(a).to_be(0)
end)

-- ============================================================================
-- set_pixel / pixel_at round-trip
-- ============================================================================

add_test("set_pixel/set_and_read_back_at_0_0", function()
    local c = pc.new(10, 10)
    pc.set_pixel(c, 0, 0, 255, 128, 64, 200)
    local r, g, b, a = pc.pixel_at(c, 0, 0)
    expect(r).to_be(255)
    expect(g).to_be(128)
    expect(b).to_be(64)
    expect(a).to_be(200)
end)

add_test("set_pixel/set_and_read_back_at_bottom_right", function()
    local c = pc.new(5, 7)
    pc.set_pixel(c, 4, 6, 10, 20, 30, 40)
    local r, g, b, a = pc.pixel_at(c, 4, 6)
    expect(r).to_be(10)
    expect(g).to_be(20)
    expect(b).to_be(30)
    expect(a).to_be(40)
end)

add_test("set_pixel/setting_one_pixel_does_not_disturb_neighbours", function()
    local c = pc.new(3, 3)
    pc.set_pixel(c, 1, 1, 100, 101, 102, 103)
    -- Adjacent pixels should still be 0
    local r0 = pc.pixel_at(c, 0, 1)
    expect(r0).to_be(0)
    local r2 = pc.pixel_at(c, 2, 1)
    expect(r2).to_be(0)
    -- Centre pixel should have the set value
    local r, _, _, a = pc.pixel_at(c, 1, 1)
    expect(r).to_be(100)
    expect(a).to_be(103)
end)

add_test("set_pixel/noop_for_x_eq_width", function()
    local c = pc.new(4, 4)
    -- Should not error and should not corrupt any data
    pc.set_pixel(c, 4, 0, 255, 255, 255, 255)
    local r = pc.pixel_at(c, 3, 0)
    expect(r).to_be(0)
end)

add_test("set_pixel/noop_for_negative_coordinates", function()
    local c = pc.new(4, 4)
    pc.set_pixel(c, -1, -1, 255, 255, 255, 255)
    local r = pc.pixel_at(c, 0, 0)
    expect(r).to_be(0)
end)

add_test("set_pixel/alpha_channel_stores_0_and_255_correctly", function()
    local c = pc.new(2, 1)
    pc.set_pixel(c, 0, 0, 0, 0, 0, 0)
    pc.set_pixel(c, 1, 0, 0, 0, 0, 255)
    local _, _, _, a0 = pc.pixel_at(c, 0, 0)
    local _, _, _, a1 = pc.pixel_at(c, 1, 0)
    expect(a0).to_be(0)
    expect(a1).to_be(255)
end)

add_test("set_pixel/overwriting_a_pixel_replaces_previous_value", function()
    local c = pc.new(3, 3)
    pc.set_pixel(c, 2, 2, 10, 20, 30, 40)
    pc.set_pixel(c, 2, 2, 50, 60, 70, 80)
    local r, g, b, a = pc.pixel_at(c, 2, 2)
    expect(r).to_be(50)
    expect(g).to_be(60)
    expect(b).to_be(70)
    expect(a).to_be(80)
end)

-- ============================================================================
-- fill_pixels
-- ============================================================================

add_test("fill_pixels/sets_every_pixel_to_given_rgba", function()
    local c = pc.new(4, 4)
    pc.fill_pixels(c, 255, 0, 128, 255)
    for y = 0, 3 do
        for x = 0, 3 do
            local r, g, b, a = pc.pixel_at(c, x, y)
            expect(r).to_be(255)
            expect(g).to_be(0)
            expect(b).to_be(128)
            expect(a).to_be(255)
        end
    end
end)

add_test("fill_pixels/fill_with_all_zero_clears_image", function()
    local c = pc.new(3, 3)
    pc.set_pixel(c, 1, 1, 200, 200, 200, 200)
    pc.fill_pixels(c, 0, 0, 0, 0)
    for i = 1, #c.data do
        expect(c.data[i]).to_be(0)
    end
end)

add_test("fill_pixels/fill_works_on_1x1_container", function()
    local c = pc.new(1, 1)
    pc.fill_pixels(c, 77, 88, 99, 111)
    local r, g, b, a = pc.pixel_at(c, 0, 0)
    expect(r).to_be(77)
    expect(g).to_be(88)
    expect(b).to_be(99)
    expect(a).to_be(111)
end)

-- ============================================================================
-- clone
-- ============================================================================

add_test("clone/same_dimensions_as_original", function()
    local c = pc.new(6, 8)
    local d = pc.clone(c)
    expect(d.width).to_be(c.width)
    expect(d.height).to_be(c.height)
end)

add_test("clone/contains_same_pixel_values", function()
    local c = pc.new(3, 3)
    pc.set_pixel(c, 1, 1, 12, 34, 56, 78)
    local d = pc.clone(c)
    local r, g, b, a = pc.pixel_at(d, 1, 1)
    expect(r).to_be(12)
    expect(g).to_be(34)
    expect(b).to_be(56)
    expect(a).to_be(78)
end)

add_test("clone/modifying_clone_does_not_affect_original", function()
    local c = pc.new(3, 3)
    pc.set_pixel(c, 0, 0, 1, 2, 3, 4)
    local d = pc.clone(c)
    pc.set_pixel(d, 0, 0, 99, 99, 99, 99)
    local r = pc.pixel_at(c, 0, 0)
    expect(r).to_be(1)  -- original unchanged
end)

-- ============================================================================
-- equals
-- ============================================================================

add_test("equals/two_fresh_containers_with_same_dimensions_are_equal", function()
    local a = pc.new(4, 4)
    local b = pc.new(4, 4)
    expect(pc.equals(a, b)).to_be(true)
end)

add_test("equals/container_equals_its_clone", function()
    local c = pc.new(5, 5)
    pc.fill_pixels(c, 100, 101, 102, 103)
    expect(pc.equals(c, pc.clone(c))).to_be(true)
end)

add_test("equals/different_widths_are_not_equal", function()
    local a = pc.new(4, 4)
    local b = pc.new(5, 4)
    expect(pc.equals(a, b)).to_be(false)
end)

add_test("equals/different_heights_are_not_equal", function()
    local a = pc.new(4, 4)
    local b = pc.new(4, 5)
    expect(pc.equals(a, b)).to_be(false)
end)

add_test("equals/one_differing_pixel_is_not_equal", function()
    local a = pc.new(4, 4)
    local b = pc.clone(a)
    pc.set_pixel(b, 2, 2, 1, 0, 0, 0)
    expect(pc.equals(a, b)).to_be(false)
end)

os.exit(Harness.run_main(suite), true)

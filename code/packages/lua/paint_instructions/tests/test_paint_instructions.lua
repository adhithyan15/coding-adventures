package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local paint = require("coding_adventures.paint_instructions")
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

add_test("paint_instructions/builds_a_rect", function()
    local rect = paint.paint_rect(1, 2, 3, 4)
    expect(rect.kind).to_be("rect")
    expect(rect.width).to_be(3)
end)

add_test("paint_instructions/builds_a_scene", function()
    local scene = paint.paint_scene(10, 20, {})
    expect(scene.width).to_be(10)
    expect(scene.height).to_be(20)
end)

add_test("paint_rect/defaults_fill_to_opaque_black", function()
    local rect = paint.paint_rect(0, 0, 1, 1)
    expect(rect.fill).to_be("#000000")
end)

add_test("paint_rect/defaults_stroke_to_empty", function()
    local rect = paint.paint_rect(0, 0, 1, 1, "#ff0000")
    expect(rect.stroke).to_be("")
    expect(rect.stroke_width).to_be(0)
end)

add_test("paint_rect/accepts_explicit_stroke_and_stroke_width", function()
    local rect = paint.paint_rect(0, 0, 1, 1, "#ff0000", nil, "#00ff00", 2)
    expect(rect.stroke).to_be("#00ff00")
    expect(rect.stroke_width).to_be(2)
end)

add_test("paint_rect/copies_metadata_rather_than_aliasing", function()
    local meta = { role = "data" }
    local rect = paint.paint_rect(0, 0, 1, 1, "#000000", meta)
    meta.role = "mutated"
    expect(rect.metadata.role).to_be("data")
end)

add_test("paint_line/builds_a_line_instruction", function()
    local line = paint.paint_line(0, 0, 10, 10, "#000000", 1)
    expect(line.kind).to_be("line")
    expect(line.x1).to_be(0)
    expect(line.x2).to_be(10)
    expect(line.stroke).to_be("#000000")
end)

add_test("paint_glyph/builds_a_glyph_placement", function()
    local placement = paint.paint_glyph_placement(65, 0, 0)
    expect(placement.glyph_id).to_be(65)
end)

add_test("paint_glyph/builds_a_glyph_run", function()
    local run = paint.paint_glyph_run({
        paint.paint_glyph_placement(72, 0, 0),
        paint.paint_glyph_placement(105, 8, 0),
    }, "terminal-mono", 16, "#000000")
    expect(run.kind).to_be("glyph_run")
    expect(#run.glyphs).to_be(2)
    expect(run.font_ref).to_be("terminal-mono")
end)

add_test("paint_glyph/copies_glyph_list_rather_than_aliasing", function()
    local glyphs = { paint.paint_glyph_placement(65, 0, 0) }
    local run = paint.paint_glyph_run(glyphs, "f", 1, "#000000")
    glyphs[2] = paint.paint_glyph_placement(66, 1, 0)
    expect(#run.glyphs).to_be(1)
end)

add_test("transform2d/builds_an_identity_transform", function()
    local t = paint.identity_transform()
    expect(t.a).to_be(1)
    expect(t.b).to_be(0)
    expect(t.c).to_be(0)
    expect(t.d).to_be(1)
    expect(t.e).to_be(0)
    expect(t.f).to_be(0)
end)

add_test("transform2d/is_identity_transform_treats_nil_as_identity", function()
    expect(paint.is_identity_transform(nil)).to_be(true)
end)

add_test("transform2d/is_identity_transform_recognizes_non_identity", function()
    local t = paint.transform2d(2, 0, 0, 1, 0, 0)
    expect(paint.is_identity_transform(t)).to_be(false)
end)

add_test("paint_group/builds_a_plain_group_with_no_options", function()
    local group = paint.paint_group({ paint.paint_rect(0, 0, 1, 1) })
    expect(group.kind).to_be("group")
    expect(#group.children).to_be(1)
    expect(group.transform).to_be_nil()
    expect(group.opacity).to_be_nil()
end)

add_test("paint_group/accepts_opts", function()
    local t = paint.transform2d(2, 0, 0, 1, 0, 0)
    local group = paint.paint_group({}, { transform = t, opacity = 0.5, metadata = { k = "v" } })
    expect(group.transform).to_be(t)
    expect(group.opacity).to_be(0.5)
    expect(group.metadata.k).to_be("v")
end)

add_test("paint_clip/builds_a_clip_with_rectangle_bounds_and_children", function()
    local clip = paint.paint_clip(0, 0, 10, 10, { paint.paint_rect(0, 0, 1, 1) })
    expect(clip.kind).to_be("clip")
    expect(clip.width).to_be(10)
    expect(#clip.children).to_be(1)
end)

add_test("paint_layer/builds_a_plain_layer_with_no_options", function()
    local layer = paint.paint_layer({ paint.paint_rect(0, 0, 1, 1) })
    expect(layer.kind).to_be("layer")
    expect(layer.has_filters).to_be(false)
    expect(layer.blend_mode).to_be_nil()
end)

add_test("paint_layer/accepts_opts", function()
    local layer = paint.paint_layer({}, {
        has_filters = true,
        blend_mode = "multiply",
        opacity = 0.75,
    })
    expect(layer.has_filters).to_be(true)
    expect(layer.blend_mode).to_be("multiply")
    expect(layer.opacity).to_be(0.75)
end)

add_test("paint_path/still_builds_a_path_instruction", function()
    local path = paint.paint_path({ { kind = "move_to", x = 0, y = 0 } })
    expect(path.kind).to_be("path")
end)

os.exit(Harness.run_main(suite), true)

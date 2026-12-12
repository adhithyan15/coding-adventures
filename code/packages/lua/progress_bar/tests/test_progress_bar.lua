-- Tests for progress-bar.
--
-- This test suite mirrors the Go test suite (progress_test.go) to ensure
-- the Lua port has equivalent behavior. It runs under coding_adventures.test_bootstrap.
--
-- Because the Lua version is synchronous (no goroutines), we don't need
-- sleep() calls or concurrency tests. Instead, we can directly inspect
-- the output buffer after each :send() call.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local progress = require("coding_adventures.progress_bar")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Expect = tb.Expect
local Verdict = tb.Verdict
local expect = Expect.expect

-- ---------------------------------------------------------------------------
-- Helper: a string buffer that captures :write() calls
-- ---------------------------------------------------------------------------

local function MockWriter()
    local self = { buffer = "" }
    function self:write(str)
        self.buffer = self.buffer .. str
    end
    return self
end

-- ---------------------------------------------------------------------------
-- Helper: run a tracker and return its output
-- ---------------------------------------------------------------------------

local function run_tracker(total, label, events)
    local writer = MockWriter()
    local tracker = progress.new(total, writer, label)
    tracker:start()
    if events then
        for _, e in ipairs(events) do
            tracker:send(e)
        end
    end
    tracker:stop()
    return writer.buffer
end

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

-- ---------------------------------------------------------------------------
-- Tests for module metadata
-- ---------------------------------------------------------------------------

add_test("module/has_a_version", function()
    expect(progress.VERSION).to_be("0.1.0")
end)

add_test("module/exports_event_type_constants", function()
    expect(progress.STARTED).to_be("STARTED")
    expect(progress.FINISHED).to_be("FINISHED")
    expect(progress.SKIPPED).to_be("SKIPPED")
end)

add_test("module/exports_new_constructor", function()
    expect(type(progress.new)).to_be("function")
end)

add_test("module/exports_format_activity_for_testing", function()
    expect(type(progress._format_activity)).to_be("function")
end)

-- ---------------------------------------------------------------------------
-- Tests for Tracker construction
-- ---------------------------------------------------------------------------

add_test("construction/creates_tracker_with_correct_total", function()
    local writer = MockWriter()
    local tracker = progress.new(10, writer, "")
    expect(tracker.total).to_be(10)
end)

add_test("construction/creates_tracker_with_zero_completed", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, "")
    expect(tracker.completed).to_be(0)
end)

add_test("construction/creates_tracker_with_empty_building_set", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, "")
    local count = 0
    for _ in pairs(tracker.building) do count = count + 1 end
    expect(count).to_be(0)
end)

add_test("construction/stores_the_label", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, "Level")
    expect(tracker.label).to_be("Level")
end)

add_test("construction/defaults_label_to_empty_string_when_nil", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, nil)
    expect(tracker.label).to_be("")
end)

add_test("construction/uses_the_tracker_metatable", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, "")
    expect(getmetatable(tracker)).to_be(progress._Tracker)
end)

-- ---------------------------------------------------------------------------
-- Tests for event counting and basic rendering
-- ---------------------------------------------------------------------------

add_test("empty_tracker/shows_0_over_N_counter", function()
    local out = run_tracker(5, "", nil)
    expect(out).to_contain("0/5")
end)

add_test("empty_tracker/shows_waiting_for_idle_state", function()
    local out = run_tracker(5, "", nil)
    expect(out).to_contain("waiting...")
end)

add_test("started_event/does_not_increment_completed_counter", function()
    local out = run_tracker(5, "", {
        { type = progress.STARTED, name = "pkg-a" },
    })
    expect(out).to_contain("0/5")
end)

add_test("started_event/shows_item_name_in_building_list", function()
    local out = run_tracker(5, "", {
        { type = progress.STARTED, name = "pkg-a" },
    })
    expect(out).to_contain("pkg-a")
end)

add_test("started_event/shows_building_prefix", function()
    local out = run_tracker(5, "", {
        { type = progress.STARTED, name = "pkg-a" },
    })
    expect(out).to_contain("Building:")
end)

add_test("finished_event/increments_completed_counter", function()
    local out = run_tracker(1, "", {
        { type = progress.STARTED, name = "pkg-a" },
        { type = progress.FINISHED, name = "pkg-a", status = "built" },
    })
    expect(out).to_contain("1/1")
end)

add_test("finished_event/shows_done_when_all_items_complete", function()
    local out = run_tracker(1, "", {
        { type = progress.STARTED, name = "pkg-a" },
        { type = progress.FINISHED, name = "pkg-a", status = "built" },
    })
    expect(out).to_contain("done")
end)

add_test("finished_event/removes_item_from_building_set", function()
    local writer = MockWriter()
    local tracker = progress.new(2, writer, "")
    tracker:start()
    tracker:send({ type = progress.STARTED, name = "pkg-a" })
    tracker:send({ type = progress.FINISHED, name = "pkg-a", status = "built" })
    expect(tracker.building["pkg-a"]).to_be_nil()
end)

add_test("skipped_event/increments_completed_counter", function()
    local out = run_tracker(3, "", {
        { type = progress.SKIPPED, name = "pkg-b" },
    })
    expect(out).to_contain("1/3")
end)

add_test("skipped_event/does_not_add_to_building_set", function()
    local writer = MockWriter()
    local tracker = progress.new(3, writer, "")
    tracker:start()
    tracker:send({ type = progress.SKIPPED, name = "pkg-b" })
    expect(tracker.building["pkg-b"]).to_be_nil()
end)

add_test("mixed_events/counts_all_completed_items_correctly", function()
    local out = run_tracker(3, "", {
        { type = progress.SKIPPED, name = "pkg-a" },
        { type = progress.SKIPPED, name = "pkg-b" },
        { type = progress.STARTED, name = "pkg-c" },
        { type = progress.FINISHED, name = "pkg-c", status = "built" },
    })
    expect(out).to_contain("3/3")
end)

add_test("mixed_events/shows_done_when_all_items_processed", function()
    local out = run_tracker(3, "", {
        { type = progress.SKIPPED, name = "pkg-a" },
        { type = progress.SKIPPED, name = "pkg-b" },
        { type = progress.STARTED, name = "pkg-c" },
        { type = progress.FINISHED, name = "pkg-c", status = "built" },
    })
    expect(out).to_contain("done")
end)

-- ---------------------------------------------------------------------------
-- Tests for bar rendering
-- ---------------------------------------------------------------------------

add_test("bar_characters/contains_filled_block_character", function()
    local out = run_tracker(4, "", {
        { type = progress.SKIPPED, name = "a" },
        { type = progress.SKIPPED, name = "b" },
    })
    expect(out).to_contain("\u{2588}")
end)

add_test("bar_characters/contains_empty_block_character", function()
    local out = run_tracker(4, "", {
        { type = progress.SKIPPED, name = "a" },
        { type = progress.SKIPPED, name = "b" },
    })
    expect(out).to_contain("\u{2591}")
end)

add_test("bar_fully_filled/shows_20_filled_blocks", function()
    local out = run_tracker(1, "", {
        { type = progress.SKIPPED, name = "a" },
    })
    local full_bar = string.rep("\u{2588}", 20)
    expect(out).to_contain(full_bar)
end)

add_test("bar_empty/shows_20_empty_blocks", function()
    local out = run_tracker(5, "", nil)
    local empty_bar = string.rep("\u{2591}", 20)
    expect(out).to_contain(empty_bar)
end)

add_test("bar_proportional_fill/fills_half_the_bar_at_50_percent", function()
    local out = run_tracker(4, "", {
        { type = progress.SKIPPED, name = "a" },
        { type = progress.SKIPPED, name = "b" },
    })
    local half_bar = string.rep("\u{2588}", 10) .. string.rep("\u{2591}", 10)
    expect(out).to_contain(half_bar)
end)

add_test("bar_proportional_fill/fills_quarter_of_bar_at_25_percent", function()
    local out = run_tracker(4, "", {
        { type = progress.SKIPPED, name = "a" },
    })
    local quarter_bar = string.rep("\u{2588}", 5) .. string.rep("\u{2591}", 15)
    expect(out).to_contain(quarter_bar)
end)

add_test("bar_proportional_fill/caps_filled_at_bar_width_when_completed_exceeds_total", function()
    local out = run_tracker(2, "", {
        { type = progress.SKIPPED, name = "a" },
        { type = progress.SKIPPED, name = "b" },
        { type = progress.SKIPPED, name = "c" },
    })
    local full_bar = string.rep("\u{2588}", 20)
    expect(out).to_contain(full_bar)
end)

add_test("bar_zero_total/shows_empty_bar_without_crashing", function()
    local out = run_tracker(0, "", nil)
    local empty_bar = string.rep("\u{2591}", 20)
    expect(out).to_contain(empty_bar)
end)

-- ---------------------------------------------------------------------------
-- Tests for name truncation
-- ---------------------------------------------------------------------------

add_test("name_truncation/shows_first_3_names_alphabetically_with_plus_n_more", function()
    local out = run_tracker(10, "", {
        { type = progress.STARTED, name = "delta" },
        { type = progress.STARTED, name = "alpha" },
        { type = progress.STARTED, name = "charlie" },
        { type = progress.STARTED, name = "bravo" },
        { type = progress.STARTED, name = "echo" },
    })
    expect(out).to_contain("alpha")
    expect(out).to_contain("bravo")
    expect(out).to_contain("charlie")
    expect(out).to_contain("+2 more")
end)

add_test("name_truncation/shows_all_3_names_without_truncation_suffix", function()
    local out = run_tracker(10, "", {
        { type = progress.STARTED, name = "a" },
        { type = progress.STARTED, name = "b" },
        { type = progress.STARTED, name = "c" },
    })
    expect(out).is_not.to_contain("more")
end)

add_test("name_truncation/shows_single_name_without_truncation", function()
    local out = run_tracker(10, "", {
        { type = progress.STARTED, name = "solo" },
    })
    expect(out).to_contain("Building: solo")
    expect(out).is_not.to_contain("more")
end)

add_test("name_truncation/shows_two_names_without_truncation", function()
    local out = run_tracker(10, "", {
        { type = progress.STARTED, name = "zeta" },
        { type = progress.STARTED, name = "alpha" },
    })
    expect(out).to_contain("alpha")
    expect(out).to_contain("zeta")
    expect(out).is_not.to_contain("more")
end)

add_test("name_truncation/shows_plus_1_more_for_4_items", function()
    local out = run_tracker(10, "", {
        { type = progress.STARTED, name = "a" },
        { type = progress.STARTED, name = "b" },
        { type = progress.STARTED, name = "c" },
        { type = progress.STARTED, name = "d" },
    })
    expect(out).to_contain("+1 more")
end)

-- ---------------------------------------------------------------------------
-- Tests for elapsed time
-- ---------------------------------------------------------------------------

add_test("elapsed_time/shows_elapsed_time_with_s_suffix", function()
    local out = run_tracker(1, "", nil)
    expect(out).to_contain("s)")
end)

add_test("elapsed_time/shows_elapsed_time_in_parentheses", function()
    local out = run_tracker(1, "", nil)
    expect(out:find("%(.*s%)")).to_be_truthy()
end)

-- ---------------------------------------------------------------------------
-- Tests for labeled (flat) mode
-- ---------------------------------------------------------------------------

add_test("labeled_tracker/shows_the_label_prefix", function()
    local out = run_tracker(3, "Level", {
        { type = progress.SKIPPED, name = "a" },
    })
    expect(out).to_contain("Level")
end)

add_test("labeled_tracker/shows_the_counter_with_label", function()
    local out = run_tracker(3, "Level", {
        { type = progress.SKIPPED, name = "a" },
    })
    expect(out).to_contain("1/3")
end)

add_test("labeled_tracker/shows_label_before_the_bar", function()
    local out = run_tracker(3, "Level", {
        { type = progress.SKIPPED, name = "a" },
    })
    local label_pos = out:find("Level", 1, true)
    local bar_pos = out:find("%[")
    expect(label_pos).to_be_defined()
    expect(bar_pos).to_be_defined()
    expect(label_pos).to_be_less_than(bar_pos)
end)

-- ---------------------------------------------------------------------------
-- Tests for hierarchical progress
-- ---------------------------------------------------------------------------

add_test("hierarchical_progress/shows_parent_label_in_child_output", function()
    local writer = MockWriter()
    local parent = progress.new(3, writer, "Level")
    parent:start()

    local child = parent:child(2, "Package")
    child:send({ type = progress.STARTED, name = "pkg-a" })
    child:send({ type = progress.FINISHED, name = "pkg-a", status = "built" })
    child:send({ type = progress.SKIPPED, name = "pkg-b" })
    child:finish()

    parent:stop()

    expect(writer.buffer).to_contain("Level")
end)

add_test("hierarchical_progress/shows_item_names_in_child_output", function()
    local writer = MockWriter()
    local parent = progress.new(3, writer, "Level")
    parent:start()

    local child = parent:child(2, "Package")
    child:send({ type = progress.STARTED, name = "pkg-a" })
    child:send({ type = progress.FINISHED, name = "pkg-a", status = "built" })
    child:finish()

    parent:stop()

    expect(writer.buffer).to_contain("pkg-a")
end)

add_test("hierarchical_progress/advances_parent_completed_count_on_child_finish", function()
    local writer = MockWriter()
    local parent = progress.new(2, writer, "Level")
    parent:start()

    local child1 = parent:child(1, "Pkg")
    child1:send({ type = progress.SKIPPED, name = "a" })
    child1:finish()

    local child2 = parent:child(1, "Pkg")
    child2:send({ type = progress.SKIPPED, name = "b" })
    child2:finish()

    parent:stop()

    expect(writer.buffer).to_contain("2/2")
end)

add_test("hierarchical_progress/child_shares_parent_start_time", function()
    local writer = MockWriter()
    local parent = progress.new(2, writer, "Level")
    parent:start()

    local child = parent:child(1, "Pkg")
    expect(child.start_time).to_be(parent.start_time)

    child:finish()
    parent:stop()
end)

add_test("hierarchical_progress/child_shares_parent_writer", function()
    local writer = MockWriter()
    local parent = progress.new(2, writer, "Level")
    parent:start()

    local child = parent:child(1, "Pkg")
    expect(child.writer).to_be(writer)

    child:finish()
    parent:stop()
end)

add_test("hierarchical_progress/child_is_automatically_started", function()
    local writer = MockWriter()
    local parent = progress.new(2, writer, "Level")
    parent:start()

    local child = parent:child(1, "Pkg")
    expect(child._started).to_be(true)

    child:finish()
    parent:stop()
end)

add_test("hierarchical_progress/shows_parent_count_as_current_plus_1_for_active_child", function()
    local writer = MockWriter()
    local parent = progress.new(3, writer, "Level")
    parent:start()

    local child = parent:child(1, "Pkg")
    child:send({ type = progress.SKIPPED, name = "a" })

    expect(writer.buffer).to_contain("Level 1/3")

    child:finish()
    parent:stop()
end)

-- ---------------------------------------------------------------------------
-- Tests for :send() before :start()
-- ---------------------------------------------------------------------------

add_test("send_before_start/is_a_noop", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, "")
    tracker:send({ type = progress.STARTED, name = "pkg-a" })
    expect(writer.buffer).to_be("")
end)

add_test("send_before_start/does_not_modify_state", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, "")
    tracker:send({ type = progress.FINISHED, name = "pkg-a", status = "built" })
    expect(tracker.completed).to_be(0)
end)

-- ---------------------------------------------------------------------------
-- Tests for carriage return
-- ---------------------------------------------------------------------------

add_test("carriage_return/each_draw_starts_with_cr_for_line_overwriting", function()
    local out = run_tracker(3, "", {
        { type = progress.SKIPPED, name = "a" },
    })
    expect(out).to_contain("\r")
end)

-- ---------------------------------------------------------------------------
-- Tests for output padding
-- ---------------------------------------------------------------------------

add_test("output_padding/pads_output_to_at_least_80_characters_per_draw", function()
    local writer = MockWriter()
    local tracker = progress.new(1, writer, "")
    tracker:start()
    tracker:send({ type = progress.SKIPPED, name = "a" })

    expect(#writer.buffer).to_be_greater_than_or_equal(80)
    tracker:stop()
end)

-- ---------------------------------------------------------------------------
-- Tests for :stop()
-- ---------------------------------------------------------------------------

add_test("stop/appends_a_newline_at_the_end", function()
    local out = run_tracker(1, "", nil)
    expect(out:sub(-1)).to_be("\n")
end)

add_test("stop/performs_a_final_draw_before_newline", function()
    local out = run_tracker(1, "", {
        { type = progress.SKIPPED, name = "a" },
    })
    expect(out).to_contain("1/1")
    expect(out).to_contain("done")
end)

-- ---------------------------------------------------------------------------
-- Tests for format_activity helper (direct unit tests)
-- ---------------------------------------------------------------------------

add_test("format_activity/returns_waiting_when_empty_and_not_done", function()
    local result = progress._format_activity({}, 0, 5)
    expect(result).to_be("waiting...")
end)

add_test("format_activity/returns_done_when_empty_and_all_complete", function()
    local result = progress._format_activity({}, 5, 5)
    expect(result).to_be("done")
end)

add_test("format_activity/returns_done_when_completed_exceeds_total", function()
    local result = progress._format_activity({}, 6, 5)
    expect(result).to_be("done")
end)

add_test("format_activity/returns_building_name_for_single_item", function()
    local result = progress._format_activity({ alpha = true }, 0, 5)
    expect(result).to_be("Building: alpha")
end)

add_test("format_activity/returns_sorted_names_for_two_items", function()
    local result = progress._format_activity({ zeta = true, alpha = true }, 0, 5)
    expect(result).to_be("Building: alpha, zeta")
end)

add_test("format_activity/returns_sorted_names_for_three_items", function()
    local result = progress._format_activity({ charlie = true, alpha = true, bravo = true }, 0, 5)
    expect(result).to_be("Building: alpha, bravo, charlie")
end)

add_test("format_activity/truncates_with_plus_n_more_for_5_items", function()
    local building = {
        alpha = true, bravo = true, charlie = true,
        delta = true, echo = true,
    }
    local result = progress._format_activity(building, 0, 10)
    expect(result).to_contain("+2 more")
    expect(result:find("^Building: alpha")).to_be_truthy()
end)

add_test("format_activity/truncates_with_plus_1_more_for_4_items", function()
    local building = {
        alpha = true, bravo = true, charlie = true, delta = true,
    }
    local result = progress._format_activity(building, 0, 10)
    expect(result).to_contain("+1 more")
end)

add_test("format_activity/shows_exactly_3_names_in_truncated_output", function()
    local building = {
        alpha = true, bravo = true, charlie = true,
        delta = true, echo = true, foxtrot = true,
    }
    local result = progress._format_activity(building, 0, 10)
    expect(result).to_contain("alpha")
    expect(result).to_contain("bravo")
    expect(result).to_contain("charlie")
    expect(result).is_not.to_contain("delta")
    expect(result).is_not.to_contain("echo")
    expect(result).is_not.to_contain("foxtrot")
    expect(result).to_contain("+3 more")
end)

-- ---------------------------------------------------------------------------
-- Tests for line format (flat vs hierarchical vs labeled)
-- ---------------------------------------------------------------------------

add_test("line_format/flat_mode_starts_with_cr_bracket", function()
    local out = run_tracker(3, "", {
        { type = progress.SKIPPED, name = "a" },
    })
    expect(out:find("\r%[")).to_be_truthy()
end)

add_test("line_format/labeled_mode_starts_with_cr_label", function()
    local out = run_tracker(3, "Level", {
        { type = progress.SKIPPED, name = "a" },
    })
    expect(out).to_contain("\rLevel")
end)

add_test("line_format/hierarchical_mode_shows_parent_label_and_child_bar", function()
    local writer = MockWriter()
    local parent = progress.new(3, writer, "Level")
    parent:start()

    local child = parent:child(5, "Package")
    child:send({ type = progress.SKIPPED, name = "a" })

    local out = writer.buffer
    expect(out).to_contain("Level")
    expect(out).to_contain("1/5")

    child:finish()
    parent:stop()
end)

-- ---------------------------------------------------------------------------
-- Tests for multiple sequential operations
-- ---------------------------------------------------------------------------

add_test("sequential_operations/tracks_multiple_start_finish_pairs", function()
    local out = run_tracker(3, "", {
        { type = progress.STARTED, name = "pkg-a" },
        { type = progress.FINISHED, name = "pkg-a", status = "built" },
        { type = progress.STARTED, name = "pkg-b" },
        { type = progress.FINISHED, name = "pkg-b", status = "built" },
        { type = progress.STARTED, name = "pkg-c" },
        { type = progress.FINISHED, name = "pkg-c", status = "built" },
    })
    expect(out).to_contain("3/3")
    expect(out).to_contain("done")
end)

add_test("sequential_operations/handles_interleaved_starts_and_finishes", function()
    local writer = MockWriter()
    local tracker = progress.new(3, writer, "")
    tracker:start()

    tracker:send({ type = progress.STARTED, name = "a" })
    tracker:send({ type = progress.STARTED, name = "b" })
    expect(tracker.building["a"]).to_be(true)
    expect(tracker.building["b"]).to_be(true)

    tracker:send({ type = progress.FINISHED, name = "a", status = "ok" })
    expect(tracker.building["a"]).to_be_nil()
    expect(tracker.building["b"]).to_be(true)
    expect(tracker.completed).to_be(1)

    tracker:send({ type = progress.FINISHED, name = "b", status = "ok" })
    expect(tracker.building["b"]).to_be_nil()
    expect(tracker.completed).to_be(2)

    tracker:stop()
end)

-- ---------------------------------------------------------------------------
-- Tests for edge cases
-- ---------------------------------------------------------------------------

add_test("edge_cases/handles_finishing_item_that_was_never_started", function()
    local out = run_tracker(2, "", {
        { type = progress.FINISHED, name = "phantom", status = "ok" },
    })
    expect(out).to_contain("1/2")
end)

add_test("edge_cases/handles_total_of_1", function()
    local out = run_tracker(1, "", {
        { type = progress.SKIPPED, name = "only" },
    })
    expect(out).to_contain("1/1")
    expect(out).to_contain("done")
end)

add_test("edge_cases/handles_very_large_total", function()
    local out = run_tracker(10000, "", {
        { type = progress.SKIPPED, name = "first" },
    })
    expect(out).to_contain("1/10000")
end)

add_test("edge_cases/handles_empty_name", function()
    local out = run_tracker(1, "", {
        { type = progress.STARTED, name = "" },
    })
    expect(out).to_contain("Building:")
end)

add_test("edge_cases/handles_special_characters_in_name", function()
    local out = run_tracker(1, "", {
        { type = progress.STARTED, name = "pkg/sub-module" },
    })
    expect(out).to_contain("pkg/sub-module")
end)

-- ---------------------------------------------------------------------------
-- Tests for multiple children in sequence
-- ---------------------------------------------------------------------------

add_test("multiple_children/each_child_finish_advances_parent", function()
    local writer = MockWriter()
    local parent = progress.new(3, writer, "Level")
    parent:start()

    for i = 1, 3 do
        local child = parent:child(1, "Pkg")
        child:send({ type = progress.SKIPPED, name = "item-" .. i })
        child:finish()
    end

    expect(parent.completed).to_be(3)
    parent:stop()
end)

-- ---------------------------------------------------------------------------
-- Tests for draw state after each event type
-- ---------------------------------------------------------------------------

add_test("internal_state_tracking/started_adds_name_to_building_set", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, "")
    tracker:start()
    tracker:send({ type = progress.STARTED, name = "foo" })
    expect(tracker.building["foo"]).to_be(true)
    tracker:stop()
end)

add_test("internal_state_tracking/finished_removes_name_from_building_set", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, "")
    tracker:start()
    tracker:send({ type = progress.STARTED, name = "foo" })
    tracker:send({ type = progress.FINISHED, name = "foo", status = "ok" })
    expect(tracker.building["foo"]).to_be_nil()
    tracker:stop()
end)

add_test("internal_state_tracking/skipped_does_not_affect_building_set", function()
    local writer = MockWriter()
    local tracker = progress.new(5, writer, "")
    tracker:start()
    tracker:send({ type = progress.SKIPPED, name = "foo" })
    expect(tracker.building["foo"]).to_be_nil()
    tracker:stop()
end)

add_test("internal_state_tracking/completed_count_matches_expected_after_mixed_events", function()
    local writer = MockWriter()
    local tracker = progress.new(10, writer, "")
    tracker:start()
    tracker:send({ type = progress.SKIPPED, name = "a" })
    tracker:send({ type = progress.SKIPPED, name = "b" })
    tracker:send({ type = progress.STARTED, name = "c" })
    tracker:send({ type = progress.FINISHED, name = "c" })
    tracker:send({ type = progress.STARTED, name = "d" })
    tracker:send({ type = progress.STARTED, name = "e" })
    tracker:send({ type = progress.FINISHED, name = "d" })
    expect(tracker.completed).to_be(4)
    tracker:stop()
end)

os.exit(Harness.run_main(suite), true)

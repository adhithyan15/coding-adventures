-- Tests for coding_adventures.interrupt_handler
-- Coverage target: 95%+

package.path = table.concat({
    "../src/?.lua",
    "../src/?/init.lua",
    "../../test_bootstrap/src/?.lua",
    "../../test_bootstrap/src/?/init.lua",
    package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local IH = require("coding_adventures.interrupt_handler")

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if not ok then
            if getmetatable(err) == tb.Expect.AssertionError then
                return Verdict.fail("not-deep-equal", err.message)
            end
            error(err, 0)
        end
        return Verdict.pass()
    end)
end

-- ============================================================================
-- IDT tests
-- ============================================================================

test("IDT/creates_empty_idt", function()
    local idt = IH.IDT.new()
    expect(type(idt)).to_be("table")
end)

test("IDT/set_entry_and_get_entry_round_trip", function()
    local idt = IH.IDT.new()
    idt = idt:set_entry(32, { isr_address = 0x2000, present = true, privilege_level = 0 })
    local e = idt:get_entry(32)
    expect(e.isr_address).to_be(0x2000)
    expect(e.present).to_be(true)
    expect(e.privilege_level).to_be(0)
end)

test("IDT/get_entry_default_for_unset", function()
    local idt = IH.IDT.new()
    local e = idt:get_entry(5)
    expect(e.isr_address).to_be(0)
    expect(e.present).to_be(false)
    expect(e.privilege_level).to_be(0)
end)

test("IDT/set_entry_is_immutable", function()
    local idt1 = IH.IDT.new()
    local idt2 = idt1:set_entry(10, { isr_address = 0x5000, present = true })
    expect(idt1:get_entry(10).present).to_be(false)
    expect(idt2:get_entry(10).isr_address).to_be(0x5000)
end)

test("IDT/set_entry_rejects_out_of_range", function()
    local idt = IH.IDT.new()
    expect(function() idt:set_entry(256, { isr_address = 0 }) end).to_throw()
    expect(function() idt:set_entry(-1, { isr_address = 0 }) end).to_throw()
end)

test("IDT/get_entry_rejects_out_of_range", function()
    local idt = IH.IDT.new()
    expect(function() idt:get_entry(256) end).to_throw()
end)

test("IDT/set_entry_overwrites_existing", function()
    local idt = IH.IDT.new()
    idt = idt:set_entry(0, { isr_address = 0x100, present = true })
    idt = idt:set_entry(0, { isr_address = 0x200, present = true })
    expect(idt:get_entry(0).isr_address).to_be(0x200)
end)

test("IDT/multiple_entries_coexist", function()
    local idt = IH.IDT.new()
    for i = 0, 10 do
        idt = idt:set_entry(i, { isr_address = i * 16, present = true })
    end
    for i = 0, 10 do
        expect(idt:get_entry(i).isr_address).to_be(i * 16)
    end
end)

-- ============================================================================
-- ISRRegistry tests
-- ============================================================================

test("ISRRegistry/creates_empty_registry", function()
    local r = IH.ISRRegistry.new()
    expect(r:has_handler(0)).to_be(false)
end)

test("ISRRegistry/register_and_has_handler", function()
    local r = IH.ISRRegistry.new()
    r = r:register(32, function() end)
    expect(r:has_handler(32)).to_be(true)
    expect(r:has_handler(33)).to_be(false)
end)

test("ISRRegistry/dispatch_calls_handler_with_frame_and_kernel", function()
    local r = IH.ISRRegistry.new()
    local called_with = {}
    r = r:register(32, function(frame, kernel)
        called_with.frame  = frame
        called_with.kernel = kernel
        return { ticks = kernel.ticks + 1 }
    end)
    local frame  = IH.Frame.new(0x1000, {}, 0, 32)
    local kernel = { ticks = 5 }
    local result = r:dispatch(32, frame, kernel)
    expect(result.ticks).to_be(6)
    expect(called_with.frame.pc).to_be(0x1000)
end)

test("ISRRegistry/dispatch_errors_when_no_handler", function()
    local r = IH.ISRRegistry.new()
    expect(function()
        r:dispatch(99, IH.Frame.new(0, {}, 0, 99), {})
    end).to_throw()
end)

test("ISRRegistry/register_is_immutable", function()
    local r1 = IH.ISRRegistry.new()
    local r2 = r1:register(1, function() end)
    expect(r1:has_handler(1)).to_be(false)
    expect(r2:has_handler(1)).to_be(true)
end)

test("ISRRegistry/overwrite_handler_on_reregister", function()
    local r = IH.ISRRegistry.new()
    r = r:register(5, function(_, k) return { v = k.v + 1 } end)
    r = r:register(5, function(_, k) return { v = k.v + 10 } end)
    local result = r:dispatch(5, IH.Frame.new(0, {}, 0, 5), { v = 0 })
    expect(result.v).to_be(10)
end)

-- ============================================================================
-- Frame tests
-- ============================================================================

test("Frame/new_creates_with_all_fields", function()
    local f = IH.Frame.new(0xCAFE, { x1 = 42 }, 0xDEAD, 32)
    expect(f.pc).to_be(0xCAFE)
    expect(f.registers.x1).to_be(42)
    expect(f.mstatus).to_be(0xDEAD)
    expect(f.mcause).to_be(32)
end)

test("Frame/new_defaults_zeros", function()
    local f = IH.Frame.new()
    expect(f.pc).to_be(0)
    expect(f.mstatus).to_be(0)
    expect(f.mcause).to_be(0)
end)

test("Frame/save_context_alias_for_new", function()
    local regs = { pc = 0, sp = 0xFF }
    local f = IH.Frame.save_context(regs, 0x1000, 0x3, 32)
    expect(f.pc).to_be(0x1000)
    expect(f.mstatus).to_be(0x3)
    expect(f.mcause).to_be(32)
end)

test("Frame/restore_context_returns_fields", function()
    local regs = { a0 = 7, a1 = 8 }
    local f = IH.Frame.new(0x2000, regs, 0xFF, 33)
    local r, pc, ms = f:restore_context()
    expect(pc).to_be(0x2000)
    expect(ms).to_be(0xFF)
    expect(r.a0).to_be(7)
end)

-- ============================================================================
-- Controller tests
-- ============================================================================

test("Controller/new_defaults", function()
    local c = IH.Controller.new()
    expect(c:pending_count()).to_be(0)
    expect(c:has_pending()).to_be(false)
    expect(c:next_pending()).to_be(-1)
    expect(c.enabled).to_be(true)
end)

test("Controller/raise_adds_pending", function()
    local c = IH.Controller.new()
    c = c:raise(32)
    expect(c:pending_count()).to_be(1)
end)

test("Controller/raise_is_idempotent", function()
    local c = IH.Controller.new()
    c = c:raise(32)
    c = c:raise(32)
    expect(c:pending_count()).to_be(1)
end)

test("Controller/raise_sorts_by_priority", function()
    local c = IH.Controller.new()
    c = c:raise(33)
    c = c:raise(32)
    c = c:raise(35)
    expect(c:next_pending()).to_be(32)
end)

test("Controller/has_pending_when_queued_and_enabled", function()
    local c = IH.Controller.new()
    c = c:raise(10)
    expect(c:has_pending()).to_be(true)
end)

test("Controller/has_pending_false_when_disabled", function()
    local c = IH.Controller.new()
    c = c:raise(10)
    c = c:disable()
    expect(c:has_pending()).to_be(false)
end)

test("Controller/next_pending_negative_one_when_disabled", function()
    local c = IH.Controller.new()
    c = c:raise(5)
    c = c:disable()
    expect(c:next_pending()).to_be(-1)
end)

test("Controller/acknowledge_removes_pending", function()
    local c = IH.Controller.new()
    c = c:raise(32):raise(33)
    c = c:acknowledge(32)
    expect(c:pending_count()).to_be(1)
    expect(c:next_pending()).to_be(33)
end)

test("Controller/enable_disable_toggles_flag", function()
    local c = IH.Controller.new()
    c = c:disable()
    expect(c.enabled).to_be(false)
    c = c:enable()
    expect(c.enabled).to_be(true)
end)

test("Controller/set_mask_masks_irq", function()
    local c = IH.Controller.new()
    c = c:raise(0)
    c = c:set_mask(0, true)
    expect(c:has_pending()).to_be(false)
    expect(c:next_pending()).to_be(-1)
end)

test("Controller/set_mask_unmask_restores_irq", function()
    local c = IH.Controller.new()
    c = c:raise(1)
    c = c:set_mask(1, true)
    expect(c:has_pending()).to_be(false)
    c = c:set_mask(1, false)
    expect(c:has_pending()).to_be(true)
end)

test("Controller/is_masked_returns_bool", function()
    local c = IH.Controller.new()
    expect(c:is_masked(5)).to_be(false)
    c = c:set_mask(5, true)
    expect(c:is_masked(5)).to_be(true)
end)

test("Controller/is_masked_false_above_31", function()
    local c = IH.Controller.new()
    expect(c:is_masked(32)).to_be(false)
    expect(c:is_masked(100)).to_be(false)
end)

test("Controller/set_mask_noop_above_31", function()
    local c = IH.Controller.new()
    local c2 = c:set_mask(32, true)
    expect(c2.mask_register).to_be(c.mask_register)
end)

test("Controller/clear_all_empties_pending", function()
    local c = IH.Controller.new()
    c = c:raise(10):raise(20):raise(30)
    c = c:clear_all()
    expect(c:pending_count()).to_be(0)
    expect(c:has_pending()).to_be(false)
end)

test("Controller/dispatch_calls_isr_and_acknowledges", function()
    local c = IH.Controller.new()
    c = c:register(32, function(_, kernel)
        return { ticks = kernel.ticks + 1 }
    end)
    c = c:raise(32)
    local frame  = IH.Frame.new(0x1000, {}, 0, 32)
    local kernel = { ticks = 0 }
    local c2, k2 = c:dispatch(frame, kernel)
    expect(k2.ticks).to_be(1)
    expect(c2:pending_count()).to_be(0)
end)

test("Controller/dispatch_unchanged_when_none_pending", function()
    local c = IH.Controller.new()
    local frame  = IH.Frame.new(0, {}, 0, 0)
    local kernel = { x = 99 }
    local _, k2 = c:dispatch(frame, kernel)
    expect(k2.x).to_be(99)
end)

test("Controller/dispatch_priority_lowest_first", function()
    local order = {}
    local c = IH.Controller.new()
    c = c:register(32, function(_, k) table.insert(order, 32); return k end)
    c = c:register(33, function(_, k) table.insert(order, 33); return k end)
    c = c:raise(33):raise(32)
    local frame = IH.Frame.new(0, {}, 0, 0)
    local k = {}
    c, k = c:dispatch(frame, k)
    c, k = c:dispatch(frame, k)
    expect(order).to_equal({ 32, 33 })
end)

test("Controller/nested_interrupt_raise_during_dispatch", function()
    -- While handling IRQ 32, the handler raises IRQ 33
    local handled = {}
    local c = IH.Controller.new()
    c = c:register(32, function(_, k)
        table.insert(handled, 32)
        k.ctrl = k.ctrl:raise(33)
        return k
    end)
    c = c:register(33, function(_, k)
        table.insert(handled, 33)
        return k
    end)
    c = c:raise(32)
    local frame = IH.Frame.new(0, {}, 0, 0)
    local k = { ctrl = c }
    c, k = c:dispatch(frame, k)
    -- Now dispatch the nested 33 from k.ctrl
    local _, _ = k.ctrl:dispatch(frame, k)
    expect(handled).to_equal({ 32, 33 })
end)

test("Controller/register_convenience_wrapper", function()
    local c = IH.Controller.new()
    c = c:register(5, function(_, k) return k end)
    expect(c.registry:has_handler(5)).to_be(true)
end)

test("Controller/immutability_raise", function()
    local c1 = IH.Controller.new()
    local c2 = c1:raise(10)
    expect(c1:pending_count()).to_be(0)
    expect(c2:pending_count()).to_be(1)
end)

os.exit(Harness.run_main(suite), true)

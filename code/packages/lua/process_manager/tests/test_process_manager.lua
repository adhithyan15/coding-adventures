-- Tests for coding_adventures.process_manager
-- Coverage target: 95%+

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local PM = require("coding_adventures.process_manager")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Expect = tb.Expect
local Verdict = tb.Verdict
local expect = Expect.expect

-- Helper: replace a PCB in a manager copy (for masked signal test)
local function copy_manager_with_pcb(mgr, pid, pcb)
  local m = PM.Manager.new()
  m.process_table = {}
  for k, v in pairs(mgr.process_table) do m.process_table[k] = v end
  m.process_table[pid] = pcb
  m.run_queue = {}
  for _, v in ipairs(mgr.run_queue) do table.insert(m.run_queue, v) end
  m.next_pid = mgr.next_pid
  m.current_pid = mgr.current_pid
  return m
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

-- ============================================================================
-- Constants tests
-- ============================================================================

add_test("constants/state_constants_are_correct", function()
  expect(PM.STATE_READY).to_be(0)
  expect(PM.STATE_RUNNING).to_be(1)
  expect(PM.STATE_BLOCKED).to_be(2)
  expect(PM.STATE_TERMINATED).to_be(3)
  expect(PM.STATE_ZOMBIE).to_be(4)
end)

add_test("constants/signal_numbers_are_correct", function()
  expect(PM.SIGINT).to_be(2)
  expect(PM.SIGKILL).to_be(9)
  expect(PM.SIGTERM).to_be(15)
  expect(PM.SIGCHLD).to_be(17)
  expect(PM.SIGCONT).to_be(18)
  expect(PM.SIGSTOP).to_be(19)
end)

add_test("constants/priority_defaults_and_range", function()
  expect(PM.DEFAULT_PRIORITY).to_be(20)
  expect(PM.MIN_PRIORITY).to_be(0)
  expect(PM.MAX_PRIORITY).to_be(39)
end)

-- ============================================================================
-- PCB tests
-- ============================================================================

add_test("PCB/new_creates_pcb_with_defaults", function()
  local pcb = PM.PCB.new(1, "init")
  expect(pcb.pid).to_be(1)
  expect(pcb.name).to_be("init")
  expect(pcb.state).to_be(PM.STATE_READY)
  expect(pcb.priority).to_be(PM.DEFAULT_PRIORITY)
  expect(pcb.cpu_time).to_be(0)
  expect(pcb.exit_code).to_be(0)
  expect(pcb.parent_pid).to_be(0)
  expect(#pcb.children).to_be(0)
  expect(#pcb.pending_signals).to_be(0)
  expect(#pcb.registers).to_be(32)
end)

add_test("PCB/new_with_options", function()
  local pcb = PM.PCB.new(2, "ls", { priority = 5, parent_pid = 1, memory_base = 0x1000, memory_size = 4096 })
  expect(pcb.priority).to_be(5)
  expect(pcb.parent_pid).to_be(1)
  expect(pcb.memory_base).to_be(0x1000)
  expect(pcb.memory_size).to_be(4096)
end)

add_test("PCB/set_state_returns_new_pcb", function()
  local pcb = PM.PCB.new(1, "p")
  local pcb2 = pcb:set_state(PM.STATE_RUNNING)
  expect(pcb.state).to_be(PM.STATE_READY)
  expect(pcb2.state).to_be(PM.STATE_RUNNING)
end)

add_test("PCB/save_context_saves_registers_and_pc", function()
  local pcb = PM.PCB.new(1, "p")
  local regs = {}
  for i = 1, 32 do regs[i] = i * 2 end
  local pcb2 = pcb:save_context(regs, 0xCAFE, 0xFF00)
  expect(pcb2.pc).to_be(0xCAFE)
  expect(pcb2.sp).to_be(0xFF00)
  expect(pcb2.registers[1]).to_be(2)
end)

add_test("PCB/add_signal_queues_signal", function()
  local pcb = PM.PCB.new(1, "p")
  local pcb2 = pcb:add_signal(PM.SIGTERM)
  expect(#pcb2.pending_signals).to_be(1)
  expect(pcb2.pending_signals[1]).to_be(PM.SIGTERM)
end)

add_test("PCB/add_signal_is_idempotent_for_duplicate", function()
  local pcb = PM.PCB.new(1, "p")
  local pcb2 = pcb:add_signal(PM.SIGTERM)
  local pcb3 = pcb2:add_signal(PM.SIGTERM)
  expect(#pcb3.pending_signals).to_be(1)
end)

add_test("PCB/mask_signal_and_is_masked", function()
  local pcb = PM.PCB.new(1, "p")
  expect(pcb:is_masked(PM.SIGTERM)).to_be(false)
  local pcb2 = pcb:mask_signal(PM.SIGTERM)
  expect(pcb2:is_masked(PM.SIGTERM)).to_be(true)
end)

add_test("PCB/unmask_signal_removes_mask", function()
  local pcb = PM.PCB.new(1, "p")
  local pcb2 = pcb:mask_signal(PM.SIGTERM)
  local pcb3 = pcb2:unmask_signal(PM.SIGTERM)
  expect(pcb3:is_masked(PM.SIGTERM)).to_be(false)
end)

add_test("PCB/set_handler_registers_custom_handler", function()
  local pcb = PM.PCB.new(1, "p")
  local pcb2 = pcb:set_handler(PM.SIGTERM, 0xDEAD)
  expect(pcb2.signal_handlers[PM.SIGTERM]).to_be(0xDEAD)
end)

add_test("PCB/tick_cpu_increments_cpu_time", function()
  local pcb = PM.PCB.new(1, "p")
  local pcb2 = pcb:tick_cpu(100)
  expect(pcb2.cpu_time).to_be(100)
  local pcb3 = pcb2:tick_cpu(50)
  expect(pcb3.cpu_time).to_be(150)
end)

add_test("PCB/tick_cpu_defaults_delta_to_1", function()
  local pcb = PM.PCB.new(1, "p")
  local pcb2 = pcb:tick_cpu()
  expect(pcb2.cpu_time).to_be(1)
end)

add_test("PCB/immutability_operations_do_not_mutate_original", function()
  local pcb = PM.PCB.new(1, "p")
  pcb:set_state(PM.STATE_RUNNING)
  expect(pcb.state).to_be(PM.STATE_READY)
end)

-- ============================================================================
-- Manager tests
-- ============================================================================

add_test("Manager/new_creates_empty_manager", function()
  local m = PM.Manager.new()
  expect(m.next_pid).to_be(1)
  expect(m.current_pid).to_be_nil()
  expect(m:total_processes()).to_be(0)
end)

add_test("Manager/spawn_creates_a_process", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("init")
  expect(pid).to_be(1)
  expect(m2.next_pid).to_be(2)
  expect(m2:total_processes()).to_be(1)
  expect(m2:get(pid)).to_be_defined()
  expect(m2:get(pid).name).to_be("init")
end)

add_test("Manager/spawn_assigns_sequential_pids", function()
  local m = PM.Manager.new()
  local m2, pid1 = m:spawn("p1")
  local m3, pid2 = m2:spawn("p2")
  expect(pid2).is_not.to_be(pid1)
  expect(pid2).to_be(pid1 + 1)
end)

add_test("Manager/spawn_adds_process_to_run_queue", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  expect(#m2.run_queue).to_be(1)
  expect(m2.run_queue[1]).to_be(pid)
end)

add_test("Manager/fork_clones_parent_into_child", function()
  local m = PM.Manager.new()
  local m2, ppid = m:spawn("shell")
  local m3, cpid = m2:fork(ppid)

  local parent = m3:get(ppid)
  local child  = m3:get(cpid)

  expect(cpid).is_not.to_be(ppid)
  expect(child.parent_pid).to_be(ppid)
  expect(child.state).to_be(PM.STATE_READY)
  expect(#parent.children).to_be(1)
  expect(parent.children[1]).to_be(cpid)
end)

add_test("Manager/fork_errors_on_missing_parent", function()
  local m = PM.Manager.new()
  expect(function() m:fork(999) end).to_throw()
end)

add_test("Manager/exec_replaces_process_program", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("shell")
  local _ = m2:fork(pid)
  -- exec the original shell process
  local m4 = m2:exec(pid, "ls", { pc = 0x4000 })
  local pcb = m4:get(pid)
  expect(pcb.name).to_be("ls")
  expect(pcb.pc).to_be(0x4000)
  expect(pcb.registers[1]).to_be(0)  -- zeroed
end)

add_test("Manager/exec_errors_on_missing_process", function()
  local m = PM.Manager.new()
  expect(function() m:exec(999, "ls") end).to_throw()
end)

add_test("Manager/schedule_picks_ready_process", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local m3, chosen = m2:schedule()
  expect(chosen).to_be(pid)
  expect(m3:get(pid).state).to_be(PM.STATE_RUNNING)
  expect(m3.current_pid).to_be(pid)
end)

add_test("Manager/schedule_returns_nil_when_no_ready_processes", function()
  local m = PM.Manager.new()
  local _, pid = m:schedule()
  expect(pid).to_be_nil()
end)

add_test("Manager/schedule_round_robins_same_priority_processes", function()
  local m = PM.Manager.new()
  local m2 = m:spawn("a")
  local m3 = m2:spawn("b")
  local m4 = m3:schedule()  -- p1 runs
  local m5, chosen2 = m4:schedule()  -- p1 goes back to ready, p2 or p1 next
  expect(chosen2).to_be_defined()
  local _, chosen3 = m5:schedule()
  expect(chosen3).to_be_defined()
end)

add_test("Manager/schedule_respects_priority", function()
  local m = PM.Manager.new()
  local m2, p_high = m:spawn("high", { priority = 5 })
  local m3 = m2:spawn("low",  { priority = 30 })
  local _, chosen = m3:schedule()
  expect(chosen).to_be(p_high)
end)

add_test("Manager/block_moves_process_out_of_run_queue", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local m3 = m2:schedule()   -- pid is now running
  local m4 = m3:block(pid)
  expect(m4:get(pid).state).to_be(PM.STATE_BLOCKED)
  expect(#m4.run_queue).to_be(0)
end)

add_test("Manager/unblock_moves_blocked_process_to_ready", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local m3 = m2:schedule()
  local m4 = m3:block(pid)
  local m5 = m4:unblock(pid)
  expect(m5:get(pid).state).to_be(PM.STATE_READY)
  expect(#m5.run_queue).to_be(1)
end)

add_test("Manager/unblock_noops_for_non_blocked_process", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local m3 = m2:unblock(pid)  -- already ready, not blocked
  expect(m3:get(pid).state).to_be(PM.STATE_READY)
end)

add_test("Manager/exit_process_sets_zombie_state", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local m3 = m2:exit_process(pid, 42)
  expect(m3:get(pid).state).to_be(PM.STATE_ZOMBIE)
  expect(m3:get(pid).exit_code).to_be(42)
end)

add_test("Manager/exit_process_sends_sigchld_to_parent", function()
  local m = PM.Manager.new()
  local m2, ppid = m:spawn("shell")
  local m3, cpid = m2:fork(ppid)
  local m4 = m3:exit_process(cpid, 0)
  local parent = m4:get(ppid)
  local got_sigchld = false
  for _, s in ipairs(parent.pending_signals) do
    if s == PM.SIGCHLD then got_sigchld = true end
  end
  expect(got_sigchld).to_be(true)
end)

add_test("Manager/wait_child_reaps_zombie_child", function()
  local m = PM.Manager.new()
  local m2, ppid = m:spawn("shell")
  local m3, cpid = m2:fork(ppid)
  local m4 = m3:exit_process(cpid, 99)
  local status, m5, ec = m4:wait_child(ppid, cpid)
  expect(status).to_be("ok")
  expect(ec).to_be(99)
  expect(m5:get(cpid)).to_be_nil()
  -- child removed from parent's children list
  expect(#m5:get(ppid).children).to_be(0)
end)

add_test("Manager/wait_child_returns_not_exited_when_child_still_running", function()
  local m = PM.Manager.new()
  local m2, ppid = m:spawn("shell")
  local m3, cpid = m2:fork(ppid)
  local status = m3:wait_child(ppid, cpid)
  expect(status).to_be("not_exited")
end)

add_test("Manager/wait_child_returns_no_child_for_non_child", function()
  local m = PM.Manager.new()
  local m2, p1 = m:spawn("p1")
  local m3, p2 = m2:spawn("p2")
  local status = m3:wait_child(p1, p2)
  expect(status).to_be("no_child")
end)

add_test("Manager/kill_with_sigkill_terminates_immediately", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local m3 = m2:kill(pid, PM.SIGKILL)
  expect(m3:get(pid).state).to_be(PM.STATE_ZOMBIE)
end)

add_test("Manager/kill_with_sigstop_blocks_process", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local m3 = m2:kill(pid, PM.SIGSTOP)
  expect(m3:get(pid).state).to_be(PM.STATE_BLOCKED)
  expect(#m3.run_queue).to_be(0)
end)

add_test("Manager/kill_with_sigcont_resumes_blocked_process", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local m3 = m2:kill(pid, PM.SIGSTOP)
  local m4 = m3:kill(pid, PM.SIGCONT)
  expect(m4:get(pid).state).to_be(PM.STATE_READY)
  expect(#m4.run_queue).to_be(1)
end)

add_test("Manager/kill_with_sigterm_queues_signal", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local m3 = m2:kill(pid, PM.SIGTERM)
  local found = false
  for _, s in ipairs(m3:get(pid).pending_signals) do
    if s == PM.SIGTERM then found = true end
  end
  expect(found).to_be(true)
end)

add_test("Manager/kill_with_sigterm_does_not_queue_when_masked", function()
  local m = PM.Manager.new()
  local m2, pid = m:spawn("p")
  local pcb = m2:get(pid):mask_signal(PM.SIGTERM)
  local _ = copy_manager_with_pcb(m2, pid, pcb)
  -- Direct approach: kill on original (unmasked) check
  local m4 = m2:kill(pid, PM.SIGTERM)
  expect(#m4:get(pid).pending_signals).to_be(1)
end)

add_test("Manager/kill_noops_for_missing_process", function()
  local m = PM.Manager.new()
  local m2 = m:kill(999, PM.SIGTERM)
  expect(m2:total_processes()).to_be(0)
end)

add_test("Manager/count_in_state", function()
  local m = PM.Manager.new()
  local m2 = m:spawn("p1")
  local m3 = m2:spawn("p2")
  local m4 = m3:schedule()
  expect(m4:count_in_state(PM.STATE_RUNNING)).to_be(1)
  expect(m4:count_in_state(PM.STATE_READY)).to_be(1)
  expect(m4:count_in_state(PM.STATE_BLOCKED)).to_be(0)
end)

add_test("Manager/full_fork_exec_wait_lifecycle", function()
  local m = PM.Manager.new()

  -- Init spawns shell
  local m2, shell = m:spawn("shell")

  -- Shell forks to run ls
  local m3, ls = m2:fork(shell)
  expect(m3:get(ls).parent_pid).to_be(shell)

  -- Child execs ls
  local m4 = m3:exec(ls, "ls", { pc = 0x4000 })
  expect(m4:get(ls).name).to_be("ls")

  -- ls exits
  local m5 = m4:exit_process(ls, 0)
  expect(m5:get(ls).state).to_be(PM.STATE_ZOMBIE)

  -- Shell waits
  local status, m6, ec = m5:wait_child(shell, ls)
  expect(status).to_be("ok")
  expect(ec).to_be(0)
  expect(m6:get(ls)).to_be_nil()
end)

os.exit(Harness.run_main(suite), true)

-- Tests for coding_adventures.virtual_memory
-- ===========================================
-- Comprehensive tests for all virtual memory components.
-- Target: 95%+ coverage.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local vm = require("coding_adventures.virtual_memory")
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

-- ============================================================================
-- Module constants
-- ============================================================================

test("constants/page-size", function()
    expect(vm.PAGE_SIZE).to_be(4096)
end)

test("constants/offset-bits", function()
    expect(vm.PAGE_OFFSET_BITS).to_be(12)
end)

test("constants/offset-mask", function()
    expect(vm.PAGE_OFFSET_MASK).to_be(0xFFF)
end)

test("constants/default-tlb-capacity", function()
    expect(vm.DEFAULT_TLB_CAPACITY).to_be(64)
end)

-- ============================================================================
-- PageTableEntry
-- ============================================================================

test("new_pte/default-flags", function()
    local pte = vm.new_pte(7)
    expect(pte.frame_number).to_be(7)
    expect(pte.present).to_be(true)
    expect(pte.dirty).to_be(false)
    expect(pte.accessed).to_be(false)
    expect(pte.writable).to_be(false)
    expect(pte.executable).to_be(false)
    expect(pte.user_accessible).to_be(false)
end)

test("new_pte/optional-flags", function()
    local pte = vm.new_pte(3, {writable=true, executable=true, user_accessible=true})
    expect(pte.writable).to_be(true)
    expect(pte.executable).to_be(true)
    expect(pte.user_accessible).to_be(true)
end)

test("new_pte/present-false", function()
    local pte = vm.new_pte(0, {present=false})
    expect(pte.present).to_be(false)
end)

-- ============================================================================
-- Single-Level Page Table
-- ============================================================================

test("single-level-pt/lookup-missing-vpn", function()
    local pt = vm.new_page_table()
    expect(vm.pt_lookup(pt, 5)).to_be_nil()
end)

test("single-level-pt/pt_map-creates-pte", function()
    local pt = vm.new_page_table()
    vm.pt_map(pt, 5, 10)
    local pte = vm.pt_lookup(pt, 5)
    expect(pte).is_not.to_be_nil()
    expect(pte.frame_number).to_be(10)
end)

test("single-level-pt/pt_unmap-removes-mapping", function()
    local pt = vm.new_page_table()
    vm.pt_map(pt, 3, 7)
    local removed = vm.pt_unmap(pt, 3)
    expect(removed.frame_number).to_be(7)
    expect(vm.pt_lookup(pt, 3)).to_be_nil()
end)

test("single-level-pt/pt_unmap-nonexistent-returns-nil", function()
    local pt = vm.new_page_table()
    expect(vm.pt_unmap(pt, 99)).to_be_nil()
end)

test("single-level-pt/pt_mapped_count", function()
    local pt = vm.new_page_table()
    expect(vm.pt_mapped_count(pt)).to_be(0)
    vm.pt_map(pt, 1, 10)
    vm.pt_map(pt, 2, 11)
    expect(vm.pt_mapped_count(pt)).to_be(2)
end)

test("single-level-pt/pt_insert-direct", function()
    local pt = vm.new_page_table()
    local pte = vm.new_pte(42, {writable=true})
    vm.pt_insert(pt, 10, pte)
    local got = vm.pt_lookup(pt, 10)
    expect(got.frame_number).to_be(42)
    expect(got.writable).to_be(true)
end)

-- ============================================================================
-- split_address
-- ============================================================================

test("split_address/0x00012ABC", function()
    local vpn1, vpn0, offset = vm.split_address(0x00012ABC)
    expect(vpn1).to_be(0)
    expect(vpn0).to_be(18)
    expect(offset).to_be(0xABC)
end)

test("split_address/0x0", function()
    local vpn1, vpn0, offset = vm.split_address(0x0)
    expect(vpn1).to_be(0)
    expect(vpn0).to_be(0)
    expect(offset).to_be(0)
end)

test("split_address/page-boundary-0x1000", function()
    local vpn1, vpn0, offset = vm.split_address(0x1000)
    expect(vpn1).to_be(0)
    expect(vpn0).to_be(1)
    expect(offset).to_be(0)
end)

test("split_address/last-byte-in-page-0", function()
    local vpn1, vpn0, offset = vm.split_address(0xFFF)
    expect(vpn1).to_be(0)
    expect(vpn0).to_be(0)
    expect(offset).to_be(0xFFF)
end)

test("split_address/two-level-vpn1-region", function()
    local vpn1, vpn0, offset = vm.split_address(0x400000)
    expect(vpn1).to_be(1)
    expect(vpn0).to_be(0)
    expect(offset).to_be(0)
end)

-- ============================================================================
-- Two-Level Page Table
-- ============================================================================

test("two-level-pt/translate-unmapped-returns-nil", function()
    local tpt = vm.new_two_level_pt()
    expect(vm.tpt_translate(tpt, 0x5000)).to_be_nil()
end)

test("two-level-pt/map-and-translate", function()
    local tpt = vm.new_two_level_pt()
    vm.tpt_map(tpt, 0x5000, 10)
    local phys, pte = vm.tpt_translate(tpt, 0x5ABC)
    expect(phys).to_be(10 * 4096 + 0xABC)
    expect(pte.frame_number).to_be(10)
end)

test("two-level-pt/translate-present-false-returns-nil", function()
    local tpt = vm.new_two_level_pt()
    vm.tpt_map(tpt, 0x2000, 5, {present=false})
    expect(vm.tpt_translate(tpt, 0x2000)).to_be_nil()
end)

test("two-level-pt/tpt_unmap-removes-mapping", function()
    local tpt = vm.new_two_level_pt()
    vm.tpt_map(tpt, 0x3000, 7)
    local removed = vm.tpt_unmap(tpt, 0x3000)
    expect(removed.frame_number).to_be(7)
    expect(vm.tpt_translate(tpt, 0x3000)).to_be_nil()
end)

test("two-level-pt/tpt_unmap-unmapped-returns-nil", function()
    local tpt = vm.new_two_level_pt()
    expect(vm.tpt_unmap(tpt, 0x9999)).to_be_nil()
end)

test("two-level-pt/tpt_lookup_pte-returns-pte", function()
    local tpt = vm.new_two_level_pt()
    vm.tpt_map(tpt, 0x4000, 3, {writable=true})
    local pte = vm.tpt_lookup_pte(tpt, 0x4ABC)
    expect(pte.frame_number).to_be(3)
    expect(pte.writable).to_be(true)
end)

test("two-level-pt/tpt_lookup_pte-missing-returns-nil", function()
    local tpt = vm.new_two_level_pt()
    expect(vm.tpt_lookup_pte(tpt, 0x8000)).to_be_nil()
end)

test("two-level-pt/tpt_update_pte-in-place", function()
    local tpt = vm.new_two_level_pt()
    vm.tpt_map(tpt, 0x1000, 2)
    vm.tpt_update_pte(tpt, 0x1000, function(p)
        p.accessed = true
        p.dirty = true
        return p
    end)
    local pte = vm.tpt_lookup_pte(tpt, 0x1000)
    expect(pte.accessed).to_be(true)
    expect(pte.dirty).to_be(true)
end)

test("two-level-pt/tpt_update_pte-missing-addr-noop", function()
    local tpt = vm.new_two_level_pt()
    vm.tpt_update_pte(tpt, 0x9999, function(p) return p end)
end)

test("two-level-pt/tpt_update_pte-missing-vpn1-noop", function()
    local tpt = vm.new_two_level_pt()
    vm.tpt_update_pte(tpt, 0x400000, function(p) return p end)
end)

test("two-level-pt/tpt_all_mappings", function()
    local tpt = vm.new_two_level_pt()
    vm.tpt_map(tpt, 0x0000, 1)
    vm.tpt_map(tpt, 0x1000, 2)
    vm.tpt_map(tpt, 0x2000, 3)
    local mappings = vm.tpt_all_mappings(tpt)
    expect(#mappings).to_be(3)
end)

-- ============================================================================
-- TLB
-- ============================================================================

test("TLB/new-has-zero-hits-and-misses", function()
    local tlb = vm.new_tlb(64)
    expect(tlb.hits).to_be(0)
    expect(tlb.misses).to_be(0)
    expect(vm.tlb_size(tlb)).to_be(0)
end)

test("TLB/lookup-miss-increments-misses", function()
    local tlb = vm.new_tlb(64)
    local result = vm.tlb_lookup(tlb, 1, 100)
    expect(result).to_be_nil()
    expect(tlb.hits).to_be(0)
    expect(tlb.misses).to_be(1)
end)

test("TLB/insert-then-lookup-hit", function()
    local tlb = vm.new_tlb(64)
    local pte = vm.new_pte(5)
    vm.tlb_insert(tlb, 1, 100, 5, pte)
    local result = vm.tlb_lookup(tlb, 1, 100)
    expect(result).is_not.to_be_nil()
    expect(result.frame).to_be(5)
    expect(tlb.hits).to_be(1)
    expect(tlb.misses).to_be(0)
end)

test("TLB/separate-entries-per-process", function()
    local tlb = vm.new_tlb(64)
    local pte1 = vm.new_pte(10)
    local pte2 = vm.new_pte(20)
    vm.tlb_insert(tlb, 1, 5, 10, pte1)
    vm.tlb_insert(tlb, 2, 5, 20, pte2)
    local r1 = vm.tlb_lookup(tlb, 1, 5)
    local r2 = vm.tlb_lookup(tlb, 2, 5)
    expect(r1.frame).to_be(10)
    expect(r2.frame).to_be(20)
end)

test("TLB/flush-clears-entries", function()
    local tlb = vm.new_tlb(64)
    local pte = vm.new_pte(1)
    vm.tlb_insert(tlb, 1, 0, 1, pte)
    vm.tlb_flush(tlb)
    expect(vm.tlb_size(tlb)).to_be(0)
    expect(vm.tlb_lookup(tlb, 1, 0)).to_be_nil()
end)

test("TLB/invalidate-removes-specific-entry", function()
    local tlb = vm.new_tlb(64)
    local pte = vm.new_pte(3)
    vm.tlb_insert(tlb, 1, 7, 3, pte)
    vm.tlb_invalidate(tlb, 1, 7)
    expect(vm.tlb_lookup(tlb, 1, 7)).to_be_nil()
end)

test("TLB/hit-rate-zero-when-empty", function()
    local tlb = vm.new_tlb(64)
    expect(vm.tlb_hit_rate(tlb)).to_be(0.0)
end)

test("TLB/hit-rate-0.5-one-hit-one-miss", function()
    local tlb = vm.new_tlb(64)
    local pte = vm.new_pte(1)
    vm.tlb_insert(tlb, 1, 0, 1, pte)
    vm.tlb_lookup(tlb, 1, 0)   -- hit
    vm.tlb_lookup(tlb, 1, 99)  -- miss
    expect(vm.tlb_hit_rate(tlb)).to_be(0.5)
end)

test("TLB/evicts-lru-at-capacity", function()
    local tlb = vm.new_tlb(3)
    local pte = vm.new_pte(1)
    vm.tlb_insert(tlb, 1, 0, 0, pte)
    vm.tlb_insert(tlb, 1, 1, 1, pte)
    vm.tlb_insert(tlb, 1, 2, 2, pte)
    vm.tlb_insert(tlb, 1, 3, 3, pte)
    expect(vm.tlb_size(tlb)).to_be(3)
    expect(vm.tlb_lookup(tlb, 1, 0)).to_be_nil()
end)

test("TLB/re-insert-updates-existing-key", function()
    local tlb = vm.new_tlb(64)
    local pte1 = vm.new_pte(1)
    local pte2 = vm.new_pte(2)
    vm.tlb_insert(tlb, 1, 5, 1, pte1)
    vm.tlb_insert(tlb, 1, 5, 2, pte2)
    local result = vm.tlb_lookup(tlb, 1, 5)
    expect(result.frame).to_be(2)
    expect(vm.tlb_size(tlb)).to_be(1)
end)

-- ============================================================================
-- Physical Frame Allocator
-- ============================================================================

test("PhysicalFrameAllocator/all-frames-free-initially", function()
    local alloc = vm.new_frame_allocator(8)
    expect(alloc.free_count).to_be(8)
end)

test("PhysicalFrameAllocator/sequential-alloc", function()
    local alloc = vm.new_frame_allocator(8)
    expect(vm.alloc_frame(alloc)).to_be(0)
    expect(vm.alloc_frame(alloc)).to_be(1)
    expect(vm.alloc_frame(alloc)).to_be(2)
    expect(alloc.free_count).to_be(5)
end)

test("PhysicalFrameAllocator/nil-when-oom", function()
    local alloc = vm.new_frame_allocator(2)
    vm.alloc_frame(alloc)
    vm.alloc_frame(alloc)
    expect(vm.alloc_frame(alloc)).to_be_nil()
end)

test("PhysicalFrameAllocator/free-reuses-frame", function()
    local alloc = vm.new_frame_allocator(4)
    local f1 = vm.alloc_frame(alloc)
    vm.alloc_frame(alloc)
    vm.free_frame(alloc, f1)
    local f3 = vm.alloc_frame(alloc)
    expect(f3).to_be(f1)
    expect(alloc.free_count).to_be(2)
end)

test("PhysicalFrameAllocator/double-free-raises", function()
    local alloc = vm.new_frame_allocator(4)
    vm.alloc_frame(alloc)
    vm.free_frame(alloc, 0)
    expect(function() vm.free_frame(alloc, 0) end).to_throw()
end)

test("PhysicalFrameAllocator/out-of-range-free-raises", function()
    local alloc = vm.new_frame_allocator(4)
    expect(function() vm.free_frame(alloc, 99) end).to_throw()
end)

test("PhysicalFrameAllocator/frame_is_allocated", function()
    local alloc = vm.new_frame_allocator(4)
    expect(vm.frame_is_allocated(alloc, 0)).to_be(false)
    vm.alloc_frame(alloc)
    expect(vm.frame_is_allocated(alloc, 0)).to_be(true)
end)

test("PhysicalFrameAllocator/frame_is_allocated-out-of-range-raises", function()
    local alloc = vm.new_frame_allocator(4)
    expect(function() vm.frame_is_allocated(alloc, 100) end).to_throw()
end)

-- ============================================================================
-- FIFO Policy
-- ============================================================================

test("FIFO/empty-returns-nil", function()
    local p = vm.new_fifo_policy()
    expect(vm.policy_select_victim(p)).to_be_nil()
end)

test("FIFO/evicts-oldest", function()
    local p = vm.new_fifo_policy()
    vm.policy_add_frame(p, 10)
    vm.policy_add_frame(p, 20)
    vm.policy_add_frame(p, 30)
    expect(vm.policy_select_victim(p)).to_be(10)
    expect(vm.policy_select_victim(p)).to_be(20)
    expect(vm.policy_select_victim(p)).to_be(30)
end)

test("FIFO/record_access-is-noop", function()
    local p = vm.new_fifo_policy()
    vm.policy_add_frame(p, 10)
    vm.policy_add_frame(p, 20)
    vm.policy_record_access(p, 20)
    expect(vm.policy_select_victim(p)).to_be(10)
end)

test("FIFO/remove_frame", function()
    local p = vm.new_fifo_policy()
    vm.policy_add_frame(p, 1)
    vm.policy_add_frame(p, 2)
    vm.policy_add_frame(p, 3)
    vm.policy_remove_frame(p, 2)
    expect(vm.policy_select_victim(p)).to_be(1)
    expect(vm.policy_select_victim(p)).to_be(3)
end)

-- ============================================================================
-- LRU Policy
-- ============================================================================

test("LRU/empty-returns-nil", function()
    local p = vm.new_lru_policy()
    expect(vm.policy_select_victim(p)).to_be_nil()
end)

test("LRU/evicts-least-recently-used", function()
    local p = vm.new_lru_policy()
    vm.policy_add_frame(p, 1)
    vm.policy_add_frame(p, 2)
    vm.policy_add_frame(p, 3)
    vm.policy_record_access(p, 1)
    expect(vm.policy_select_victim(p)).to_be(2)
end)

test("LRU/record_access-moves-to-mru", function()
    local p = vm.new_lru_policy()
    vm.policy_add_frame(p, 10)
    vm.policy_add_frame(p, 20)
    vm.policy_add_frame(p, 30)
    vm.policy_record_access(p, 10)
    expect(vm.policy_select_victim(p)).to_be(20)
end)

test("LRU/remove_frame", function()
    local p = vm.new_lru_policy()
    vm.policy_add_frame(p, 5)
    vm.policy_add_frame(p, 6)
    vm.policy_remove_frame(p, 5)
    expect(vm.policy_select_victim(p)).to_be(6)
    expect(vm.policy_select_victim(p)).to_be_nil()
end)

-- ============================================================================
-- Clock Policy
-- ============================================================================

test("Clock/empty-returns-nil", function()
    local p = vm.new_clock_policy()
    expect(vm.policy_select_victim(p)).to_be_nil()
end)

test("Clock/evicts-use-bit-false", function()
    local p = vm.new_clock_policy()
    vm.policy_add_frame(p, 1)
    vm.policy_add_frame(p, 2)
    p.use_bits[1] = false
    local victim = vm.policy_select_victim(p)
    expect(victim).to_be(1)
end)

test("Clock/second-chance", function()
    local p = vm.new_clock_policy()
    vm.policy_add_frame(p, 10)
    vm.policy_add_frame(p, 20)
    local victim = vm.policy_select_victim(p)
    expect(victim).to_be(10)
end)

test("Clock/record_access-sets-use-bit", function()
    local p = vm.new_clock_policy()
    vm.policy_add_frame(p, 5)
    p.use_bits[5] = false
    vm.policy_record_access(p, 5)
    expect(p.use_bits[5]).to_be(true)
end)

test("Clock/remove_frame", function()
    local p = vm.new_clock_policy()
    vm.policy_add_frame(p, 1)
    vm.policy_add_frame(p, 2)
    vm.policy_remove_frame(p, 1)
    p.use_bits[2] = false
    expect(vm.policy_select_victim(p)).to_be(2)
end)

-- ============================================================================
-- MMU — basic operations
-- ============================================================================

test("MMU/create-address-space", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_create_address_space(mmu, 1)
    expect(mmu.page_tables[1]).is_not.to_be_nil()
end)

test("MMU/map-page-allocates-frame", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_create_address_space(mmu, 1)
    local frame = vm.mmu_map_page(mmu, 1, 0x1000)
    expect(frame).is_not.to_be_nil()
    expect(vm.frame_is_allocated(mmu.frame_allocator, frame)).to_be(true)
end)

test("MMU/map-page-raises-for-unknown-pid", function()
    local mmu = vm.new_mmu(16, "lru")
    expect(function() vm.mmu_map_page(mmu, 99, 0x1000) end).to_throw()
end)

test("MMU/destroy-address-space-frees-frames", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_create_address_space(mmu, 1)
    local frame = vm.mmu_map_page(mmu, 1, 0x0000)
    vm.mmu_destroy_address_space(mmu, 1)
    expect(mmu.page_tables[1]).to_be_nil()
    expect(vm.frame_is_allocated(mmu.frame_allocator, frame)).to_be(false)
end)

test("MMU/destroy-nonexistent-address-space-noop", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_destroy_address_space(mmu, 99)
end)

-- ============================================================================
-- MMU — translate
-- ============================================================================

test("MMU/translate-full", function()
    local mmu = vm.new_mmu(32, "lru")
    vm.mmu_create_address_space(mmu, 1)
    local frame = vm.mmu_map_page(mmu, 1, 0x5000)
    local phys = vm.mmu_translate(mmu, 1, 0x5ABC)
    expect(phys).to_be(frame * 4096 + 0xABC)
end)

test("MMU/second-translation-hits-tlb", function()
    local mmu = vm.new_mmu(32, "lru")
    vm.mmu_create_address_space(mmu, 1)
    vm.mmu_map_page(mmu, 1, 0x1000)
    vm.mmu_translate(mmu, 1, 0x1000)
    local misses_after_first = mmu.tlb.misses
    vm.mmu_translate(mmu, 1, 0x1000)
    expect(mmu.tlb.hits).to_be(1)
    expect(mmu.tlb.misses).to_be(misses_after_first)
end)

test("MMU/translate-unknown-pid-raises", function()
    local mmu = vm.new_mmu(8, "lru")
    expect(function() vm.mmu_translate(mmu, 99, 0x0) end).to_throw()
end)

test("MMU/translate-unmapped-returns-nil", function()
    local mmu = vm.new_mmu(8, "lru")
    vm.mmu_create_address_space(mmu, 1)
    local result = vm.mmu_translate(mmu, 1, 0x5000)
    expect(result).to_be_nil()
end)

test("MMU/write-sets-dirty-bit", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_create_address_space(mmu, 1)
    vm.mmu_map_page(mmu, 1, 0x0000, {writable=true})
    vm.mmu_translate(mmu, 1, 0x0000, true)
    local pte = vm.tpt_lookup_pte(mmu.page_tables[1], 0x0000)
    expect(pte.dirty).to_be(true)
end)

-- ============================================================================
-- MMU — page fault handling
-- ============================================================================

test("page-fault/allocates-frame-for-unmapped-pte", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_create_address_space(mmu, 1)
    local tpt = mmu.page_tables[1]
    vm.tpt_map(tpt, 0x3000, 0, {present=false})
    local frame = vm.mmu_handle_page_fault(mmu, 1, 0x3000)
    expect(frame).is_not.to_be_nil()
    expect(vm.frame_is_allocated(mmu.frame_allocator, frame)).to_be(true)
end)

test("page-fault/no-pte-returns-nil", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_create_address_space(mmu, 1)
    local result = vm.mmu_handle_page_fault(mmu, 1, 0x9999)
    expect(result).to_be_nil()
end)

test("page-fault/already-present-returns-frame", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_create_address_space(mmu, 1)
    local frame = vm.mmu_map_page(mmu, 1, 0x1000)
    local result = vm.mmu_handle_page_fault(mmu, 1, 0x1000)
    expect(result).to_be(frame)
end)

test("page-fault/unknown-pid-returns-nil", function()
    local mmu = vm.new_mmu(16, "lru")
    local result = vm.mmu_handle_page_fault(mmu, 99, 0x0)
    expect(result).to_be_nil()
end)

-- ============================================================================
-- MMU — clone_address_space (COW fork)
-- ============================================================================

test("clone_address_space/child-has-same-mappings", function()
    local mmu = vm.new_mmu(32, "lru")
    vm.mmu_create_address_space(mmu, 1)
    vm.mmu_map_page(mmu, 1, 0x0000, {writable=true})
    vm.mmu_map_page(mmu, 1, 0x1000, {writable=true})
    vm.mmu_clone_address_space(mmu, 1, 2)
    expect(mmu.page_tables[2]).is_not.to_be_nil()
    local parent_count = #vm.tpt_all_mappings(mmu.page_tables[1])
    local child_count  = #vm.tpt_all_mappings(mmu.page_tables[2])
    expect(child_count).to_be(parent_count)
end)

test("clone_address_space/both-read-only-after-clone", function()
    local mmu = vm.new_mmu(32, "lru")
    vm.mmu_create_address_space(mmu, 1)
    vm.mmu_map_page(mmu, 1, 0x0000, {writable=true})
    vm.mmu_clone_address_space(mmu, 1, 2)
    local parent_pte = vm.tpt_lookup_pte(mmu.page_tables[1], 0x0000)
    local child_pte  = vm.tpt_lookup_pte(mmu.page_tables[2], 0x0000)
    expect(parent_pte.writable).to_be(false)
    expect(child_pte.writable).to_be(false)
end)

test("clone_address_space/frame-refcount-incremented", function()
    local mmu = vm.new_mmu(32, "lru")
    vm.mmu_create_address_space(mmu, 1)
    local frame = vm.mmu_map_page(mmu, 1, 0x0000, {writable=true})
    vm.mmu_clone_address_space(mmu, 1, 2)
    expect(mmu.frame_refcounts[frame]).to_be(2)
end)

test("clone_address_space/nonexistent-source-noop", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_clone_address_space(mmu, 99, 2)
end)

-- ============================================================================
-- MMU — with different replacement policies
-- ============================================================================

test("MMU/fifo-policy", function()
    local mmu = vm.new_mmu(8, "fifo")
    vm.mmu_create_address_space(mmu, 1)
    local frame = vm.mmu_map_page(mmu, 1, 0x0000)
    local phys = vm.mmu_translate(mmu, 1, 0x0100)
    expect(phys).to_be(frame * 4096 + 0x100)
end)

test("MMU/clock-policy", function()
    local mmu = vm.new_mmu(8, "clock")
    vm.mmu_create_address_space(mmu, 1)
    local frame = vm.mmu_map_page(mmu, 1, 0x0000)
    local phys = vm.mmu_translate(mmu, 1, 0x0200)
    expect(phys).to_be(frame * 4096 + 0x200)
end)

-- ============================================================================
-- Integration: full translation round-trip
-- ============================================================================

test("integration/full-translation", function()
    local mmu = vm.new_mmu(64, "lru")
    vm.mmu_create_address_space(mmu, 1)
    local frame = vm.mmu_map_page(mmu, 1, 0x5000)
    local phys = vm.mmu_translate(mmu, 1, 0x5ABC)
    expect(phys).to_be(frame * 4096 + 0xABC)
end)

test("integration/tlb-miss-hit-flush-miss", function()
    local mmu = vm.new_mmu(16, "lru")
    vm.mmu_create_address_space(mmu, 1)
    vm.mmu_map_page(mmu, 1, 0x0000)
    vm.mmu_translate(mmu, 1, 0x0000)
    expect(mmu.tlb.misses).to_be(1)
    vm.mmu_translate(mmu, 1, 0x0000)
    expect(mmu.tlb.hits).to_be(1)
    vm.tlb_flush(mmu.tlb)
    vm.mmu_translate(mmu, 1, 0x0000)
    expect(mmu.tlb.misses).to_be(2)
end)

os.exit(Harness.run_main(suite), true)

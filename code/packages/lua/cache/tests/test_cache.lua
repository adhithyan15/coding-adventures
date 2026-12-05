-- Tests for coding_adventures.cache
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local expect = tb.Expect.expect
local Harness = tb.Harness
local Verdict = tb.Verdict

local cache = require("coding_adventures.cache")

local Cache = cache.Cache
local CacheConfig = cache.CacheConfig
local CacheHierarchy = cache.CacheHierarchy
local CacheLine = cache.CacheLine
local CacheSet = cache.CacheSet
local CacheStats = cache.CacheStats

local function make_cache(write_policy)
    return Cache.new(CacheConfig.new("test", 256, 64, 2, 3, write_policy or "write-back"))
end

local function make_l1d()
    return Cache.new(CacheConfig.new("L1D", 256, 64, 2, 1))
end

local function make_l2()
    return Cache.new(CacheConfig.new("L2", 1024, 64, 4, 10))
end

local suite = Harness.Suite.new()

suite:add("cache-line/starts-invalid-and-can-be-filled", function()
    local line = CacheLine.new(8)
    expect(line.valid).to_be(false)
    line:fill(42, { 1, 2, 3, 4, 5, 6, 7, 8 }, 9)
    expect(line.valid).to_be(true)
    expect(line.tag).to_be(42)
    expect(line.last_access).to_be(9)
    expect(line.data).to_equal({ 1, 2, 3, 4, 5, 6, 7, 8 })
    return Verdict.pass()
end)

suite:add("cache-config/computes-line-and-set-counts", function()
    local config = CacheConfig.new("L1D", 1024, 64, 4, 1)
    expect(config.num_lines).to_be(16)
    expect(config.num_sets).to_be(4)
    return Verdict.pass()
end)

suite:add("cache-config/rejects-invalid-line-sizes", function()
    expect(function()
        CacheConfig.new("bad", 256, 48, 1, 1)
    end).to_throw()
    return Verdict.pass()
end)

suite:add("cache-set/looks-up-filled-lines", function()
    local cache_set = CacheSet.new(2, 8)
    cache_set.lines[1]:fill(10, { 0, 0, 0, 0, 0, 0, 0, 0 }, 1)
    local hit, way = cache_set:lookup(10)
    expect(hit).to_be(true)
    expect(way).to_be(1)
    return Verdict.pass()
end)

suite:add("cache-set/returns-dirty-evictions", function()
    local cache_set = CacheSet.new(1, 8)
    cache_set:allocate(10, { 1, 1, 1, 1, 1, 1, 1, 1 }, 1)
    cache_set.lines[1].dirty = true
    local evicted = cache_set:allocate(20, { 0, 0, 0, 0, 0, 0, 0, 0 }, 2)
    expect(evicted).to_be_defined()
    expect(evicted.dirty).to_be(true)
    expect(evicted.tag).to_be(10)
    return Verdict.pass()
end)

suite:add("cache-stats/tracks-hit-and-miss-rates", function()
    local stats = CacheStats.new()
    stats:record_read(true)
    stats:record_write(false)
    expect(stats:total_accesses()).to_be(2)
    expect(stats:hit_rate()).to_be(0.5)
    expect(stats:miss_rate()).to_be(0.5)
    return Verdict.pass()
end)

suite:add("cache/decomposes-addresses-into-tag-set-and-offset", function()
    local c = make_cache()
    local tag, set_index, offset = c:_decompose_address(0x100)
    expect(tag).to_be(2)
    expect(set_index).to_be(0)
    expect(offset).to_be(0)
    return Verdict.pass()
end)

suite:add("cache/misses-on-first-read-and-hits-on-second", function()
    local c = make_cache()
    local first = c:read(0x100, 1, 0)
    local second = c:read(0x100, 1, 1)
    expect(first.hit).to_be(false)
    expect(second.hit).to_be(true)
    expect(c.stats.reads).to_be(2)
    expect(c.stats.hits).to_be(1)
    expect(c.stats.misses).to_be(1)
    return Verdict.pass()
end)

suite:add("cache/writes-data-and-marks-lines-dirty-for-write-back", function()
    local c = make_cache("write-back")
    c:write(0x100, { 0xDE, 0xAD }, 0)
    local tag, set_index, offset = c:_decompose_address(0x100)
    local hit, way = c.sets[set_index + 1]:lookup(tag)
    expect(hit).to_be(true)
    local line = c.sets[set_index + 1].lines[way]
    expect(line.data[offset + 1]).to_be(0xDE)
    expect(line.data[offset + 2]).to_be(0xAD)
    expect(line.dirty).to_be(true)
    return Verdict.pass()
end)

suite:add("cache/keeps-lines-clean-for-write-through", function()
    local c = make_cache("write-through")
    c:write(0x100, { 0xAB }, 0)
    local tag, set_index = c:_decompose_address(0x100)
    local _, way = c.sets[set_index + 1]:lookup(tag)
    expect(c.sets[set_index + 1].lines[way].dirty).to_be(false)
    return Verdict.pass()
end)

suite:add("cache/reports-dirty-evictions", function()
    local c = Cache.new(CacheConfig.new("tiny", 64, 64, 1, 1, "write-back"))
    c:write(0, { 0xFF }, 0)
    local access = c:read(64, 1, 1)
    expect(access.hit).to_be(false)
    expect(access.evicted).to_be_defined()
    expect(access.evicted.dirty).to_be(true)
    return Verdict.pass()
end)

suite:add("hierarchy/goes-to-memory-on-cold-read-and-fills-l1", function()
    local hierarchy = CacheHierarchy.new({
        l1d = make_l1d(),
        l2 = make_l2(),
        main_memory_latency = 100,
    })
    local first = hierarchy:read(0x1000, false, 0)
    local second = hierarchy:read(0x1000, false, 1)
    expect(first.served_by).to_be("memory")
    expect(first.total_cycles).to_be(111)
    expect(second.served_by).to_be("L1D")
    expect(second.total_cycles).to_be(1)
    return Verdict.pass()
end)

suite:add("hierarchy/hits-l2-when-l1-misses-and-l2-is-primed", function()
    local l1d = make_l1d()
    local l2 = make_l2()
    l2:fill_line(0x1000, { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 }, 0)
    local hierarchy = CacheHierarchy.new({
        l1d = l1d,
        l2 = l2,
        main_memory_latency = 100,
    })
    local result = hierarchy:read(0x1000, false, 1)
    expect(result.served_by).to_be("L2")
    expect(result.total_cycles).to_be(11)
    local follow_up = hierarchy:read(0x1000, false, 2)
    expect(follow_up.served_by).to_be("L1D")
    return Verdict.pass()
end)

suite:add("hierarchy/writes-through-l1-when-already-cached", function()
    local l1d = make_l1d()
    local hierarchy = CacheHierarchy.new({ l1d = l1d, main_memory_latency = 100 })
    hierarchy:read(0x1000, false, 0)
    local result = hierarchy:write(0x1000, { 0xAB }, 1)
    expect(result.served_by).to_be("L1D")
    expect(result.total_cycles).to_be(1)
    return Verdict.pass()
end)

suite:add("hierarchy/can-invalidate-caches-and-reset-stats", function()
    local l1d = make_l1d()
    local l2 = make_l2()
    local hierarchy = CacheHierarchy.new({ l1d = l1d, l2 = l2, main_memory_latency = 100 })
    hierarchy:read(0x1000, false, 0)
    hierarchy:reset_stats()
    expect(l1d.stats:total_accesses()).to_be(0)
    expect(l2.stats:total_accesses()).to_be(0)
    hierarchy:invalidate_all()
    local result = hierarchy:read(0x1000, false, 1)
    expect(result.served_by).to_be("memory")
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)

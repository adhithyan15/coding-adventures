-- Tests for coding_adventures.ipc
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

local IPC = require("coding_adventures.ipc")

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
-- Constants
-- ============================================================================

test("constants/default_pipe_capacity", function()
    expect(IPC.DEFAULT_PIPE_CAPACITY).to_be(4096)
end)

test("constants/default_max_messages", function()
    expect(IPC.DEFAULT_MAX_MESSAGES).to_be(256)
end)

test("constants/default_max_message_size", function()
    expect(IPC.DEFAULT_MAX_MESSAGE_SIZE).to_be(4096)
end)

-- ============================================================================
-- Pipe tests
-- ============================================================================

test("Pipe/new_defaults", function()
    local p = IPC.Pipe.new()
    expect(p.capacity).to_be(4096)
    expect(p.count).to_be(0)
    expect(p.reader_count).to_be(1)
    expect(p.writer_count).to_be(1)
    expect(p:is_empty()).to_be(true)
    expect(p:is_full()).to_be(false)
end)

test("Pipe/new_custom_capacity", function()
    local p = IPC.Pipe.new(8)
    expect(p.capacity).to_be(8)
end)

test("Pipe/new_rejects_non_positive_capacity", function()
    expect(function() IPC.Pipe.new(0) end).to_throw()
end)

test("Pipe/write_and_read_round_trip", function()
    local p = IPC.Pipe.new(16)
    local status, p2, written = p:write("hello")
    expect(status).to_be("ok")
    expect(written).to_be(5)
    expect(p2:available()).to_be(5)

    local rs, p3, data = p2:read(5)
    expect(rs).to_be("ok")
    expect(data).to_be("hello")
    expect(p3:available()).to_be(0)
end)

test("Pipe/read_empty_when_writers_open", function()
    local p = IPC.Pipe.new(8)
    local status, _, data = p:read(4)
    expect(status).to_be("empty")
    expect(data).to_be("")
end)

test("Pipe/read_eof_when_writers_closed", function()
    local p = IPC.Pipe.new(8)
    p = p:close_write()
    local status, _, data = p:read(4)
    expect(status).to_be("eof")
    expect(data).to_be("")
end)

test("Pipe/write_broken_pipe_when_readers_closed", function()
    local p = IPC.Pipe.new(8)
    p = p:close_read()
    local status, _, written = p:write("hi")
    expect(status).to_be("broken_pipe")
    expect(written).to_be(0)
end)

test("Pipe/write_full_on_partial_write", function()
    local p = IPC.Pipe.new(4)
    local status, p2, written = p:write("hello world")  -- 11 bytes > 4
    expect(status).to_be("full")
    expect(written).to_be(4)
    expect(p2:is_full()).to_be(true)
end)

test("Pipe/circular_buffer_wrap_around", function()
    local p = IPC.Pipe.new(8)
    local _, p2, _ = p:write("abcde")    -- write 5
    local _, p3, data1 = p2:read(3)      -- read 3 → "abc", 2 remaining
    expect(data1).to_be("abc")
    local _, p4, _ = p3:write("fghij")   -- write 5 more (wraps)
    local _, _, data2 = p4:read(7)       -- read 7
    expect(data2).to_be("defghij")
end)

test("Pipe/partial_read_available_bytes", function()
    local p = IPC.Pipe.new(8)
    local _, p2, _ = p:write("abc")
    local _, p3, data = p2:read(10)   -- ask for 10, get 3
    expect(data).to_be("abc")
    expect(p3:available()).to_be(0)
end)

test("Pipe/immutability_write", function()
    local p1 = IPC.Pipe.new(8)
    local _, p2, _ = p1:write("hi")
    expect(p1:available()).to_be(0)
    expect(p2:available()).to_be(2)
end)

test("Pipe/available_byte_count", function()
    local p = IPC.Pipe.new(16)
    expect(p:available()).to_be(0)
    local _, p2, _ = p:write("hello")
    expect(p2:available()).to_be(5)
end)

test("Pipe/multiple_writes_and_reads", function()
    local p = IPC.Pipe.new(64)
    local _, p2, _ = p:write("first ")
    local _, p3, _ = p2:write("second")
    local _, _, data = p3:read(12)
    expect(data).to_be("first second")
end)

-- ============================================================================
-- Message / MessageQueue tests
-- ============================================================================

test("message_new/creates_with_fields", function()
    local msg = IPC.message_new(1, "hello")
    expect(msg.msg_type).to_be(1)
    expect(msg.body).to_be("hello")
    expect(msg.msg_size).to_be(5)
end)

test("message_new/defaults_body_empty", function()
    local msg = IPC.message_new(1)
    expect(msg.body).to_be("")
    expect(msg.msg_size).to_be(0)
end)

test("MessageQueue/new_empty_queue", function()
    local q = IPC.MessageQueue.new()
    expect(q:is_empty()).to_be(true)
    expect(q:is_full()).to_be(false)
    expect(q.message_count).to_be(0)
end)

test("MessageQueue/new_custom_limits", function()
    local q = IPC.MessageQueue.new(10, 128)
    expect(q.max_messages).to_be(10)
    expect(q.max_message_size).to_be(128)
end)

test("MessageQueue/send_and_receive_round_trip", function()
    local q = IPC.MessageQueue.new()
    local status, q2 = q:send(1, "hello")
    expect(status).to_be("ok")
    expect(q2.message_count).to_be(1)

    local rs, q3, msg = q2:receive(0)
    expect(rs).to_be("ok")
    expect(msg.body).to_be("hello")
    expect(msg.msg_type).to_be(1)
    expect(q3:is_empty()).to_be(true)
end)

test("MessageQueue/fifo_order_preserved", function()
    local q = IPC.MessageQueue.new()
    local _, q2 = q:send(1, "first")
    local _, q3 = q2:send(1, "second")
    local _, q4 = q3:send(1, "third")

    local _, q5, m1 = q4:receive(0)
    local _, q6, m2 = q5:receive(0)
    local _, _, m3 = q6:receive(0)

    expect(m1.body).to_be("first")
    expect(m2.body).to_be("second")
    expect(m3.body).to_be("third")
end)

test("MessageQueue/receive_with_type_filter", function()
    local q = IPC.MessageQueue.new()
    local _, q2 = q:send(1, "type1")
    local _, q3 = q2:send(2, "type2")
    local _, q4 = q3:send(1, "type1-again")

    -- Receive type 2 specifically
    local status, q5, msg = q4:receive(2)
    expect(status).to_be("ok")
    expect(msg.body).to_be("type2")
    expect(q5.message_count).to_be(2)

    -- Type 3 not present
    local rs, _, m = q5:receive(3)
    expect(rs).to_be("empty")
    expect(m).to_be_nil()
end)

test("MessageQueue/receive_empty_returns_empty", function()
    local q = IPC.MessageQueue.new()
    local status, _, msg = q:receive(0)
    expect(status).to_be("empty")
    expect(msg).to_be_nil()
end)

test("MessageQueue/send_oversized", function()
    local q = IPC.MessageQueue.new(10, 5)
    local status, q2 = q:send(1, "toolarge")
    expect(status).to_be("oversized")
    expect(q2.message_count).to_be(0)
end)

test("MessageQueue/send_full_at_capacity", function()
    local q = IPC.MessageQueue.new(2, 4096)
    local _, q2 = q:send(1, "a")
    local _, q3 = q2:send(1, "b")
    expect(q3:is_full()).to_be(true)
    local status, q4 = q3:send(1, "c")
    expect(status).to_be("full")
    expect(q4.message_count).to_be(2)
end)

test("MessageQueue/immutability_send", function()
    local q = IPC.MessageQueue.new()
    local _, q2 = q:send(1, "hi")
    expect(q.message_count).to_be(0)
    expect(q2.message_count).to_be(1)
end)

test("MessageQueue/multiple_types_coexist", function()
    local q = IPC.MessageQueue.new()
    local _, q2 = q:send(1, "cmd1")
    local _, q3 = q2:send(2, "reply1")
    local _, q4 = q3:send(1, "cmd2")

    local _, q5, r1 = q4:receive(1)
    expect(r1.body).to_be("cmd1")
    local _, _, r2 = q5:receive(1)
    expect(r2.body).to_be("cmd2")
end)

-- ============================================================================
-- SharedMemory tests
-- ============================================================================

test("SharedMemory/new_zero_initialized", function()
    local s = IPC.SharedMemory.new("seg1", 16, 100)
    expect(s.region_name).to_be("seg1")
    expect(s.region_size).to_be(16)
    expect(s.owner_pid).to_be(100)
    expect(s:attached_count()).to_be(0)
end)

test("SharedMemory/new_rejects_non_positive_size", function()
    expect(function() IPC.SharedMemory.new("x", 0, 1) end).to_throw()
end)

test("SharedMemory/write_and_read_round_trip", function()
    local s = IPC.SharedMemory.new("test", 32, 1)
    local status, s2, n = s:write(0, "hello")
    expect(status).to_be("ok")
    expect(n).to_be(5)

    local rs, data = s2:read(0, 5)
    expect(rs).to_be("ok")
    expect(data).to_be("hello")
end)

test("SharedMemory/write_at_offset", function()
    local s = IPC.SharedMemory.new("test", 32, 1)
    local _, s2, _ = s:write(10, "world")
    local _, data = s2:read(10, 5)
    expect(data).to_be("world")
end)

test("SharedMemory/read_out_of_bounds", function()
    local s = IPC.SharedMemory.new("test", 8, 1)
    local status, data = s:read(6, 5)  -- 6+5=11 > 8
    expect(status).to_be("out_of_bounds")
    expect(data).to_be_nil()
end)

test("SharedMemory/write_out_of_bounds", function()
    local s = IPC.SharedMemory.new("test", 8, 1)
    local status, _, n = s:write(6, "toolong")  -- 6+7=13 > 8
    expect(status).to_be("out_of_bounds")
    expect(n).to_be(0)
end)

test("SharedMemory/attach_and_detach", function()
    local s = IPC.SharedMemory.new("seg", 64, 1)
    local st1, s2 = s:attach(200)
    expect(st1).to_be("ok")
    expect(s2:is_attached(200)).to_be(true)
    expect(s2:attached_count()).to_be(1)

    local st2, s3 = s2:detach(200)
    expect(st2).to_be("ok")
    expect(s3:is_attached(200)).to_be(false)
    expect(s3:attached_count()).to_be(0)
end)

test("SharedMemory/attach_already_attached", function()
    local s = IPC.SharedMemory.new("seg", 64, 1)
    local _, s2 = s:attach(200)
    local status, s3 = s2:attach(200)
    expect(status).to_be("already_attached")
    expect(s3:attached_count()).to_be(1)
end)

test("SharedMemory/detach_not_attached", function()
    local s = IPC.SharedMemory.new("seg", 64, 1)
    local status, _ = s:detach(999)
    expect(status).to_be("not_attached")
end)

test("SharedMemory/multiple_pids_attach", function()
    local s = IPC.SharedMemory.new("seg", 64, 1)
    local _, s2 = s:attach(10)
    local _, s3 = s2:attach(20)
    local _, s4 = s3:attach(30)
    expect(s4:attached_count()).to_be(3)
    expect(s4:is_attached(10)).to_be(true)
    expect(s4:is_attached(20)).to_be(true)
    expect(s4:is_attached(30)).to_be(true)
end)

test("SharedMemory/immutability_write", function()
    local s = IPC.SharedMemory.new("seg", 32, 1)
    local _, s2, _ = s:write(0, "hi")
    local _, d1 = s:read(0, 2)
    local _, d2 = s2:read(0, 2)
    -- original was zero-initialized
    expect(string.byte(d1, 1)).to_be(0)
    expect(d2).to_be("hi")
end)

test("SharedMemory/read_at_boundary", function()
    local s = IPC.SharedMemory.new("seg", 4, 1)
    local _, s2, _ = s:write(0, "abcd")
    local _, data = s2:read(0, 4)
    expect(data).to_be("abcd")
    -- read exactly at end
    local st, _ = s2:read(4, 0)
    expect(st).to_be("ok")
end)

-- ============================================================================
-- Manager tests
-- ============================================================================

test("Manager/new_empty", function()
    local m = IPC.Manager.new()
    expect(m.next_pipe_id).to_be(0)
    expect(m.next_fd).to_be(100)
end)

test("Manager/create_pipe_returns_manager_and_handle", function()
    local m = IPC.Manager.new()
    local m2, handle = m:create_pipe()
    expect(handle.pipe_id).to_be(0)
    expect(handle.read_fd).to_be(100)
    expect(handle.write_fd).to_be(101)
    expect(m2.next_pipe_id).to_be(1)
    expect(m2.next_fd).to_be(102)
end)

test("Manager/create_pipe_unique_ids", function()
    local m = IPC.Manager.new()
    local m2, h1 = m:create_pipe()
    local _, h2 = m2:create_pipe()
    expect(h1.pipe_id).is_not.to_be(h2.pipe_id)
    expect(h1.read_fd).is_not.to_be(h2.read_fd)
end)

test("Manager/get_pipe_by_id", function()
    local m = IPC.Manager.new()
    local m2, handle = m:create_pipe()
    local status, pipe = m2:get_pipe(handle.pipe_id)
    expect(status).to_be("ok")
    expect(pipe).to_be_defined()
end)

test("Manager/get_pipe_not_found", function()
    local m = IPC.Manager.new()
    local status, _ = m:get_pipe(999)
    expect(status).to_be("not_found")
end)

test("Manager/update_pipe_replaces_pipe", function()
    local m = IPC.Manager.new()
    local m2, handle = m:create_pipe()
    local _, pipe = m2:get_pipe(handle.pipe_id)
    local _, pipe2, _ = pipe:write("hello")
    local m3 = m2:update_pipe(handle.pipe_id, pipe2)
    local _, p3 = m3:get_pipe(handle.pipe_id)
    expect(p3:available()).to_be(5)
end)

test("Manager/destroy_pipe_removes_pipe", function()
    local m = IPC.Manager.new()
    local m2, handle = m:create_pipe()
    local st, m3 = m2:destroy_pipe(handle.pipe_id)
    expect(st).to_be("ok")
    local rs, _ = m3:get_pipe(handle.pipe_id)
    expect(rs).to_be("not_found")
end)

test("Manager/destroy_pipe_not_found", function()
    local m = IPC.Manager.new()
    local st, _ = m:destroy_pipe(42)
    expect(st).to_be("not_found")
end)

test("Manager/create_message_queue", function()
    local m = IPC.Manager.new()
    local m2, q = m:create_message_queue("worker_queue")
    expect(q).to_be_defined()
    expect(q:is_empty()).to_be(true)
    local st, q2 = m2:get_message_queue("worker_queue")
    expect(st).to_be("ok")
    expect(q2).to_be_defined()
end)

test("Manager/create_message_queue_idempotent", function()
    local m = IPC.Manager.new()
    local m2, _ = m:create_message_queue("q")
    local _, q2 = m2:get_message_queue("q")
    local _, q2send = q2:send(1, "msg")
    local m3 = m2:update_message_queue("q", q2send)
    -- create again should not overwrite
    local _, q3 = m3:create_message_queue("q")
    expect(q3.message_count).to_be(1)
end)

test("Manager/get_message_queue_not_found", function()
    local m = IPC.Manager.new()
    local st, _ = m:get_message_queue("no_such")
    expect(st).to_be("not_found")
end)

test("Manager/destroy_message_queue", function()
    local m = IPC.Manager.new()
    local m2, _ = m:create_message_queue("q")
    local st, m3 = m2:destroy_message_queue("q")
    expect(st).to_be("ok")
    local rs, _ = m3:get_message_queue("q")
    expect(rs).to_be("not_found")
end)

test("Manager/create_shared_memory", function()
    local m = IPC.Manager.new()
    local m2, s = m:create_shared_memory("seg1", 64, 1)
    expect(s.region_size).to_be(64)
    local st, s2 = m2:get_shared_memory("seg1")
    expect(st).to_be("ok")
    expect(s2.region_size).to_be(64)
end)

test("Manager/get_shared_memory_not_found", function()
    local m = IPC.Manager.new()
    local st, _ = m:get_shared_memory("no_seg")
    expect(st).to_be("not_found")
end)

test("Manager/update_shared_memory", function()
    local m = IPC.Manager.new()
    local m2, s = m:create_shared_memory("seg", 32, 1)
    local _, s2, _ = s:write(0, "data")
    local m3 = m2:update_shared_memory("seg", s2)
    local _, s3 = m3:get_shared_memory("seg")
    local _, data = s3:read(0, 4)
    expect(data).to_be("data")
end)

test("Manager/destroy_shared_memory", function()
    local m = IPC.Manager.new()
    local m2, _ = m:create_shared_memory("seg", 32, 1)
    local st, m3 = m2:destroy_shared_memory("seg")
    expect(st).to_be("ok")
    local rs, _ = m3:get_shared_memory("seg")
    expect(rs).to_be("not_found")
end)

test("Manager/end_to_end_pipe_workflow", function()
    local m = IPC.Manager.new()
    local m2, handle = m:create_pipe(64)

    local st1, pipe = m2:get_pipe(handle.pipe_id)
    expect(st1).to_be("ok")

    local _, pipe2, _ = pipe:write("ping")
    local m3 = m2:update_pipe(handle.pipe_id, pipe2)

    local _, pipe3 = m3:get_pipe(handle.pipe_id)
    local _, pipe4, data = pipe3:read(4)
    expect(data).to_be("ping")

    local m4 = m3:update_pipe(handle.pipe_id, pipe4)
    local _, pipe5 = m4:get_pipe(handle.pipe_id)
    expect(pipe5:available()).to_be(0)
end)

os.exit(Harness.run_main(suite), true)

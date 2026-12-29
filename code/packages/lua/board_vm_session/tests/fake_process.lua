-- A scripted stand-in for the program: it records what was written and hands
-- back the replies it was given, in order. `false` in the script stands for
-- "the process ended", which is also what a read that never returns would
-- look like once something gave up on it.

local function fake(replies, options)
    options = options or {}
    local process = { written = {}, closed = 0 }
    local at = 0
    function process:write_line(line)
        self.written[#self.written + 1] = line
        if options.fail_write == #self.written then
            return nil, "Broken pipe"
        end
        return true
    end
    function process:read_line()
        at = at + 1
        return replies[at] or nil
    end
    function process:close()
        self.closed = self.closed + 1
    end
    return process
end

local BANNER = "ok session version=1 connection=sim%3A%2F%2F "
    .. "board=loopback-uno-r4 runtime=board-vm-loopback max_frame_payload=256"

local RUN = "ok run program_id=1 status=halted instructions=8 elapsed_ms=250 "
    .. "stack_depth=0 open_handles=1 returns= events=gpio_open:13:output;sleep:250"

-- The error a call raises.
local function failure(fn, ...)
    local ok, err = pcall(fn, ...)
    assert(not ok, "expected an error")
    return err
end

return { new = fake, BANNER = BANNER, RUN = RUN, failure = failure }

-- The adapter against fake `io` and `os` tables: nothing is started here.
local posix = require("coding_adventures.board_vm_session.posix")
local fake = require("fake_process")

local function host(options)
    local log = { commands = {}, removed = {}, sent = {} }
    local writer = {
        write = function(_, line, newline)
            if options.write_fails then return nil, "Broken pipe" end
            log.sent[#log.sent + 1] = line .. newline
            return true
        end,
        flush = function() return true end,
        close = function() log.writer_closed = true end,
    }
    local reader = {
        read = function() return "ok ping" end,
        close = function() log.reader_closed = true end,
    }
    local os_library = {
        tmpname = function() return "/tmp/x" end,
        execute = function(command)
            log.commands[#log.commands + 1] = command
            return not command:match("^" .. (options.fail or "none"))
        end,
        remove = function(path) log.removed[#log.removed + 1] = path end,
    }
    local io_library = {
        popen = function(command, mode)
            log.popen = { command, mode }
            return not options.no_popen and writer or nil
        end,
        open = function() return not options.no_open and reader or nil end,
    }
    return posix.launcher(io_library, os_library), log
end

describe("posix adapter", function()
    it("quotes so that nothing is interpreted", function()
        assert.are.equal("'a b'", posix.quote("a b"))
        assert.are.equal([['a'\''; rm -rf /; $(x)']],
            posix.quote("a'; rm -rf /; $(x)"))
        assert.are.equal("usage", fake.failure(posix.quote, "a\0b").kind)
        assert.are.equal("usage", fake.failure(posix.quote, 1).kind)
        assert.are.equal("exec > '/f f'\n'p' 'a b'\nexec cat > /dev/null",
            posix.command_line({ "p", "a b" }, "/f f"))
    end)

    it("makes a private FIFO, connects both ways and tidies up", function()
        local launch, log = host({})
        local process = launch({ "prog", "--endpoint", "sim://" })
        assert.are.same({ "mkdir -m 700 '/tmp/x.d'",
            "mkfifo -m 600 '/tmp/x.d/responses'" }, log.commands)
        assert.are.same({ "/tmp/x.d/responses", "/tmp/x.d", "/tmp/x" },
            log.removed)
        assert.are.equal("w", log.popen[2])
        assert.is_true(process:write_line("ping"))
        assert.are.same({ "ping\n" }, log.sent)
        assert.are.equal("ok ping", process:read_line())
        process:close()
        assert.is_true(log.writer_closed and log.reader_closed)
    end)

    it("reports each way starting can fail, and still tidies up", function()
        for _, options in ipairs({ { fail = "mkfifo" },
            { no_popen = true }, { no_open = true } }) do
            local launch, log = host(options)
            assert.are.equal("closed", fake.failure(launch, { "p" }).kind)
            assert.are.same({ "/tmp/x.d/responses", "/tmp/x.d", "/tmp/x" }, log.removed)
        end
        -- mkdir failed: /tmp/x.d may be someone else's link, so only the
        -- reserved file is removed, never a path through /tmp/x.d.
        local launch, log = host({ fail = "mkdir" })
        assert.are.equal("closed", fake.failure(launch, { "p" }).kind)
        assert.are.same({ "/tmp/x" }, log.removed)
        local launch = host({ write_fails = true })
        local ok, reason = launch({ "p" }):write_line("ping")
        assert.is_nil(ok)
        assert.are.equal("Broken pipe", reason)
    end)

    it("needs both libraries", function()
        assert.are.equal("usage", fake.failure(posix.launcher).kind)
        assert.are.equal("usage", fake.failure(posix.launcher, io).kind)
    end)
end)

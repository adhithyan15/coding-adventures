-- coding_adventures.board_vm_session -- Board VM from pure Lua.
--
-- No C module and no FFI: this package talks to the `board-vm-session`
-- program over pipes. See the README for why, and BVM04h for the protocol.
--
--     local bvm = require("coding_adventures.board_vm_session")
--     local posix = require("coding_adventures.board_vm_session.posix")
--     local board = bvm.open{ endpoint = "sim://",
--                             launcher = posix.launcher(io, os) }

local errors = require("coding_adventures.board_vm_session.errors")
local client = require("coding_adventures.board_vm_session.client")

local M = {}

M.VERSION = "0.1.0"

-- Options that become command-line flags, in the order they are written.
local FLAGS = {
    { "endpoint", "--endpoint" },
    { "port", "--port" },
    { "board", "--board" },
    { "baud", "--baud" },
    { "timeout_ms", "--timeout-ms" },
    -- Firmware that prints text chunks on the protocol wire (the BVM20 bench
    -- firmware, prefix "#BVM") needs this, or its text reaches the frame
    -- decoder. With it the program also clears the port's input on open.
    -- BVM04h section 2.1.
    { "console_prefix", "--console-prefix" },
}

local OTHER = { command = true, launcher = true, process = true }

--- The argument list for the program named by `options.command`.
function M.argv(options)
    local argv = { options.command or "board-vm-session" }
    local known = {}
    for _, flag in ipairs(FLAGS) do
        local name, spelled = flag[1], flag[2]
        known[name] = true
        local value = options[name]
        if value ~= nil then
            argv[#argv + 1] = spelled
            argv[#argv + 1] = tostring(value)
        end
    end
    for key in pairs(options) do
        if not known[key] and not OTHER[key] then
            errors.raise("usage", "unknown option '" .. tostring(key) .. "'")
        end
    end
    return argv
end

--- Start a session. Give either `launcher` (usually
--- `posix.launcher(io, os)`) or an already running `process`.
function M.open(options)
    if type(options) ~= "table" then
        errors.raise("usage", "open takes a table of options")
    end
    local argv = M.argv(options)
    local process = options.process
    if not process then
        if type(options.launcher) ~= "function" then
            errors.raise("usage", "open needs launcher = posix.launcher(io, os)"
                .. " or a process")
        end
        process = options.launcher(argv)
    end
    return client.attach(process)
end

return M

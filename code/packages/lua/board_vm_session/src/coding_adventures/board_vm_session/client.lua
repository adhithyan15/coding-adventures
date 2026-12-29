-- client.lua -- one conversation with `board-vm-session`.
--
-- The client is handed a *process*: anything with
--
--     process:write_line(line)  -> true, or nil and a reason
--     process:read_line()       -> the next line, or nil at end of output
--     process:close()
--
-- It never starts one itself. That keeps every byte of host authority in the
-- adapter the application chooses (see `posix.lua`), and lets tests hand in
-- a scripted fake that misbehaves on purpose.
--
-- The discipline is strict: one line out, one line back. If the line back is
-- not the answer to the line out, the two ends can no longer be matched up, so
-- the session is closed rather than guessed at.

local errors = require("coding_adventures.board_vm_session.errors")
local protocol = require("coding_adventures.board_vm_session.protocol")
local builder = require("coding_adventures.board_vm_session.builder")

local Board = {}

local function methods_list()
    local names = {}
    for name in pairs(Board) do
        names[#names + 1] = name
    end
    table.sort(names)
    return table.concat(names, ", ")
end

local BOARD_META = {
    __index = function(_, key)
        local method = Board[key]
        if method == nil then
            errors.raise("usage", "the board has no method '" .. tostring(key)
                .. "'; its methods are: " .. methods_list())
        end
        return method
    end,
}

local CONNECTIONS = setmetatable({}, { __mode = "k" })

local function connection_of(board)
    return CONNECTIONS[board]
        or errors.raise("usage", "call board methods with ':', as in board:ping()")
end

local function shut(connection)
    if not connection.closed then
        connection.closed = true
        connection.process:close()
    end
end

local function lost(connection, kind, message, verb)
    shut(connection)
    errors.raise(kind, message, { verb = verb })
end

local function event_info(fields)
    return protocol.list(fields.events, ";"), tonumber(fields.events_dropped) or 0
end

-- Read the one line that answers `verb` and return its fields.
local function receive(connection, verb)
    local line = connection.process:read_line()
    if not line then
        lost(connection, "closed", "the board-vm-session process ended", verb)
    end
    local reply, reason = protocol.parse(line)
    if not reply then
        lost(connection, "bad_response", reason, verb)
    end
    -- A line the program could not attribute is answered as `request`.
    local fields = reply.fields
    if reply.verb ~= verb and not (not reply.ok and reply.verb == "request") then
        lost(connection, "bad_response",
            "expected an answer to " .. verb .. ", got " .. reply.verb, verb)
    end
    if not reply.ok then
        local events, dropped = event_info(fields)
        errors.raise(fields.kind, protocol.display(fields.message or ""), {
            verb = verb,
            code = tonumber(fields.code),
            events = events,
            events_dropped = dropped,
        })
    end
    return fields
end

local function request(board, verb, line)
    local connection = connection_of(board)
    if connection.closed then
        errors.raise("closed", "the session is closed", { verb = verb })
    end
    if #line > protocol.MAX_REQUEST_BYTES then
        errors.raise("usage", "the program is too large for one request line",
            { verb = verb })
    end
    local sent, reason = connection.process:write_line(line)
    if not sent then
        lost(connection, "closed", tostring(reason), verb)
    end
    return receive(connection, verb)
end

-- A numeric field of a successful answer; its absence is a protocol failure.
local function number(board, fields, key, verb)
    local value, reason = protocol.integer(fields, key)
    if not value then
        lost(connection_of(board), "bad_response", reason, verb)
    end
    return value
end

local function program_id(id)
    id = id or 1
    if math.type(id) ~= "integer" then
        errors.raise("usage", "a program id is a whole number")
    end
    return id
end

local function board_info(fields)
    local info = {}
    for key, value in pairs(fields) do
        info[key] = protocol.display(value)
    end
    return info
end

--- `fn(builder)` describes the program; see `builder.lua`.
function Board:program(body)
    connection_of(self)
    return builder.build(body)
end

function Board:hello()
    return board_info(request(self, "hello", "hello"))
end

function Board:caps()
    local fields = request(self, "caps", "caps")
    local capabilities = {}
    for _, entry in ipairs(protocol.list(fields.capabilities, ",")) do
        local id, version, name = entry:match("^(%d+):(%d+):(.*)$")
        if not id then
            lost(connection_of(self), "bad_response", "malformed capability", "caps")
        end
        capabilities[#capabilities + 1] = {
            id = tonumber(id),
            version = tonumber(version),
            name = protocol.display(name),
        }
    end
    return {
        board = protocol.display(fields.board or ""),
        runtime = protocol.display(fields.runtime or ""),
        max_program_bytes = number(self, fields, "max_program_bytes", "caps"),
        max_stack = number(self, fields, "max_stack", "caps"),
        max_handles = number(self, fields, "max_handles", "caps"),
        store_program = fields.store_program == "true",
        capabilities = capabilities,
    }
end

local function upload(board, id, form, text)
    local line = "upload " .. program_id(id) .. " " .. form .. " " .. text
    local fields = request(board, "upload", line)
    return {
        program_id = number(board, fields, "program_id", "upload"),
        bytes = number(board, fields, "bytes", "upload"),
        crc32 = fields.crc32,
    }
end

--- Assemble and upload a built program as program `id` (default 1).
function Board:upload(program, id)
    if type(program) ~= "table" or type(program.words) ~= "table" then
        errors.raise("usage", "upload takes a program made by board:program")
    end
    for _, word in ipairs(program.words) do
        if type(word) ~= "string" or word == "" or word:find("[%s%c]") then
            errors.raise("usage", "every program word must be a single word")
        end
    end
    return upload(self, id, "asm", table.concat(program.words, " "))
end

--- Upload a complete BVM1 module given as hex digits.
function Board:upload_hex(hex, id)
    if type(hex) ~= "string" or hex == "" or hex:find("%X") then
        errors.raise("usage", "upload_hex takes a string of hex digits")
    end
    return upload(self, id, "hex", hex)
end

local function run_report(board, fields, verb)
    local returns = {}
    for _, word in ipairs(protocol.list(fields.returns, ",")) do
        local value, reason = protocol.value(word)
        if not value then
            lost(connection_of(board), "bad_response", reason, verb)
        end
        returns[#returns + 1] = value
    end
    local events, dropped = event_info(fields)
    local report = {
        status = fields.status,
        returns = returns,
        events = events,
        events_dropped = dropped,
    }
    local numeric = { "program_id", "instructions", "elapsed_ms",
        "stack_depth", "open_handles" }
    for _, key in ipairs(numeric) do
        report[key] = number(board, fields, key, verb)
    end
    return report
end

local function check_foreground(foreground)
    if foreground ~= nil and type(foreground) ~= "boolean" then
        errors.raise("usage", "foreground is true or false")
    end
end

--- Run an uploaded program.
--
-- `foreground` chooses how a real board runs it (BVM04h, `run`):
--
--   false or nil  a background run. The board runs one slice and answers
--                 `running`; it continues only if its firmware polls the
--                 run. The simulator runs the whole budget at once.
--   true          a foreground run. The board answers only when the program
--                 has halted, faulted or used up its budget. Use this on
--                 firmware that does not poll background runs, such as the
--                 BVM20 bench firmware.
function Board:run_id(id, budget, foreground)
    budget = budget or 1000
    if math.type(budget) ~= "integer" then
        errors.raise("usage", "a budget is a whole number of instructions")
    end
    check_foreground(foreground)
    local line = "run " .. program_id(id) .. " " .. budget
    if foreground then
        line = line .. " foreground"
    end
    return run_report(self, request(self, "run", line), "run")
end

--- Upload `program` and run it. Options: `budget` (1000), `id` (1) and
--- `foreground` (false; see `run_id`).
function Board:run(program, options)
    options = options or {}
    for key in pairs(options) do
        if key ~= "budget" and key ~= "id" and key ~= "foreground" then
            errors.raise("usage", "unknown run option '" .. tostring(key)
                .. "'; the options are budget, id and foreground")
        end
    end
    -- Check every option before the upload writes anything.
    check_foreground(options.foreground)
    self:upload(program, options.id)
    return self:run_id(options.id, options.budget, options.foreground)
end

function Board:stop()
    return run_report(self, request(self, "stop", "stop"), "stop")
end

function Board:ping()
    request(self, "ping", "ping")
    return true
end

--- Release everything on the board.  Returns `true`, then what the board did
--- to its pins meanwhile (a `sim://` board) and how many events it dropped.
--- A board that could not release something raises a `board` error, whose
--- `events` say what was done; its VM is reset all the same.
function Board:reset()
    local events, dropped = event_info(request(self, "reset", "reset"))
    return true, events, dropped
end

--- End the session. Safe to call twice, and never raises for a dead process.
function Board:close()
    local connection = connection_of(self)
    if connection.closed then
        return
    end
    if connection.process:write_line("quit") then
        connection.process:read_line()
    end
    shut(connection)
end

--- Take over a started process: read its start-up line and return the board.
local function attach(process)
    local board = setmetatable({}, BOARD_META)
    local connection = { process = process, closed = false }
    CONNECTIONS[board] = connection
    local ok, result = pcall(receive, connection, "session")
    if not ok then
        shut(connection)
        error(result, 0)
    end
    rawset(board, "session", board_info(result))
    return board
end

return { attach = attach }

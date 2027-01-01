-- builder.lua -- writing a Board VM program as Lua calls.
--
-- The builder produces *assembly words* and nothing else:
--
--     p:gpio_open(13, "output")   -->   push_u16:13 push_u8:1
--                                       call:gpio_open local_set:0
--
-- Turning words into bytecode, resolving jumps and checking the result all
-- happen in Rust, inside `board-vm-session`. That is deliberate: there is one
-- assembler and one validator, and this file is neither.
--
-- What the builder does own is *local slots*. The VM has eight. An open pin
-- keeps its handle in one, and a running `repeat_` keeps its counter in one.

local errors = require("coding_adventures.board_vm_session.errors")

local SLOTS = 8
local MODES = { input = 0, output = 1, input_pullup = 2, input_pulldown = 3 }

local function usage(message)
    errors.raise("usage", message)
end

local function whole(value, what, low, high)
    if math.type(value) ~= "integer" or value < low or value > high then
        usage(what .. " must be a whole number from " .. low .. " to " .. high)
    end
    return value
end

-- A table of methods whose misspellings are loud. Without this, `p:slep(5)`
-- says only "attempt to call a nil value", which does not help the person who
-- typed it.
local function strict(what, methods)
    local names = {}
    for name in pairs(methods) do
        names[#names + 1] = name
    end
    table.sort(names)
    local list = table.concat(names, ", ")
    return {
        __index = function(_, key)
            local method = methods[key]
            if method == nil then
                usage(what .. " has no method '" .. tostring(key)
                    .. "'; its methods are: " .. list)
            end
            return method
        end,
    }
end

----------------------------------------------------------------------------
-- The builder
----------------------------------------------------------------------------

local Builder = {}

-- Private state lives under a key no caller can spell by accident.
local STATE = setmetatable({}, { __mode = "k" })

local function state_of(builder)
    return STATE[builder] or usage("call builder methods with ':', as in p:sleep(5)")
end

local function push(state, ...)
    if state.sealed then
        usage("this program is already built")
    end
    for _, word in ipairs({ ... }) do
        state.words[#state.words + 1] = word
    end
end

local function take_slot(state)
    for slot = 0, SLOTS - 1 do
        if not state.used[slot] then
            state.used[slot] = true
            return slot
        end
    end
    usage("the VM has only " .. SLOTS .. " local slots for open pins and loops")
end

----------------------------------------------------------------------------
-- Pins
----------------------------------------------------------------------------

local Pin = {}
local PINS = setmetatable({}, { __mode = "k" })

local function pin_of(pin)
    local info = PINS[pin] or usage("call pin methods with ':', as in led:high()")
    if info.closed then
        usage("this pin is closed")
    end
    return info
end

local function write(pin, word)
    local info = pin_of(pin)
    push(info.state, "local_get:" .. info.slot, word, "call:gpio_write")
end

function Pin:high()
    write(self, "push_true")
end

function Pin:low()
    write(self, "push_false")
end

function Pin:write(level)
    if type(level) ~= "boolean" then
        usage("write takes true or false")
    end
    write(self, level and "push_true" or "push_false")
end

--- Leaves the level (a bool) on the VM's stack.
function Pin:read()
    local info = pin_of(self)
    push(info.state, "local_get:" .. info.slot, "call:gpio_read")
end

function Pin:close()
    local info = pin_of(self)
    if info.state.loops > 0 then
        usage("close a pin after repeat_, not inside it")
    end
    push(info.state, "local_get:" .. info.slot, "call:gpio_close")
    info.state.used[info.slot] = nil
    info.closed = true
end

local PIN_META = strict("a pin", Pin)

----------------------------------------------------------------------------
-- Program-level methods
----------------------------------------------------------------------------

function Builder:gpio_open(number, mode)
    local state = state_of(self)
    whole(number, "the pin", 0, 65535)
    local code = MODES[mode]
    if not code then
        usage("the mode must be input, output, input_pullup or input_pulldown")
    end
    if state.loops > 0 then
        usage("open pins before repeat_, not inside it")
    end
    local slot = take_slot(state)
    push(state, "push_u16:" .. number, "push_u8:" .. code,
        "call:gpio_open", "local_set:" .. slot)
    local pin = setmetatable({}, PIN_META)
    PINS[pin] = { state = state, slot = slot }
    return pin
end

function Builder:sleep(ms)
    push(state_of(self), "push_u16:" .. whole(ms, "sleep", 0, 65535),
        "call:time_sleep_ms")
end

--- Leaves the board's millisecond clock on the VM's stack.
function Builder:time_now()
    push(state_of(self), "call:time_now_ms")
end

--- Run `body` `times` times:
---
---     counter = times
---     label: body; counter = counter - 1; if counter != 0 goto label
function Builder:repeat_(times, body)
    local state = state_of(self)
    whole(times, "repeat_ count", 1, 65535)
    if type(body) ~= "function" then
        usage("repeat_ takes a count and a function")
    end
    local slot = take_slot(state)
    state.labels = state.labels + 1
    local label = "loop" .. state.labels
    push(state, "push_u16:" .. times, "local_set:" .. slot, "label:" .. label)
    state.loops = state.loops + 1
    body()
    state.loops = state.loops - 1
    local get = "local_get:" .. slot
    push(state, get, "push_u8:1", "sub_u32", "local_set:" .. slot,
        get, "nez_u32", "jump_if_true:" .. label)
    state.used[slot] = nil
end

function Builder:halt()
    push(state_of(self), "halt")
end

function Builder:return_top()
    push(state_of(self), "return_top")
end

--- Any other assembly word, such as `add_u32` or `call:gpio_read`.
function Builder:emit(word)
    -- One word means one word: a space or newline here would change the
    -- request line that carries it.
    if type(word) ~= "string" or not word:match("^[%w_:%-]+$") then
        usage("emit takes a single assembly word")
    end
    push(state_of(self), word)
end

local BUILDER_META = strict("the program builder", Builder)

--- Call `body(builder)` and return the finished `{ words = {...} }`.
local function build(body)
    if type(body) ~= "function" then
        usage("program takes a function")
    end
    local builder = setmetatable({}, BUILDER_META)
    local state = { words = {}, used = {}, labels = 0, loops = 0 }
    STATE[builder] = state
    body(builder)
    push(state, "halt")
    state.sealed = true
    return { words = state.words }
end

return { build = build }

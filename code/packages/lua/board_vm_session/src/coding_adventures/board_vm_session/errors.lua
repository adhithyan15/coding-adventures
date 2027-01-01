-- errors.lua -- the one shape every failure takes.
--
-- A failed call raises a table, not a string, so that a program can branch on
-- what happened:
--
--     local ok, err = pcall(board.ping, board)
--     if not ok and err.kind == "transport" then ... end
--
-- `tostring(err)` gives a readable sentence for the programs that only print.

local errors = {}

local Error = {}
Error.__index = Error
Error.__tostring = function(self)
    local where = self.verb and (self.verb .. ": ") or ""
    return "board_vm_session: " .. where .. self.kind .. ": " .. self.message
end

--- Build an error value. `extra` may carry `verb`, `code` and `events`.
function errors.new(kind, message, extra)
    local value = { kind = kind, message = message }
    for key, field in pairs(extra or {}) do
        value[key] = field
    end
    return setmetatable(value, Error)
end

--- Raise it. Level 0: the table is the message, with no position prefixed.
function errors.raise(kind, message, extra)
    error(errors.new(kind, message, extra), 0)
end

return errors

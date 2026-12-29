-- posix.lua -- the one file that starts a program.
--
-- Standard Lua can open a pipe to a program in *one* direction:
-- `io.popen(command, "w")` lets us write to it, and that is all. To also read
-- what it says, we make a named pipe (a FIFO) first and have the shell send
-- the program's output into it:
--
--                 popen "w"                        FIFO
--     Lua  ------------------->  board-vm-session  ------->  Lua (io.open)
--            requests on stdin                      responses on stdout
--
-- Order matters. Our `io.open` for reading waits until somebody opens the FIFO
-- for writing, so the shell does that first, on a line of its own:
--
--     exec >'fifo'          connect (and let our io.open return)
--     'program' 'args'      run it, its output going down the FIFO
--     exec cat >/dev/null   see below
--
-- `sh` runs one line before it parses the next, so even a command it cannot
-- parse leaves us with end of output instead of waiting forever. Both ends are
-- connected when `io.open` returns, and we can then delete the FIFO's name:
-- the open pipe keeps working and nothing is left behind, even if we crash.
--
-- There is one more trap. Writing to a program that has exited raises
-- SIGPIPE, which would kill the whole Lua process. So after the program the
-- shell runs `cat > /dev/null`, which quietly swallows anything still being
-- written. The program's exit closes the FIFO, so we still see end of output.
--
-- The `io` and `os` tables are passed in by the application. This module does
-- not reach for the global ones.

local errors = require("coding_adventures.board_vm_session.errors")

local posix = {}

--- Quote one argument for `sh`, so that nothing in it is ever interpreted.
-- Inside single quotes every character is literal. A single quote itself is
-- written by closing, adding an escaped quote, and opening again: '\''
function posix.quote(text)
    if type(text) ~= "string" or text:find("\0", 1, true) then
        errors.raise("usage", "program arguments must be strings without NUL")
    end
    return "'" .. text:gsub("'", "'\\''") .. "'"
end

--- The shell command that runs `argv` with its output into `fifo`.
function posix.command_line(argv, fifo)
    local words = {}
    for index, argument in ipairs(argv) do
        words[index] = posix.quote(argument)
    end
    return "exec > " .. posix.quote(fifo) .. "\n"
        .. table.concat(words, " ") .. "\n"
        .. "exec cat > /dev/null"
end

local Process = {}
Process.__index = Process

function Process:write_line(line)
    local ok, reason = self.writer:write(line, "\n")
    if ok then
        ok, reason = self.writer:flush()
    end
    if not ok then
        return nil, reason
    end
    return true
end

function Process:read_line()
    return self.reader:read("l")
end

function Process:close()
    -- Closing our end of stdin is what lets the program finish.
    self.writer:close()
    self.reader:close()
end

--- Make a launcher `argv -> process` from the host's `io` and `os`.
function posix.launcher(io_library, os_library)
    if not (io_library and os_library) then
        errors.raise("usage", "posix.launcher takes the io and os libraries")
    end
    return function(argv)
        -- `tmpname` creates a fresh file, which reserves a name nobody else
        -- has; the private directory beside it then holds the FIFO.
        local reserved = os_library.tmpname()
        local directory = reserved .. ".d"
        local fifo = directory .. "/responses"
        -- If mkdir fails, `directory` is not ours: someone may have put a
        -- link to one of the user's directories there first. Then only the
        -- reserved file, which is ours, is removed; nothing inside or under
        -- `directory` is touched.
        if not os_library.execute("mkdir -m 700 " .. posix.quote(directory)) then
            os_library.remove(reserved)
            errors.raise("closed", "could not create a private directory with mkdir")
        end
        local function tidy()
            os_library.remove(fifo)
            os_library.remove(directory)
            os_library.remove(reserved)
        end
        if not os_library.execute("mkfifo -m 600 " .. posix.quote(fifo)) then
            tidy()
            errors.raise("closed", "could not create a FIFO with mkfifo")
        end
        local writer = io_library.popen(posix.command_line(argv, fifo), "w")
        if not writer then
            tidy()
            errors.raise("closed", "could not start a shell")
        end
        local reader = io_library.open(fifo, "r")
        tidy()
        if not reader then
            writer:close()
            errors.raise("closed", "could not open the response FIFO")
        end
        return setmetatable({ writer = writer, reader = reader }, Process)
    end
end

return posix

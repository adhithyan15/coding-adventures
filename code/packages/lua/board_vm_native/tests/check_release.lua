-- Run against the library as a release builds it, after the tests (which use
-- a panic-probe build): it must have no deliberate panic.
--
--   lua tests/check_release.lua <library>

local library = assert(arg[1], "name the library to check")
local file = assert(io.open(library, "rb"), "no library at " .. library)
local built = file:read("*a")
file:close()

-- The control: a file that is not the module would pass an absence check.
assert(built:find("bluetooth_transact", 1, true), "this is not the Board VM module")
for _, name in ipairs({ "panic_probe", "panic probe at" }) do
    assert(not built:find(name, 1, true), "a release build names " .. name)
end
print("release build: no panic probe")

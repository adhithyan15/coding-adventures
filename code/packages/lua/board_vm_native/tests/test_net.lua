-- The panic net: every function of the native module raises, and none aborts
-- (issue #24263).
--
-- A panic that unwinds into Lua's C API kills the interpreter. The extension
-- wraps every function where its table is built (src/net.rs). Each wrapper
-- trips the panic probe under the function's own name, so arming that name
-- makes exactly that function panic. These tests go through *every* function
-- of the table, so a new one that is not netted fails them.
--
-- The probe exists only in a panic-probe build, which is what the BUILD
-- tests; check_release.lua shows a release library has none.

package.path = "../src/?.lua;../src/?/init.lua;" .. package.path

local board_vm = require("coding_adventures.board_vm_native")

local function load_native()
    for _, name in ipairs({
        "libboard_vm_native.dylib", "libboard_vm_native.so", "board_vm_native.dll",
    }) do
        local loader = package.loadlib("../target/release/" .. name, "luaopen_board_vm_native")
        if loader then
            return loader()
        end
    end
    error("the native library was not built")
end

local native = load_native()

-- Arm each function and call it; the names of those that did not raise the
-- panic. A netted function panics before it looks at its arguments.
local function unnetted(names, arm_as)
    local failed = {}
    for _, name in ipairs(names) do
        native.panic_probe_arm(arm_as or name)
        local ok, message = pcall(native[name])
        local expected = "native_panic: " .. name .. " panicked: panic probe at"
        if ok or not tostring(message):find(expected, 1, true) then
            failed[#failed + 1] = name
        end
    end
    native.panic_probe_arm("")
    return failed
end

local function read(path)
    local file = assert(io.open(path, "r"))
    local text = file:read("*a")
    file:close()
    return (text:gsub("//[^\n]*", ""))
end

-- Source that makes a function Lua can call without net.rs.
local function around_the_net(code)
    local found = {}
    for name in code:gmatch('extern%s+"[^"]*"%s+fn%s+([%w_]+)') do
        if name ~= "luaopen_board_vm_native" then
            found[#found + 1] = "extern fn " .. name
        end
    end
    -- The table's one literal row is its null sentinel.
    for row in code:gmatch("luaL_Reg%s*(%b{})") do
        if not row:find("func:%s*None") then
            found[#found + 1] = "a luaL_Reg literal"
        end
    end
    return found
end

describe("the panic net", function()
    it("turns a panic in every function of the table into a Lua error", function()
        local names = {}
        for name, value in pairs(native) do
            assert.are.equal("function", type(value))
            names[#names + 1] = name
        end
        table.sort(names)
        -- The controls: the enumeration sees the module's families.
        assert.is_true(#names >= 21)
        for _, expected in ipairs({ "bluetooth_transact", "hello_wire", "devices" }) do
            assert.is_function(native[expected])
        end
        assert.are.same({}, unnetted(names))
        -- The interpreter lives and the module works.
        assert.is_table(native.defaults())
    end)

    it("refuses a function that does not panic", function()
        -- The negative control: armed under another name, the function
        -- returns normally, as one outside the net would.
        assert.are.same({ "known_targets" }, unnetted({ "known_targets" }, "nothing"))
    end)

    it("nets bluetooth_transact and the protocol builders, which then work", function()
        local calls = {
            bluetooth_transact = function()
                return board_vm.bluetooth_transact("not an endpoint", "frame")
            end,
            hello_wire = function() return native.hello_wire(1, "net-test", 7) end,
            blink_module = function() return native.blink_module(13, 250, 250, 4) end,
        }
        for name, call in pairs(calls) do
            native.panic_probe_arm(name)
            local ok, message = pcall(call)
            assert.is_false(ok)
            assert.truthy(message:find("native_panic: " .. name, 1, true))
            assert.is_nil(message:find("[^ -~]"), "the message is not escaped")
        end
        assert.is_table(native.hello_wire(1, "net-test", 7))
        assert.is_string(native.blink_module(13, 250, 250, 4))
        -- An ordinary refusal is still an ordinary error.
        local ok, message = pcall(calls.bluetooth_transact)
        assert.is_false(ok)
        assert.is_nil(message:find("native_panic", 1, true))
    end)

    it("has no function made outside the net", function()
        local code = read("../src/lib.rs")
        -- The control: there is source to read.
        assert.truthy(code:find("entry!", 1, true))
        assert.are.same({}, around_the_net(code))
    end)

    it("uses a bridge with no C function of its own", function()
        -- lua-bridge declares Lua's API, and has a macro for a luaopen this
        -- module does not use. No __gc or other callback that a panic could
        -- unwind out of; the module makes no userdata.
        local bridge = read("../../../rust/lua-bridge/src/lib.rs")
        local found = {}
        for name in bridge:gmatch('extern%s+"C"%s+fn%s+([%w_]+)') do
            found[#found + 1] = name
        end
        assert.are.same({ "fn_name" }, found)
        local code = read("../src/lib.rs")
        assert.is_nil(code:find("lua_module!", 1, true))
        assert.is_nil(code:find("lua_newuserdata", 1, true))
    end)

    -- A lua_error made while a body holds a Vec or a String jumps over it, and
    -- leaks it at a size the caller chose. So only net.rs raises.
    local raising = {
        "lua_error", "raise_error", "luaL_error", "luaL_argerror", "luaL_check%w+",
        "luaL_opt%w+", "lua_getfield", "lua_gettable", "lua_geti", "lua_getglobal",
        "lua_call", "lua_next", "lua_len", "lua_concat", "lua_arith",
        "lua_compare", "lua_setfield", "lua_settable", "lua_seti", "lua_setglobal",
        "luaL_tolstring",
    }

    local function raising_calls(code)
        local found = {}
        for _, pattern in ipairs(raising) do
            for name in code:gmatch("%f[%w_](" .. pattern .. ")%f[^%w_]") do
                found[#found + 1] = name
            end
        end
        return found
    end

    it("raises only in the net", function()
        assert.are.same({}, raising_calls(read("../src/lib.rs")))
        -- Controls: it sees them where they are, and in a new place.
        assert.are.same({ "lua_error", "lua_error" }, raising_calls(read("../src/net.rs")))
        assert.are.same({ "luaL_checkinteger" }, raising_calls("luaL_checkinteger(L, 1)"))
    end)

    -- Each call is refused while the body holds a copy of 64 KiB the caller
    -- chose: a jump over it would lose 128 MiB in 2000 calls.
    local function resident_kib()
        local ps = assert(io.popen("ps -o rss= -p $PPID"))
        local kib = tonumber(ps:read("*a"))
        ps:close()
        return kib
    end

    it("leaks nothing from a refused call", function()
        if package.config:sub(1, 1) == "\\" then
            pending("needs ps")
            return
        end
        local big = string.rep("x", 65536)
        local refused = {
            ["a later argument"] = function() return native.hello_wire(1, big, -1) end,
            ["the library's own refusal"] = function()
                return native.program_chunk_wire(1, 1, 0, big)
            end,
            ["a second string"] = function() return native.bluetooth_transact(big, {}) end,
            ["a later element"] = function() return native.classify_devices({ big, {} }) end,
            ["a later field"] = function()
                return native.bluetooth_endpoint_candidates({ { id = big, name = {} } })
            end,
        }
        for name, call in pairs(refused) do
            assert.is_false((pcall(call)), name)
            for _ = 1, 200 do pcall(call) end
            collectgarbage("collect")
            local before = resident_kib()
            for _ = 1, 2000 do pcall(call) end
            collectgarbage("collect")
            local grown = resident_kib() - before
            assert.is_true(grown < 40 * 1024, name .. ": " .. grown .. " KiB grown")
        end
    end)

    -- Fields are read raw. A proxy would be read as empty, so it is refused.
    it("refuses a table with a metatable", function()
        local function proxy(fields)
            return setmetatable({}, { __index = fields })
        end
        local candidates = native.bluetooth_endpoint_candidates
        local calls = {
            ["the paths"] = function() return native.classify_devices(proxy({ "/dev/cu.a" })) end,
            ["the devices"] = function() return candidates(proxy({ { id = "a" } })) end,
            ["a device"] = function() return candidates({ proxy({ id = "a" }) }) end,
            ["a string list"] = function()
                return candidates({ { id = "a", service_uuids = proxy({ "u" }) } })
            end,
            ["a byte list"] = function()
                return candidates({ { id = "a", board_vm_rfcomm_channels = proxy({ 1 }) } })
            end,
        }
        for name, call in pairs(calls) do
            local ok, message = pcall(call)
            assert.is_false(ok, name)
            assert.truthy(tostring(message):find("a plain table is expected", 1, true), name)
        end
        -- The control: the same as plain tables are taken.
        assert.is_table(native.classify_devices({ "/dev/cu.a" }))
        assert.is_table(candidates({
            { id = "a", service_uuids = { "u" }, board_vm_rfcomm_channels = { 1 } },
        }))
    end)

    -- `#` of a sparse table can be any of its borders, 2^40 among them.
    it("sizes nothing from a sparse table's length", function()
        local sparse = {}
        -- Filled from the top down: `#` is then 2^40, not a small border.
        for power = 40, 0, -1 do
            sparse[1 << power] = "/dev/cu.a"
        end
        assert.are.equal(1 << 40, #sparse)
        for _, call in ipairs({
            function() return native.classify_devices(sparse) end,
            function() return native.bluetooth_endpoint_candidates(sparse) end,
            function()
                return native.bluetooth_endpoint_candidates({ { id = "a", service_uuids = sparse } })
            end,
        }) do
            assert.is_false((pcall(call)))
        end
        assert.is_table(native.classify_devices({ "/dev/cu.a" }))
    end)

    it("sees a function made outside the net", function()
        local rogue = read("../src/lib.rs")
            .. '\nunsafe extern "C" fn lua_rogue() {}\nluaL_Reg { func: Some(lua_rogue) }\n'
        assert.are.same({ "extern fn lua_rogue", "a luaL_Reg literal" }, around_the_net(rogue))
    end)
end)

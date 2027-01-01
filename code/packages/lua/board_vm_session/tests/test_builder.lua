local builder = require("coding_adventures.board_vm_session.builder")
local fake = require("fake_process")

local function words(body)
    return table.concat(builder.build(body).words, " ")
end

local function refused(body, fragment)
    local err = fake.failure(builder.build, body)
    assert.are.equal("usage", err.kind)
    assert.truthy(err.message:find(fragment, 1, true), err.message)
end

describe("program builder", function()
    it("writes the words of a blink", function()
        local text = words(function(p)
            local led = p:gpio_open(13, "output")
            p:repeat_(3, function()
                led:high()
                p:sleep(250)
                led:low()
            end)
            led:close()
        end)
        assert.are.equal(
            "push_u16:13 push_u8:1 call:gpio_open local_set:0 "
            .. "push_u16:3 local_set:1 label:loop1 "
            .. "local_get:0 push_true call:gpio_write "
            .. "push_u16:250 call:time_sleep_ms "
            .. "local_get:0 push_false call:gpio_write "
            .. "local_get:1 push_u8:1 sub_u32 local_set:1 local_get:1 nez_u32 "
            .. "jump_if_true:loop1 local_get:0 call:gpio_close halt", text)
    end)

    it("covers reads, writes, the clock, returns and raw words", function()
        local text = words(function(p)
            local pin = p:gpio_open(4, "input_pullup")
            pin:write(true)
            pin:write(false)
            pin:read()
            p:emit("bool_to_u32")
            p:time_now()
            p:emit("add_u32")
            p:return_top()
            p:halt()
        end)
        assert.are.equal(
            "push_u16:4 push_u8:2 call:gpio_open local_set:0 "
            .. "local_get:0 push_true call:gpio_write "
            .. "local_get:0 push_false call:gpio_write "
            .. "local_get:0 call:gpio_read bool_to_u32 call:time_now_ms add_u32 "
            .. "return_top halt halt", text)
    end)

    it("reuses the slots of closed pins and finished loops", function()
        local text = words(function(p)
            for _ = 1, 20 do
                p:gpio_open(1, "input"):close()
                p:repeat_(2, function() end)
            end
        end)
        assert.falsy(text:find("local_set:1", 1, true))
    end)

    it("fails loudly on a misspelled method", function()
        refused(function(p) p:slep(1) end, "has no method 'slep'")
        refused(function(p) p:slep(1) end, "gpio_open")
        refused(function(p) p:gpio_open(1, "output"):hgih() end,
            "a pin has no method 'hgih'")
    end)

    it("refuses wrong arguments and wrong calls", function()
        refused(function(p) p:gpio_open(-1, "output") end, "the pin")
        refused(function(p) p:gpio_open(1, "out") end, "the mode")
        refused(function(p) p:sleep(1.5) end, "sleep")
        refused(function(p) p:sleep(65536) end, "sleep")
        refused(function(p) p:repeat_(0, function() end) end, "repeat_ count")
        refused(function(p) p:repeat_(1) end, "a function")
        refused(function(p) p:emit("halt halt") end, "single assembly word")
        refused(function(p) p:emit("a\nping") end, "single assembly word")
        refused(function(p) p:emit(1) end, "single assembly word")
        refused(function(p) p:gpio_open(1, "output"):write(1) end, "true or false")
        refused(function(p) p.sleep(5) end, "with ':'")
        refused(function(p) p:gpio_open(1, "output").high() end, "with ':'")
        assert.are.equal("usage", fake.failure(builder.build, nil).kind)
    end)

    it("protects the pin handles", function()
        refused(function(p)
            local pin = p:gpio_open(1, "output")
            pin:close()
            pin:high()
        end, "closed")
        refused(function(p)
            p:repeat_(2, function() p:gpio_open(1, "output") end)
        end, "before repeat_")
        refused(function(p)
            local pin = p:gpio_open(1, "output")
            p:repeat_(2, function() pin:close() end)
        end, "after repeat_")
        refused(function(p)
            for pin = 1, 9 do
                p:gpio_open(pin, "output")
            end
        end, "8 local slots")
    end)

    it("seals a finished program", function()
        local kept
        builder.build(function(p) kept = p end)
        local err = fake.failure(function() kept:sleep(1) end)
        assert.truthy(err.message:find("already built", 1, true))
    end)
end)

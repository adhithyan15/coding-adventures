local protocol = require("coding_adventures.board_vm_session.protocol")

describe("protocol", function()
    it("parses ok and err lines", function()
        local reply = protocol.parse("ok run program_id=1 returns= status=halted")
        assert.is_true(reply.ok)
        assert.are.equal("run", reply.verb)
        assert.are.same({ program_id = "1", returns = "", status = "halted" },
            reply.fields)
        reply = protocol.parse("err upload kind=unknown_op message=push_u9%3A1")
        assert.is_false(reply.ok)
        assert.are.equal("push_u9:1", protocol.decode(reply.fields.message))
        assert.are.same({}, protocol.parse("ok ping").fields)
    end)

    it("refuses anything else", function()
        for _, line in ipairs({
            "", "ok", "nonsense here", "yes ping", "ok ping!", "ok ping extra",
            "ok ping a=1 a=2", "err ping message=x",
            "ok ping " .. string.rep("x", protocol.MAX_RESPONSE_BYTES),
        }) do
            local reply, reason = protocol.parse(line)
            assert.is_nil(reply, line:sub(1, 40))
            assert.is_string(reason)
        end
    end)

    it("splits lists and reads numbers", function()
        assert.are.same({ "a", "b:c" }, protocol.list("a;b:c", ";"))
        assert.are.same({}, protocol.list(nil, ","))
        assert.are.equal(12, protocol.integer({ n = "12" }, "n"))
        assert.is_nil(protocol.integer({ n = "-1" }, "n"))
        assert.is_nil(protocol.integer({}, "n"))
    end)

    it("reads every kind of return value", function()
        local cases = {
            ["unit"] = { type = "unit" },
            ["bool:true"] = { type = "bool", value = true },
            ["bool:false"] = { type = "bool", value = false },
            ["u8:1"] = { type = "u8", value = 1 },
            ["u16:2"] = { type = "u16", value = 2 },
            ["u32:4294967295"] = { type = "u32", value = 4294967295 },
            ["i16:-4"] = { type = "i16", value = -4 },
            ["handle:5"] = { type = "handle", value = 5 },
            ["bytes:0aFF"] = { type = "bytes", value = "\10\255" },
            ["string:a%20b"] = { type = "string", value = "a b" },
        }
        for word, value in pairs(cases) do
            assert.are.same(value, protocol.value(word), word)
        end
        for _, word in ipairs({ "u8:x", "bool:1", "bytes:a", "bytes:zz",
            "float:1", "nothing" }) do
            assert.is_nil(protocol.value(word), word)
        end
    end)
end)

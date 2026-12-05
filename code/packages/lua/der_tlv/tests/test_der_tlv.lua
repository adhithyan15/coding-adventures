package.path = "../src/?.lua;../src/?/init.lua;"
    .. "../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;"
    .. package.path

local der_tlv = require("coding_adventures.der_tlv")
local tb = require("coding_adventures.test_bootstrap")
local Canon = tb.Canon
local Harness = tb.Harness
local StrictJson = tb.StrictJson
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local function to_plain(node)
    local ty = type(node)
    if ty == "boolean" or ty == "string" then
        return node
    end
    if ty ~= "table" then
        return node
    end
    if node.kind == "null" then
        return nil
    elseif node.kind == "number" then
        return math.tointeger(node.text) or tonumber(node.text)
    elseif node.kind == "array" then
        local out = {}
        for i = 1, #node do
            out[i] = to_plain(node[i])
        end
        return out
    elseif node.kind == "object" then
        local out = {}
        for _, key in ipairs(node.keys) do
            out[key] = to_plain(node.map[key])
        end
        return out
    end
    return node
end

local function read_fixture()
    local handle = assert(io.open("../../../../specs/fixtures/der-tlv-v1/cases.json", "rb"))
    local contents = handle:read("*a")
    handle:close()
    local decoded, decode_error = StrictJson.parse(contents)
    expect(decode_error).to_be_nil()
    return to_plain(decoded)
end

local FIXTURE = read_fixture()

local function hex_to_bytes(value)
    return (value:gsub("..", function(pair) return string.char(tonumber(pair, 16)) end))
end

local function materialize(segments)
    local parts = {}
    for _, segment in ipairs(segments) do
        if segment.hex ~= nil then
            parts[#parts + 1] = hex_to_bytes(segment.hex)
        else
            parts[#parts + 1] = string.rep(hex_to_bytes(segment.repeat_hex), segment.count)
        end
    end
    return table.concat(parts)
end

local function case_limits(test_case)
    local result = {}
    for name, value in pairs(FIXTURE.defaults) do result[name] = value end
    for name, value in pairs(test_case.limits or {}) do result[name] = value end
    if result.max_value_len == "host-max" then result.max_value_len = der_tlv.HOST_MAX end
    return result
end

local function element_projection(element, offset)
    return {
        outcome = "element",
        element_offset = offset,
        tag = element.tag,
        header_len = #element:header(),
        encoded_len = #element:encoded(),
        remainder_offset = offset + #element:encoded(),
    }
end

local function error_projection(problem)
    return { outcome = "error", error_id = problem.kind, offset = problem.offset }
end

local function capture(operation)
    local ok, first, second = pcall(operation)
    if ok then return first, second, nil end
    return nil, nil, first
end

local function run_decode(test_case, input, limits)
    local element, remainder, problem = capture(function()
        if test_case.operation == "decode-one" then
            return der_tlv.decode_one(input, limits)
        end
        return der_tlv.decode_exact(input, limits)
    end)
    if problem ~= nil then return error_projection(problem) end
    local result = element_projection(element, 0)
    if remainder ~= nil then
        expect(#input - #remainder).to_be(result.remainder_offset)
    end
    return result
end

local function run_cursor(test_case, input, limits)
    local cursor = der_tlv.new_cursor(input, limits)
    local events = {}
    for _, action in ipairs(test_case.actions) do
        if action == "finish" then
            local _, _, problem = capture(function() return cursor:finish() end)
            events[#events + 1] = problem == nil
                and { outcome = "finished" }
                or error_projection(problem)
        else
            local offset = #input - #cursor:remaining()
            local element, _, problem = capture(function() return cursor:read() end)
            if problem ~= nil then
                events[#events + 1] = error_projection(problem)
            elseif element == nil then
                events[#events + 1] = { outcome = "end" }
            else
                events[#events + 1] = element_projection(element, offset)
            end
        end
    end
    return {
        events = events,
        elements_read = cursor.elements_read,
        remaining_offset = #input - #cursor:remaining(),
    }
end

local suite = Harness.Suite.new()

suite:add("der_tlv/pins_closed_fixture", function()
    expect(#FIXTURE.cases).to_be(54)
    expect(#FIXTURE.error_ids).to_be(17)
    return Verdict.pass()
end)

for _, test_case in ipairs(FIXTURE.cases) do
    suite:add("der_tlv/" .. test_case.id, function()
        local input = materialize(test_case.input)
        local actual = test_case.operation == "cursor"
            and run_cursor(test_case, input, case_limits(test_case))
            or run_decode(test_case, input, case_limits(test_case))
        expect(actual).to_equal(test_case.expected)
        if test_case.redacted_input_hex ~= nil then
            expect(Canon.render(actual)).is_not.to_contain(test_case.redacted_input_hex)
        end
        return Verdict.pass()
    end)
end

suite:add("der_tlv/exposes_exact_slices_and_defaults", function()
    local element = der_tlv.decode_exact("\x04\x01\x2a")
    expect(element:header()).to_be("\x04\x01")
    expect(element:value()).to_be("\x2a")
    expect(der_tlv.default_limits().max_elements).to_be(4096)
    return Verdict.pass()
end)

suite:add("der_tlv/rejects_invalid_limits_and_inputs", function()
    expect(function() der_tlv.decode_exact("", { max_elements = -1 }) end).to_throw()
    expect(function()
        der_tlv.decode_exact("", { max_tag_number = 0x100000000 })
    end).to_throw()
    expect(function() der_tlv.decode_exact({}) end).to_throw()
    expect(function() der_tlv.new_cursor({}) end).to_throw()
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)

package.path = table.concat({
    "../src/?.lua",
    "../src/?/init.lua",
    "../../test_bootstrap/src/?.lua",
    "../../test_bootstrap/src/?/init.lua",
    package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local http_core = require("coding_adventures.http_core")

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if not ok then
            if getmetatable(err) == tb.Expect.AssertionError then
                return Verdict.fail("not-deep-equal", err.message)
            end
            error(err, 0)
        end
        return Verdict.pass()
    end)
end

test("http_core/parses_and_renders_versions", function()
    local version = http_core.parse_http_version("HTTP/1.1")
    expect(version.major).to_be(1)
    expect(version.minor).to_be(1)
    expect(http_core.http_version_to_string(version)).to_be("HTTP/1.1")
end)

test("http_core/looks_up_headers_case_insensitively", function()
    local headers = { http_core.header("Content-Type", "text/plain") }
    expect(http_core.find_header(headers, "content-type")).to_be("text/plain")
end)

test("http_core/parses_content_helpers", function()
    local headers = {
        http_core.header("Content-Length", "42"),
        http_core.header("Content-Type", "text/html; charset=utf-8"),
    }

    expect(http_core.parse_content_length(headers)).to_be(42)

    local media_type, charset = http_core.parse_content_type(headers)
    expect(media_type).to_be("text/html")
    expect(charset).to_be("utf-8")
end)

test("http_core/constructs_body_kinds", function()
    expect(http_core.body_none()).to_equal({ mode = "none", length = nil })
    expect(http_core.body_content_length(7)).to_equal({ mode = "content-length", length = 7 })
    expect(http_core.body_until_eof()).to_equal({ mode = "until-eof", length = nil })
    expect(http_core.body_chunked()).to_equal({ mode = "chunked", length = nil })
end)

os.exit(Harness.run_main(suite), true)

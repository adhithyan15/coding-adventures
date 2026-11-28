-- Public-API assurance for the 1990–1992 HTTP and HTML profiles.
-- The independent request oracle below makes framing decisions from the complete
-- wire suffix before inspecting payload bytes, matching the stated wire contract.
package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local web = require("coding_adventures.historical_web")
local tb = require("coding_adventures.test_bootstrap")

local function raises_kind(fn, kind)
  local ok, err = pcall(fn)
  assert.is_false(ok)
  assert.are.equal("table", type(err))
  assert.are.equal(kind, err.kind)
  return err
end

local function hex_bytes(hex)
  assert.are.equal(0, #hex % 2)
  return (hex:gsub("(..)", function(pair) return string.char(tonumber(pair, 16)) end))
end

local function read_fixture()
  local f = assert(io.open("../../../../specs/fixtures/historical-web-v1/vectors.json", "rb"))
  local raw = f:read("*a")
  f:close()
  local value, err = tb.StrictJson.parse(raw)
  assert.is_nil(err)
  assert.are.equal("object", value.kind)
  return value.map
end

local function oracle_request(wire)
  local line
  if #wire >= 2 and wire:sub(-2) == "\r\n" then line = wire:sub(1, -3)
  elseif #wire >= 1 and wire:sub(-1) == "\n" then line = wire:sub(1, -2)
  else return nil end
  if line:sub(1, 4) ~= "GET " then return nil end
  local address = line:sub(5)
  if #address == 0 or address:find("[^!-~]") then return nil end
  return address
end

local function actual_tree(doc)
  local function walk(index)
    local node = assert(doc:node_at(index), "node link outside arena")
    if node.kind == "text" then return node.text end
    local attrs = {}
    for i = node.first_attribute_index, node.first_attribute_index + node.attribute_count - 1 do
      local attr = assert(doc:attribute_at(i), "attribute range outside arena")
      attrs[attr.name] = attr.value
    end
    local children, child = {}, node.first_child_index
    while child ~= -1 do
      children[#children + 1] = walk(child)
      child = assert(doc:node_at(child), "child outside arena").next_sibling_index
    end
    return { tag = node.tag, attributes = attrs, children = children }
  end
  local roots, root = {}, doc:first_root()
  while root ~= -1 do
    roots[#roots + 1] = walk(root)
    root = assert(doc:node_at(root), "root outside arena").next_sibling_index
  end
  return roots
end

local function expected_tree(array)
  local result = {}
  for _, item in ipairs(array) do
    if type(item) == "string" then
      result[#result + 1] = item
    else
      assert.are.equal("object", item.kind)
      local m, attrs = item.map, {}
      for key, value in pairs(m.attributes.map) do
        if not (type(value) == "table" and value.kind == "null") then attrs[key] = value end
      end
      result[#result + 1] = { tag = m.tag, attributes = attrs, children = expected_tree(m.children) }
    end
  end
  return result
end

describe("historical web shared vectors", function()
  it("strictly reads and replays HTTP, HTML and exchange fixtures", function()
    local root = read_fixture()
    for _, key in ipairs({ "http-0.9", "html-tags-1992", "exchanges" }) do
      assert.are.equal(key == "http-0.9" and "object" or "array", root[key].kind, "fixture category " .. key)
    end
    local http = root["http-0.9"].map
    for _, vector in ipairs(http.requests) do
      local m = vector.map
      local address = m.address
      assert.are.equal("GET " .. address .. "\r\n", web.encode_http09_request(address))
      assert.are.equal(address, web.parse_http09_request(hex_bytes(m.wire_hex)))
    end
    for _, v in ipairs(http.invalid_addresses) do
      raises_kind(function() web.encode_http09_request(v) end, "invalid_address")
    end
    for _, v in ipairs(http.invalid_request_hex) do
      raises_kind(function() web.parse_http09_request(hex_bytes(v)) end, "invalid_request")
    end
    for _, v in ipairs(http.responses) do
      local m = v.map
      assert.are.equal(m.body, web.decode_http09_response(hex_bytes(m.wire_hex)))
    end
    for _, v in ipairs(http.invalid_response_hex) do
      raises_kind(function() web.decode_http09_response(hex_bytes(v)) end, "invalid_response")
    end
    assert.is_true(#root["html-tags-1992"] >= 10)
    for _, vector in ipairs(root["html-tags-1992"]) do
      local m = vector.map
      assert.are.same(expected_tree(m.tree), actual_tree(web.parse_html_tags_1992(m.source)), "HTML fixture " .. m.id)
    end
    assert.is_true(#root.exchanges >= 1)
    for _, exchange in ipairs(root.exchanges) do
      local m = exchange.map
      assert.are.equal(m.address, web.parse_http09_request(hex_bytes(m.request_hex)))
      assert.are.equal(m.request_hex:lower(), (web.encode_http09_request(m.address):gsub(".", function(c) return string.format("%02x", c:byte()) end)))
      local html = web.decode_http09_response(hex_bytes(m.response_hex))
      local doc = web.parse_html_tags_1992(html)
      assert.is_true(doc:node_count() > 0)
    end
  end)
end)

if not os.getenv("HWEB_COVERAGE") then
describe("HTTP/0.9 finite byte domains", function()
  it("checks every short complete request frame against an independent oracle", function()
    local cases, accepted = 0, 0
    for length = 0, 2 do
      local limit = 256 ^ length
      for word = 0, limit - 1 do
        local n, payload = word, {}
        for _ = 1, length do payload[#payload + 1] = string.char(n & 255); n = n >> 8 end
        payload = table.concat(payload)
        for _, ending in ipairs({ "\n", "\r\n" }) do
          local wire = "GET " .. payload .. ending
          local expected = oracle_request(wire)
          local ok, actual = pcall(web.parse_http09_request, wire)
          if expected then
            accepted = accepted + 1
            assert.is_true(ok, string.format("accepted oracle frame len=%d word=%d", length, word))
            assert.are.equal(expected, actual)
          else
            assert.is_false(ok, string.format("rejected oracle frame len=%d word=%d", length, word))
            assert.are.equal("invalid_request", actual.kind)
          end
          cases = cases + 1
        end
      end
    end
    assert.are.equal(131586, cases)
    assert.are.equal(17954, accepted)
  end)

  it("preserves each ASCII response octet and rejects each high octet", function()
    for byte = 0, 255 do
      local input = string.char(byte)
      local ok, result = pcall(web.decode_http09_response, input)
      if byte <= 127 then
        assert.is_true(ok, string.format("ASCII octet %02X", byte))
        assert.are.equal(input, result)
      else
        assert.is_false(ok, string.format("non-ASCII octet %02X", byte))
        assert.are.equal("invalid_response", result.kind)
      end
    end
  end)
end)
end

describe("typed error details and defensive snapshots", function()
  it("reports request and response errors with stable kind and byte offsets", function()
    local address = raises_kind(function() web.encode_http09_request("/bad\0") end, "invalid_address")
    assert.are.equal(4, address.offset)
    local empty = raises_kind(function() web.parse_http09_request("GET \n") end, "invalid_request")
    assert.are.equal(4, empty.offset)
    local response = raises_kind(function() web.decode_http09_response("a\128") end, "invalid_response")
    assert.are.equal(1, response.offset)
    assert.is_truthy(tostring(response):find("ASCII", 1, true))
    raises_kind(function() web.encode_http09_request(false) end, "invalid_address")
    raises_kind(function() web.parse_http09_request(false) end, "invalid_request")
    raises_kind(function() web.decode_http09_response(false) end, "invalid_response")
    raises_kind(function() web.parse_html_tags_1992(false) end, "invalid_unicode")
  end)

  it("keeps the private arena unchanged when callers edit returned records", function()
    local doc = web.parse_html_tags_1992('<A HREF="/safe">text</A>')
    local node = doc:node_at(doc:first_root())
    node.tag = "corrupted"
    local attr = doc:attribute_at(0)
    attr.value = "/corrupted"
    assert.are.equal("a", doc:node_at(doc:first_root()).tag)
    assert.are.equal("/safe", doc:attribute_at(0).value)
    local ok = pcall(function() doc.other = true end)
    assert.is_false(ok)
  end)
end)

describe("HTML arena and Unicode", function()
  it("returns stable zero-based arena ranges and links", function()
    local doc = web.parse_html_tags_1992('<A HREF=/x>left<B>middle</B>right</A><P>tail')
    assert.is_true(doc:node_count() >= 4)
    assert.are.equal(doc:node_count(), #doc:nodes())
    assert.are.equal(doc:attribute_count(), #doc:attributes())
    local nodes, attrs = doc:nodes(), doc:attributes()
    for index, node in ipairs(nodes) do
      local id = index - 1
      assert.are.same(node, doc:node_at(id))
      assert.is_true(node.parent_index == -1 or (node.parent_index >= 0 and node.parent_index < doc:node_count()))
      assert.is_true(node.first_child_index == -1 or (node.first_child_index >= 0 and node.first_child_index < doc:node_count()))
      assert.is_true(node.next_sibling_index == -1 or (node.next_sibling_index >= 0 and node.next_sibling_index < doc:node_count()))
      assert.is_true(node.first_attribute_index >= -1 and node.attribute_count >= 0)
      assert.is_true(node.first_attribute_index + node.attribute_count <= doc:attribute_count())
      for a = node.first_attribute_index, node.first_attribute_index + node.attribute_count - 1 do
        assert.is_not_nil(doc:attribute_at(a))
      end
    end
    for index, attr in ipairs(attrs) do assert.are.same(attr, doc:attribute_at(index - 1)) end
    assert.is_nil(doc:node_at(-1)); assert.is_nil(doc:node_at(doc:node_count()))
    assert.is_nil(doc:attribute_at(-1)); assert.is_nil(doc:attribute_at(doc:attribute_count()))
    local root = doc:first_root()
    assert.is_true(root >= 0 and root < doc:node_count())
    if not os.getenv("HWEB_COVERAGE") then
      local deep = web.parse_html_tags_1992(string.rep("<ADDRESS>", 12000) .. "x" .. string.rep("</ADDRESS>", 12000))
      assert.are.equal(12001, deep:node_count())
      local cursor = deep:first_root()
      for _ = 1, 12000 do cursor = deep:node_at(cursor).first_child_index end
      assert.are.equal("text", deep:node_at(cursor).kind)
    end
  end)

  it("accepts Unicode scalar boundaries and reports malformed UTF-8 byte offsets", function()
    for _, scalar in ipairs({ "\0", "A", "\u{7F}", "\u{80}", "\u{7FF}", "\u{800}", "\u{FFFF}", "\u{10000}", "\u{10FFFF}" }) do
      local doc = web.parse_html_tags_1992(scalar)
      assert.are.equal(scalar, doc:node_at(doc:first_root()).text)
    end
    for _, malformed in ipairs({ "\128", "\192\128", "\193\191", "\224\128\128", "\237\160\128", "\240\128\128\128", "\244\144\128\128", "\245\128\128\128", "\226\130", "\240\144\128", "\226A\172" }) do
      local ok, err = pcall(web.parse_html_tags_1992, "xy" .. malformed)
      assert.is_false(ok)
      assert.are.equal("invalid_unicode", err.kind)
      assert.are.equal(2, err.offset)
    end
  end)

  it("round-trips the complete valid Unicode scalar range as one text node", function()
    if os.getenv("HWEB_COVERAGE") then return end
    local chunks, count = {}, 0
    for codepoint = 0, 0x10ffff do
      if codepoint < 0xd800 or codepoint > 0xdfff then
        chunks[#chunks + 1] = utf8.char(codepoint)
        count = count + 1
      end
    end
    local source = table.concat(chunks)
    assert.are.equal(1112064, count)
    local doc = web.parse_html_tags_1992(source)
    assert.are.equal(1, doc:node_count())
    assert.are.equal(source, doc:node_at(doc:first_root()).text)
  end)

  it("matches Lua utf8.len on every one- and two-byte input", function()
    if os.getenv("HWEB_COVERAGE") then return end
    local cases = 0
    for length = 1, 2 do
      for word = 0, 256 ^ length - 1 do
        local n, bytes = word, {}
        for _ = 1, length do bytes[#bytes + 1] = string.char(n & 255); n = n >> 8 end
        local input = table.concat(bytes)
        local expected_count, builtin_bad_index = utf8.len(input)
        local ok, result = pcall(web.parse_html_tags_1992, input)
        if expected_count then
          assert.is_true(ok, string.format("builtin accepted length=%d word=%d", length, word))
          assert.are.equal((input:gsub("\r\n", "\n")), result:node_at(result:first_root()).text)
        else
          assert.is_false(ok, string.format("builtin rejected length=%d word=%d", length, word))
          assert.are.equal("invalid_unicode", result.kind)
          assert.are.equal(builtin_bad_index - 1, result.offset)
        end
        cases = cases + 1
      end
    end
    assert.are.equal(65792, cases)
  end)
end)

if not os.getenv("HWEB_COVERAGE") then
describe("VER05 and VER06 public API workloads", function()
  it("runs 900 seeded arbitrary-byte request checks", function()
    local gen = tb.Gens.bytes(0, 32)
    local verdict = tb.Runner.check(340280642, gen, function(payload)
      for _, ending in ipairs({ "\n", "\r\n" }) do
        local wire = "GET " .. payload .. ending
        local expected = oracle_request(wire)
        local ok, actual = pcall(web.parse_http09_request, wire)
        if expected then if not ok or actual ~= expected then return false end
        elseif ok or actual.kind ~= "invalid_request" then return false end
      end
      return true
    end, tb.Runner.Options.new({ num_tests = 900, ci = "off" }))
    assert.is_true(verdict.passed, verdict.message)
    assert.are.equal(900, verdict.cases_run)
  end)

  it("runs 2500 deterministic valid and malformed mutation inputs", function()
    local Fuzz = tb.Fuzz
    local Outcome = Fuzz.Outcome
    local count = 0
    local function execute(input)
      local edges = {}
      local expected = oracle_request(input)
      local ok, actual = pcall(web.parse_http09_request, input)
      if expected then
        if not ok or actual ~= expected then return Outcome.crash("http-oracle-mismatch", {}), edges end
        edges[#edges + 1] = 1
      else
        if ok or actual.kind ~= "invalid_request" then return Outcome.crash("http-error-kind", {}), edges end
        edges[#edges + 1] = 2
      end
      local html_ok, doc = pcall(web.parse_html_tags_1992, input)
      if html_ok then
        edges[#edges + 1] = 3
        local n = doc:node_count()
        for i = 0, n - 1 do
          local node = doc:node_at(i)
          if node.parent_index ~= -1 then
            local parent = doc:node_at(node.parent_index)
            if not parent or node.first_attribute_index < -1 or node.first_attribute_index + node.attribute_count > doc:attribute_count() then
              return Outcome.crash("arena-invariant", {}), edges
            end
          end
        end
      elseif doc.kind ~= "invalid_unicode" then
        return Outcome.crash("html-error-kind", {}), edges
      end
      count = count + 1
      return Outcome.pass(), edges
    end
    local report = Fuzz.run_outcomes(
      { "GET / HTTP/0.9\r\n", "GET /x\r\n", "", "GET \r\n", "<A HREF=/x>x</A>", "<PLAINTEXT>x" },
      Fuzz.Options.new({ max_iterations = 2500, max_input_len = 256, seed = 340280642, timeout_ms = 5000, instruction_budget = 10000000 }),
      execute
    )
    assert.are.equal(2500, report.iterations)
    assert.are.equal(0, #report.crashes)
    assert.are.equal(2506, count) -- six initial corpus entries plus 2,500 mutations
  end)
end)
end

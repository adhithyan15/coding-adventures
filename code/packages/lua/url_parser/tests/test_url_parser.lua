-- Tests for url-parser
--
-- This test suite covers every aspect of the URL parser: basic parsing,
-- component extraction, case normalization, port handling, authority
-- reconstruction, invalid inputs, percent-encoding/decoding, relative
-- resolution, dot segment removal, roundtrip fidelity, historical URLs,
-- IPv6, and edge cases.
--
-- Uses coding_adventures.test_bootstrap (Harness.Suite, Expect.expect, TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local m = require("coding_adventures.url_parser")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()
local function test(id, fn)
    suite:add(id, function()
        fn()
        return Verdict.pass()
    end)
end

-- ============================================================================
-- Version
-- ============================================================================

test("url-parser/has-version", function()
    expect(m.VERSION).is_not.to_be_nil()
    expect(m.VERSION).to_be("0.1.0")
end)

-- ============================================================================
-- Basic Parsing
-- ============================================================================

test("url-parser/basic-parsing/simple-http-url", function()
    local url, err = m.parse("http://example.com")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
    expect(url.host).to_be("example.com")
    expect(url.path).to_be("/")
    expect(url.query).to_be_nil()
    expect(url.fragment).to_be_nil()
    expect(url.userinfo).to_be_nil()
    expect(url.port).to_be_nil()
end)

test("url-parser/basic-parsing/all-components", function()
    local url, err = m.parse("https://user:pass@example.com:8080/path/to/page?q=1&lang=en#section2")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("https")
    expect(url.userinfo).to_be("user:pass")
    expect(url.host).to_be("example.com")
    expect(url.port).to_be(8080)
    expect(url.path).to_be("/path/to/page")
    expect(url.query).to_be("q=1&lang=en")
    expect(url.fragment).to_be("section2")
end)

test("url-parser/basic-parsing/path-only", function()
    local url, err = m.parse("http://example.com/path/to/resource")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
    expect(url.host).to_be("example.com")
    expect(url.path).to_be("/path/to/resource")
end)

test("url-parser/basic-parsing/query-only", function()
    local url, err = m.parse("http://example.com?search=hello")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
    expect(url.host).to_be("example.com")
    expect(url.query).to_be("search=hello")
end)

test("url-parser/basic-parsing/fragment-only", function()
    local url, err = m.parse("http://example.com#top")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
    expect(url.host).to_be("example.com")
    expect(url.fragment).to_be("top")
end)

test("url-parser/basic-parsing/preserves-raw-input", function()
    local raw = "HTTP://Example.COM/Path"
    local url, err = m.parse(raw)
    expect(err).to_be_nil()
    expect(url.raw).to_be(raw)
end)

-- ============================================================================
-- Component Extraction
-- ============================================================================

test("url-parser/component-extraction/userinfo-special-chars", function()
    local url, err = m.parse("http://admin%40host:p%40ss@example.com/")
    expect(err).to_be_nil()
    expect(url.userinfo).to_be("admin%40host:p%40ss")
    expect(url.host).to_be("example.com")
end)

test("url-parser/component-extraction/empty-path-after-host", function()
    local url, err = m.parse("http://example.com")
    expect(err).to_be_nil()
    expect(url.path).to_be("/")
end)

test("url-parser/component-extraction/multiple-query-params", function()
    local url, err = m.parse("http://example.com/search?q=test&page=2&sort=asc")
    expect(err).to_be_nil()
    expect(url.query).to_be("q=test&page=2&sort=asc")
end)

test("url-parser/component-extraction/fragment-special-chars", function()
    local url, err = m.parse("http://example.com/page#section/2/part-a")
    expect(err).to_be_nil()
    expect(url.fragment).to_be("section/2/part-a")
end)

test("url-parser/component-extraction/query-and-fragment-together", function()
    local url, err = m.parse("http://example.com/path?q=1#frag")
    expect(err).to_be_nil()
    expect(url.query).to_be("q=1")
    expect(url.fragment).to_be("frag")
end)

-- ============================================================================
-- Case Normalization
-- ============================================================================

test("url-parser/case-normalization/lowercases-scheme", function()
    local url, err = m.parse("HTTP://example.com")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
end)

test("url-parser/case-normalization/lowercases-host", function()
    local url, err = m.parse("http://EXAMPLE.COM")
    expect(err).to_be_nil()
    expect(url.host).to_be("example.com")
end)

test("url-parser/case-normalization/preserves-path-case", function()
    local url, err = m.parse("http://example.com/Path/To/Page")
    expect(err).to_be_nil()
    expect(url.path).to_be("/Path/To/Page")
end)

test("url-parser/case-normalization/preserves-query-case", function()
    local url, err = m.parse("http://example.com?Key=Value")
    expect(err).to_be_nil()
    expect(url.query).to_be("Key=Value")
end)

test("url-parser/case-normalization/preserves-fragment-case", function()
    local url, err = m.parse("http://example.com#Section")
    expect(err).to_be_nil()
    expect(url.fragment).to_be("Section")
end)

-- ============================================================================
-- Port Handling
-- ============================================================================

test("url-parser/port-handling/parses-explicit-port", function()
    local url, err = m.parse("http://example.com:9090/path")
    expect(err).to_be_nil()
    expect(url.port).to_be(9090)
end)

test("url-parser/port-handling/effective_port-explicit", function()
    local url = m.parse("http://example.com:9090")
    expect(m.effective_port(url)).to_be(9090)
end)

test("url-parser/port-handling/effective_port-http-default", function()
    local url = m.parse("http://example.com")
    expect(m.effective_port(url)).to_be(80)
end)

test("url-parser/port-handling/effective_port-https-default", function()
    local url = m.parse("https://example.com")
    expect(m.effective_port(url)).to_be(443)
end)

test("url-parser/port-handling/effective_port-ftp-default", function()
    local url = m.parse("ftp://files.example.com")
    expect(m.effective_port(url)).to_be(21)
end)

test("url-parser/port-handling/effective_port-unknown-scheme", function()
    local url = m.parse("custom://example.com")
    expect(m.effective_port(url)).to_be_nil()
end)

-- ============================================================================
-- Authority Reconstruction
-- ============================================================================

test("url-parser/authority/simple", function()
    local url = m.parse("http://example.com")
    expect(m.authority(url)).to_be("example.com")
end)

test("url-parser/authority/with-port", function()
    local url = m.parse("http://example.com:8080")
    expect(m.authority(url)).to_be("example.com:8080")
end)

test("url-parser/authority/with-userinfo", function()
    local url = m.parse("http://user@example.com")
    expect(m.authority(url)).to_be("user@example.com")
end)

test("url-parser/authority/full", function()
    local url = m.parse("http://user:pass@example.com:8080")
    expect(m.authority(url)).to_be("user:pass@example.com:8080")
end)

test("url-parser/authority/no-authority-url", function()
    local url = m.parse("mailto:user@example.com")
    expect(m.authority(url)).to_be("")
end)

-- ============================================================================
-- Invalid Inputs
-- ============================================================================

test("url-parser/invalid-inputs/empty-string", function()
    local url, err = m.parse("")
    expect(url).to_be_nil()
    expect(err).to_be("missing_scheme")
end)

test("url-parser/invalid-inputs/nil-input", function()
    local url, err = m.parse(nil)
    expect(url).to_be_nil()
    expect(err).to_be("missing_scheme")
end)

test("url-parser/invalid-inputs/without-scheme", function()
    local url, _ = m.parse("://example.com")
    expect(url).to_be_nil()
end)

test("url-parser/invalid-inputs/scheme-starting-with-digit", function()
    local url, _ = m.parse("1http://example.com")
    expect(url).to_be_nil()
end)

-- ============================================================================
-- Percent-Encoding
-- ============================================================================

test("url-parser/percent_encode/unreserved-chars", function()
    expect(m.percent_encode("abcABC012")).to_be("abcABC012")
end)

test("url-parser/percent_encode/hyphens-underscores-dots-tildes", function()
    expect(m.percent_encode("-_.~")).to_be("-_.~")
end)

test("url-parser/percent_encode/slashes", function()
    expect(m.percent_encode("/path/to/file")).to_be("/path/to/file")
end)

test("url-parser/percent_encode/spaces", function()
    expect(m.percent_encode("hello world")).to_be("hello%20world")
end)

test("url-parser/percent_encode/special-chars", function()
    expect(m.percent_encode("@#$%")).to_be("%40%23%24%25")
end)

test("url-parser/percent_encode/non-ascii-bytes", function()
    local encoded = m.percent_encode("\xC3\xA9")
    expect(encoded).to_be("%C3%A9")
end)

test("url-parser/percent_encode/empty-string", function()
    expect(m.percent_encode("")).to_be("")
end)

-- ============================================================================
-- Percent-Decoding
-- ============================================================================

test("url-parser/percent_decode/percent-20-to-space", function()
    local result, err = m.percent_decode("hello%20world")
    expect(err).to_be_nil()
    expect(result).to_be("hello world")
end)

test("url-parser/percent_decode/uppercase-hex", function()
    local result, err = m.percent_decode("%41%42%43")
    expect(err).to_be_nil()
    expect(result).to_be("ABC")
end)

test("url-parser/percent_decode/lowercase-hex", function()
    local result, err = m.percent_decode("%61%62%63")
    expect(err).to_be_nil()
    expect(result).to_be("abc")
end)

test("url-parser/percent_decode/unreserved-passthrough", function()
    local result, err = m.percent_decode("hello")
    expect(err).to_be_nil()
    expect(result).to_be("hello")
end)

test("url-parser/percent_decode/rejects-truncated", function()
    local result, err = m.percent_decode("hello%2")
    expect(result).to_be_nil()
    expect(err).to_be("invalid_percent_encoding")
end)

test("url-parser/percent_decode/rejects-invalid-hex", function()
    local result, err = m.percent_decode("hello%GG")
    expect(result).to_be_nil()
    expect(err).to_be("invalid_percent_encoding")
end)

test("url-parser/percent_decode/empty-string", function()
    local result, err = m.percent_decode("")
    expect(err).to_be_nil()
    expect(result).to_be("")
end)

test("url-parser/percent_decode/mixed-encoded-and-plain", function()
    local result, err = m.percent_decode("path%2Fto%2Ffile")
    expect(err).to_be_nil()
    expect(result).to_be("path/to/file")
end)

-- ============================================================================
-- Relative URL Resolution
-- ============================================================================

local RESOLVE_BASE = "http://a.com/b/c/d?q=1#f"

test("url-parser/resolve/empty-reference", function()
    local url, err = m.resolve(RESOLVE_BASE, "")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
    expect(url.host).to_be("a.com")
    expect(url.path).to_be("/b/c/d")
    expect(url.query).to_be("q=1")
    expect(url.fragment).to_be_nil()
end)

test("url-parser/resolve/fragment-only", function()
    local url, err = m.resolve(RESOLVE_BASE, "#new")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
    expect(url.host).to_be("a.com")
    expect(url.path).to_be("/b/c/d")
    expect(url.query).to_be("q=1")
    expect(url.fragment).to_be("new")
end)

test("url-parser/resolve/absolute-url", function()
    local url, err = m.resolve(RESOLVE_BASE, "https://other.com/page")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("https")
    expect(url.host).to_be("other.com")
    expect(url.path).to_be("/page")
end)

test("url-parser/resolve/scheme-relative", function()
    local url, err = m.resolve(RESOLVE_BASE, "//other.com/page")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
    expect(url.host).to_be("other.com")
    expect(url.path).to_be("/page")
end)

test("url-parser/resolve/absolute-path", function()
    local url, err = m.resolve(RESOLVE_BASE, "/new/path")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
    expect(url.host).to_be("a.com")
    expect(url.path).to_be("/new/path")
    expect(url.query).to_be_nil()
end)

test("url-parser/resolve/relative-path", function()
    local url, err = m.resolve(RESOLVE_BASE, "g")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("http")
    expect(url.host).to_be("a.com")
    expect(url.path).to_be("/b/c/g")
end)

test("url-parser/resolve/relative-path-with-query", function()
    local url, err = m.resolve(RESOLVE_BASE, "g?y=2")
    expect(err).to_be_nil()
    expect(url.path).to_be("/b/c/g")
    expect(url.query).to_be("y=2")
end)

test("url-parser/resolve/query-only", function()
    local url, err = m.resolve(RESOLVE_BASE, "?newquery")
    expect(err).to_be_nil()
    expect(url.path).to_be("/b/c/d")
    expect(url.query).to_be("newquery")
end)

test("url-parser/resolve/relative-path-with-fragment", function()
    local url, err = m.resolve(RESOLVE_BASE, "g#s")
    expect(err).to_be_nil()
    expect(url.path).to_be("/b/c/g")
    expect(url.fragment).to_be("s")
end)

-- ============================================================================
-- Dot Segment Removal
-- ============================================================================

local DOT_BASE = "http://a.com/b/c/d"

test("url-parser/dot-segments/dot-slash-g", function()
    local url = m.resolve(DOT_BASE, "./g")
    expect(url.path).to_be("/b/c/g")
end)

test("url-parser/dot-segments/dot-dot-slash-g", function()
    local url = m.resolve(DOT_BASE, "../g")
    expect(url.path).to_be("/b/g")
end)

test("url-parser/dot-segments/two-levels-up-g", function()
    local url = m.resolve(DOT_BASE, "../../g")
    expect(url.path).to_be("/g")
end)

test("url-parser/dot-segments/above-root-g", function()
    local url = m.resolve(DOT_BASE, "../../../g")
    expect(url.path).to_be("/g")
end)

test("url-parser/dot-segments/nested-dots", function()
    local url = m.resolve(DOT_BASE, "/a/b/c/./../../g")
    expect(url.path).to_be("/a/g")
end)

test("url-parser/dot-segments/single-dot", function()
    local url = m.resolve(DOT_BASE, ".")
    expect(url.path).to_be("/b/c/")
end)

test("url-parser/dot-segments/double-dot", function()
    local url = m.resolve(DOT_BASE, "..")
    expect(url.path).to_be("/b/")
end)

-- ============================================================================
-- Roundtrip (parse -> to_url_string)
-- ============================================================================

test("url-parser/roundtrip/simple", function()
    local url = m.parse("http://example.com/path")
    expect(m.to_url_string(url)).to_be("http://example.com/path")
end)

test("url-parser/roundtrip/all-components", function()
    local url = m.parse("https://user:pass@example.com:8080/path?q=1#frag")
    expect(m.to_url_string(url)).to_be("https://user:pass@example.com:8080/path?q=1#frag")
end)

test("url-parser/roundtrip/query-only", function()
    local url = m.parse("http://example.com?key=value")
    expect(m.to_url_string(url)).to_be("http://example.com/?key=value")
end)

test("url-parser/roundtrip/mailto", function()
    local url = m.parse("mailto:user@example.com")
    expect(m.to_url_string(url)).to_be("mailto:user@example.com")
end)

test("url-parser/roundtrip/ftp", function()
    local url = m.parse("ftp://files.example.com/pub/readme.txt")
    expect(m.to_url_string(url)).to_be("ftp://files.example.com/pub/readme.txt")
end)

-- ============================================================================
-- Historical / Scheme-Path URLs
-- ============================================================================

test("url-parser/historical/mailto", function()
    local url, err = m.parse("mailto:user@example.com")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("mailto")
    expect(url.path).to_be("user@example.com")
    expect(url.host).to_be_nil()
end)

test("url-parser/historical/tel", function()
    local url, err = m.parse("tel:+1-555-0100")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("tel")
    expect(url.path).to_be("+1-555-0100")
end)

test("url-parser/historical/urn", function()
    local url, err = m.parse("urn:isbn:0451450523")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("urn")
    expect(url.path).to_be("isbn:0451450523")
end)

test("url-parser/historical/data", function()
    local url, err = m.parse("data:text/plain;base64,SGVsbG8=")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("data")
    expect(url.path).to_be("text/plain;base64,SGVsbG8=")
end)

test("url-parser/historical/mailto-with-query", function()
    local url, err = m.parse("mailto:user@example.com?subject=Hello")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("mailto")
    expect(url.path).to_be("user@example.com")
    expect(url.query).to_be("subject=Hello")
end)

-- ============================================================================
-- IPv6
-- ============================================================================

test("url-parser/ipv6/localhost", function()
    local url, err = m.parse("http://[::1]/path")
    expect(err).to_be_nil()
    expect(url.host).to_be("[::1]")
    expect(url.path).to_be("/path")
end)

test("url-parser/ipv6/with-port", function()
    local url, err = m.parse("http://[::1]:8080/path")
    expect(err).to_be_nil()
    expect(url.host).to_be("[::1]")
    expect(url.port).to_be(8080)
    expect(url.path).to_be("/path")
end)

test("url-parser/ipv6/full-address", function()
    local url, err = m.parse("http://[2001:db8::1]/")
    expect(err).to_be_nil()
    expect(url.host).to_be("[2001:db8::1]")
end)

test("url-parser/ipv6/with-userinfo", function()
    local url, err = m.parse("http://user@[::1]:3000/")
    expect(err).to_be_nil()
    expect(url.userinfo).to_be("user")
    expect(url.host).to_be("[::1]")
    expect(url.port).to_be(3000)
end)

-- ============================================================================
-- Edge Cases
-- ============================================================================

test("url-parser/edge-cases/empty-query", function()
    local url, err = m.parse("http://example.com/path?")
    expect(err).to_be_nil()
    expect(url.query).to_be("")
end)

test("url-parser/edge-cases/empty-fragment", function()
    local url, err = m.parse("http://example.com/path#")
    expect(err).to_be_nil()
    expect(url.fragment).to_be("")
end)

test("url-parser/edge-cases/port-without-path", function()
    local url, err = m.parse("http://example.com:3000")
    expect(err).to_be_nil()
    expect(url.host).to_be("example.com")
    expect(url.port).to_be(3000)
    expect(url.path).to_be("/")
end)

test("url-parser/edge-cases/deeply-nested-path", function()
    local url, err = m.parse("http://example.com/a/b/c/d/e/f/g")
    expect(err).to_be_nil()
    expect(url.path).to_be("/a/b/c/d/e/f/g")
end)

test("url-parser/edge-cases/scheme-with-plus-and-dot", function()
    local url, err = m.parse("svn+ssh://example.com/repo")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("svn+ssh")
end)

test("url-parser/edge-cases/scheme-with-hyphen", function()
    local url, err = m.parse("coap-tcp://example.com/path")
    expect(err).to_be_nil()
    expect(url.scheme).to_be("coap-tcp")
end)

test("url-parser/edge-cases/scheme-and-host-only", function()
    local url, err = m.parse("http://localhost")
    expect(err).to_be_nil()
    expect(url.host).to_be("localhost")
    expect(url.path).to_be("/")
end)

test("url-parser/edge-cases/trailing-slash", function()
    local url, err = m.parse("http://example.com/")
    expect(err).to_be_nil()
    expect(url.path).to_be("/")
end)

test("url-parser/edge-cases/numeric-ipv4-host", function()
    local url, err = m.parse("http://127.0.0.1:8080/path")
    expect(err).to_be_nil()
    expect(url.host).to_be("127.0.0.1")
    expect(url.port).to_be(8080)
end)

test("url-parser/edge-cases/query-with-encoded-hash", function()
    local url, err = m.parse("http://example.com/path?q=a%23b#frag")
    expect(err).to_be_nil()
    expect(url.query).to_be("q=a%23b")
    expect(url.fragment).to_be("frag")
end)

test("url-parser/edge-cases/to_url_string-no-host", function()
    local url = m.parse("mailto:test@example.com")
    local s = m.to_url_string(url)
    expect(s).to_be("mailto:test@example.com")
end)

test("url-parser/edge-cases/percent-encode-decode-roundtrip", function()
    local original = "hello world@test#value"
    local encoded = m.percent_encode(original)
    local decoded, err = m.percent_decode(encoded)
    expect(err).to_be_nil()
    expect(decoded).to_be(original)
end)

os.exit(Harness.run_main(suite), true)

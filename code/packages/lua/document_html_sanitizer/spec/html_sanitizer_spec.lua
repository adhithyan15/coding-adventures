-- spec/html_sanitizer_spec.lua
-- ==============================
--
-- Test suite for coding_adventures.document_html_sanitizer using
-- coding_adventures.test_bootstrap.
--
-- Covers:
--   * Script element removal (with and without attributes)
--   * Event handler attribute removal (onclick, onload, etc.)
--   * URL sanitization in href and src attributes
--   * CSS expression injection prevention
--   * HTML comment stripping
--   * srcdoc and formaction attribute removal
--   * HTML_PASSTHROUGH passes everything through
--   * HTML_RELAXED drops fewer elements than HTML_STRICT
--   * XSS bypass vectors (uppercase, null bytes, zero-width chars)
--   * URL scheme allowlist enforcement

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local S = require("coding_adventures.document_html_sanitizer")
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

-- ─── Passthrough ──────────────────────────────────────────────────────────────

test("passthrough/script-tags-unchanged", function()
  local html = "<script>alert(1)</script>"
  expect(S.sanitize_html(html, S.HTML_PASSTHROUGH)).to_be(html)
end)

test("passthrough/event-handlers-unchanged", function()
  local html = '<img src="x.png" onload="alert(1)">'
  expect(S.sanitize_html(html, S.HTML_PASSTHROUGH)).to_be(html)
end)

test("passthrough/javascript-href-unchanged", function()
  local html = '<a href="javascript:alert(1)">click</a>'
  expect(S.sanitize_html(html, S.HTML_PASSTHROUGH)).to_be(html)
end)

test("passthrough/comments-unchanged", function()
  local html = "<!-- secret -->hello"
  expect(S.sanitize_html(html, S.HTML_PASSTHROUGH)).to_be(html)
end)

test("passthrough/empty-string", function()
  expect(S.sanitize_html("", S.HTML_PASSTHROUGH)).to_be("")
end)

test("passthrough/nil-input", function()
  expect(S.sanitize_html(nil, S.HTML_PASSTHROUGH)).to_be("")
end)

-- ─── Script element removal ───────────────────────────────────────────────────

test("strict/removes-script-element", function()
  local result = S.sanitize_html(
    "<p>Safe</p><script>alert(1)</script>",
    S.HTML_STRICT
  )
  expect(result:find("<script")).to_be_falsy()
  expect(result:find("alert(1)")).to_be_falsy()
  expect(result:find("<p>Safe</p>")).to_be_truthy()
end)

test("strict/removes-script-with-src", function()
  local result = S.sanitize_html(
    '<p>ok</p><script src="https://evil.com/xss.js"></script>',
    S.HTML_STRICT
  )
  expect(result:find("evil.com")).to_be_falsy()
end)

test("strict/removes-uppercase-script", function()
  -- Our sanitizer lower-cases the tag name when matching
  local result = S.sanitize_html(
    "<SCRIPT>alert(1)</SCRIPT>",
    S.HTML_STRICT
  )
  expect(result:lower():find("script")).to_be_falsy()
  expect(result:find("alert")).to_be_falsy()
end)

test("strict/removes-style-element", function()
  local result = S.sanitize_html(
    "<style>body{color:red}</style><p>text</p>",
    S.HTML_STRICT
  )
  expect(result:find("<style")).to_be_falsy()
  expect(result:find("body{color:red}")).to_be_falsy()
end)

test("strict/removes-iframe-element", function()
  local result = S.sanitize_html(
    '<iframe src="https://evil.com"></iframe><p>safe</p>',
    S.HTML_STRICT
  )
  expect(result:find("iframe")).to_be_falsy()
  expect(result:find("evil.com")).to_be_falsy()
end)

test("strict/removes-form-element", function()
  local result = S.sanitize_html(
    "<form><input type='hidden'></form><p>ok</p>",
    S.HTML_STRICT
  )
  expect(result:find("form")).to_be_falsy()
end)

test("strict/removes-meta-tag", function()
  local result = S.sanitize_html(
    '<meta http-equiv="refresh" content="0;url=https://evil.com"><p>ok</p>',
    S.HTML_STRICT
  )
  expect(result:find("meta")).to_be_falsy()
  expect(result:find("evil.com")).to_be_falsy()
end)

-- ─── Event handler removal ────────────────────────────────────────────────────

test("events/removes-onload-from-img", function()
  local result = S.sanitize_html(
    '<img src="x.png" onload="alert(1)">',
    S.HTML_STRICT
  )
  expect(result:find("onload")).to_be_falsy()
  expect(result:find("alert")).to_be_falsy()
  -- src attribute should remain
  expect(result:find('src="x.png"') or result:find("src=x.png")).to_be_truthy()
end)

test("events/removes-onclick-from-a", function()
  local result = S.sanitize_html(
    '<a onclick="alert(1)">click</a>',
    S.HTML_STRICT
  )
  expect(result:find("onclick")).to_be_falsy()
end)

test("events/removes-onfocus-from-div", function()
  local result = S.sanitize_html(
    '<div onfocus="alert(1)" tabindex="0">text</div>',
    S.HTML_STRICT
  )
  expect(result:find("onfocus")).to_be_falsy()
end)

test("events/removes-onload-from-svg", function()
  local result = S.sanitize_html(
    '<svg onload="alert(1)"></svg>',
    S.HTML_STRICT
  )
  expect(result:find("onload")).to_be_falsy()
end)

test("events/removes-onerror-from-img", function()
  local result = S.sanitize_html(
    '<img src="x" onerror="alert(1)">',
    S.HTML_STRICT
  )
  expect(result:find("onerror")).to_be_falsy()
end)

-- ─── srcdoc and formaction removal ────────────────────────────────────────────

test("attrs/removes-srcdoc", function()
  local result = S.sanitize_html(
    '<iframe srcdoc="<script>alert(1)</script>"></iframe>',
    S.HTML_STRICT
  )
  -- iframe itself is dropped by HTML_STRICT
  expect(result:find("srcdoc")).to_be_falsy()
end)

test("attrs/removes-formaction-from-input", function()
  -- Use HTML_RELAXED so input isn't dropped (it would be by STRICT)
  -- HTML_RELAXED still drops on* and srcdoc/formaction
  local result = S.sanitize_html(
    '<input type="submit" formaction="https://evil.com">',
    S.HTML_RELAXED
  )
  expect(result:find("formaction")).to_be_falsy()
end)

-- ─── URL sanitization in href ──────────────────────────────────────────────

test("href/blanks-javascript", function()
  local result = S.sanitize_html(
    '<a href="javascript:alert(1)">click</a>',
    S.HTML_STRICT
  )
  expect(result:find("javascript")).to_be_falsy()
end)

test("href/keeps-https", function()
  local result = S.sanitize_html(
    '<a href="https://example.com">link</a>',
    S.HTML_STRICT
  )
  expect(result:find("https://example.com")).to_be_truthy()
end)

test("href/keeps-relative", function()
  local result = S.sanitize_html(
    '<a href="/about">about</a>',
    S.HTML_STRICT
  )
  expect(result:find("/about")).to_be_truthy()
end)

test("href/blanks-vbscript", function()
  local result = S.sanitize_html(
    '<a href="vbscript:MsgBox(1)">click</a>',
    S.HTML_STRICT
  )
  expect(result:find("vbscript")).to_be_falsy()
end)

test("href/blanks-data", function()
  -- Use a data: URL without angle brackets to avoid the tag pattern
  -- greedily stopping at the first > inside the attribute value.
  local result = S.sanitize_html(
    '<a href="data:text/plain,hello">click</a>',
    S.HTML_STRICT
  )
  expect(result:find("data:")).to_be_falsy()
end)

-- ─── URL sanitization in src ───────────────────────────────────────────────

test("src/blanks-javascript-in-img", function()
  local result = S.sanitize_html(
    '<img src="javascript:alert(1)" alt="x">',
    S.HTML_STRICT
  )
  expect(result:find("javascript")).to_be_falsy()
end)

test("src/keeps-https-in-img", function()
  local result = S.sanitize_html(
    '<img src="https://example.com/img.png" alt="img">',
    S.HTML_STRICT
  )
  expect(result:find("https://example.com/img.png")).to_be_truthy()
end)

-- ─── Control character URL bypass vectors ─────────────────────────────────────

test("bypass/null-byte-javascript", function()
  local url = "java\000script:alert(1)"
  local html = '<a href="' .. url .. '">click</a>'
  local result = S.sanitize_html(html, S.HTML_STRICT)
  expect(result:find("javascript")).to_be_falsy()
end)

test("bypass/carriage-return-javascript", function()
  local html = '<a href="java\rscript:alert(1)">click</a>'
  local result = S.sanitize_html(html, S.HTML_STRICT)
  -- After stripping the CR, becomes javascript: which is blocked
  expect(result:find("script:")).to_be_falsy()
end)

test("bypass/zero-width-space-javascript", function()
  local url = "\226\128\139javascript:alert(1)"
  local html = '<a href="' .. url .. '">click</a>'
  local result = S.sanitize_html(html, S.HTML_STRICT)
  expect(result:find("javascript")).to_be_falsy()
end)

-- ─── CSS expression injection ──────────────────────────────────────────────

test("css/strips-expression-style", function()
  local result = S.sanitize_html(
    '<p style="width:expression(alert(1))">x</p>',
    S.HTML_STRICT
  )
  expect(result:find("expression")).to_be_falsy()
  expect(result:find("style=")).to_be_falsy()
end)

test("css/strips-javascript-url-style", function()
  local result = S.sanitize_html(
    '<p style="background:url(javascript:alert(1))">x</p>',
    S.HTML_STRICT
  )
  expect(result:find("style=")).to_be_falsy()
end)

test("css/keeps-safe-http-url-style", function()
  local result = S.sanitize_html(
    '<p style="background:url(http://example.com/bg.png)">x</p>',
    S.HTML_STRICT
  )
  expect(result:find("style=")).to_be_truthy()
end)

test("css/keeps-safe-style", function()
  local result = S.sanitize_html(
    '<p style="color:red;font-size:12px">x</p>',
    S.HTML_STRICT
  )
  expect(result:find("style=")).to_be_truthy()
end)

-- ─── Comment stripping ─────────────────────────────────────────────────────

test("comments/removes-when-drop-comments-true", function()
  local result = S.sanitize_html(
    "<!-- comment --><p>ok</p>",
    S.HTML_STRICT
  )
  expect(result:find("<!%-%-")).to_be_falsy()
  expect(result:find("<p>ok</p>")).to_be_truthy()
end)

test("comments/removes-conditional-comment-with-script", function()
  local result = S.sanitize_html(
    "<!--[if IE]><script>alert(1)</script><![endif]--><p>ok</p>",
    S.HTML_STRICT
  )
  expect(result:find("alert")).to_be_falsy()
end)

test("comments/keeps-when-drop-comments-false", function()
  local result = S.sanitize_html(
    "<!-- keep me --><p>ok</p>",
    S.HTML_RELAXED
  )
  expect(result:find("<!%-%-")).to_be_truthy()
end)

test("comments/removes-embedded-img-onerror-xss", function()
  local result = S.sanitize_html(
    '<!--<img src=x onerror=alert(1)>--><p>ok</p>',
    S.HTML_STRICT
  )
  expect(result:find("alert")).to_be_falsy()
  expect(result:find("<!%-%-")).to_be_falsy()
end)

-- ─── HTML_RELAXED preset ───────────────────────────────────────────────────

test("relaxed/drops-script-keeps-style", function()
  local result = S.sanitize_html(
    "<style>.x{color:red}</style><p>ok</p>",
    S.HTML_RELAXED
  )
  -- style is NOT in RELAXED drop_elements
  expect(result:find("<style>")).to_be_truthy()
end)

test("relaxed/drops-script-element", function()
  local result = S.sanitize_html(
    "<script>alert(1)</script><p>ok</p>",
    S.HTML_RELAXED
  )
  expect(result:find("alert")).to_be_falsy()
end)

test("relaxed/allows-ftp-urls", function()
  local result = S.sanitize_html(
    '<a href="ftp://files.example.com">files</a>',
    S.HTML_RELAXED
  )
  expect(result:find("ftp://files.example.com")).to_be_truthy()
end)

test("relaxed/strips-event-handlers", function()
  local result = S.sanitize_html(
    '<div onclick="alert(1)">click</div>',
    S.HTML_RELAXED
  )
  expect(result:find("onclick")).to_be_falsy()
end)

test("relaxed/keeps-comments", function()
  local result = S.sanitize_html(
    "<!-- comment --><p>ok</p>",
    S.HTML_RELAXED
  )
  expect(result:find("<!%-%-")).to_be_truthy()
end)

-- ─── HTML_STRICT full pipeline ─────────────────────────────────────────────

test("pipeline/sanitizes-mixed-dangerous-html", function()
  local dirty = table.concat({
    "<p>Hello</p>",
    "<script>alert(1)</script>",
    '<img src="ok.png" onerror="alert(2)">',
    '<a href="javascript:alert(3)">click</a>',
    "<!-- comment -->",
    '<p style="width:expression(alert(4))">styled</p>',
  })
  local result = S.sanitize_html(dirty, S.HTML_STRICT)
  expect(result:find("alert")).to_be_falsy()
  expect(result:find("script")).to_be_falsy()
  expect(result:find("onerror")).to_be_falsy()
  expect(result:find("javascript")).to_be_falsy()
  expect(result:find("<!%-%-")).to_be_falsy()
  expect(result:find("expression")).to_be_falsy()
  expect(result:find("<p>Hello</p>")).to_be_truthy()
end)

test("pipeline/preserves-safe-content", function()
  local clean = table.concat({
    "<h1>Title</h1>",
    "<p>A <strong>bold</strong> statement.</p>",
    '<a href="https://example.com">link</a>',
    '<img src="https://example.com/img.png" alt="pic">',
    "<ul><li>item 1</li><li>item 2</li></ul>",
    "<blockquote><p>quoted</p></blockquote>",
  })
  local result = S.sanitize_html(clean, S.HTML_STRICT)
  expect(result:find("<h1>Title</h1>")).to_be_truthy()
  expect(result:find("<strong>bold</strong>")).to_be_truthy()
  expect(result:find("https://example.com")).to_be_truthy()
  expect(result:find("https://example.com/img.png")).to_be_truthy()
end)

-- ─── URL utility functions ─────────────────────────────────────────────────

test("url-utils/strip-null-byte", function()
  expect(S.strip_control_chars("java\000script:alert(1)")).to_be("javascript:alert(1)")
end)

test("url-utils/strip-carriage-return", function()
  expect(S.strip_control_chars("java\rscript:alert(1)")).to_be("javascript:alert(1)")
end)

test("url-utils/strip-zero-width-space", function()
  expect(S.strip_control_chars("\226\128\139javascript:alert(1)")).to_be("javascript:alert(1)")
end)

test("url-utils/extract-https", function()
  expect(S.extract_scheme("https://example.com")).to_be("https")
end)

test("url-utils/extract-nil-for-relative", function()
  expect(S.extract_scheme("/relative")).to_be_nil()
end)

test("url-utils/extract-lowercases-scheme", function()
  expect(S.extract_scheme("JAVASCRIPT:alert(1)")).to_be("javascript")
end)

test("url-utils/blocks-javascript-scheme", function()
  expect(S.is_scheme_allowed("javascript:alert(1)", { "http", "https" })).to_be(false)
end)

test("url-utils/allows-https-scheme", function()
  expect(S.is_scheme_allowed("https://ok.com", { "http", "https" })).to_be(true)
end)

test("url-utils/allows-relative-url", function()
  expect(S.is_scheme_allowed("/relative", { "https" })).to_be(true)
end)

os.exit(Harness.run_main(suite), true)

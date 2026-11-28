# coding-adventures-historical-web (Lua)

A dependency-free Lua 5.4.7 implementation of CERN's 1991 HTTP/0.9 wire
profile and the W3C archive's November 1992 HTML Tags vocabulary. The module
is `coding_adventures.historical_web`.

The shared profile is specified in [HWEB00](../../../specs/HWEB00-historical-web.md);
the Lua contract, strict UTF-8 boundary, diagnostics, and flat arena are in
[HWEB15](../../../specs/HWEB15-historical-web-lua.md). This package has no
network or filesystem behavior and does not resolve URLs, render documents,
or implement current browser recovery.

## Install and use

```sh
luarocks install coding-adventures-historical-web
```

```lua
local web = require("coding_adventures.historical_web")

local request = web.encode_http09_request("/index.html")
assert(request == "GET /index.html\r\n")
local address = web.parse_http09_request(request)
local body = web.decode_http09_response("Hello\r\n")

local doc = web.parse_html_tags_1992("<UL><LI>One<LI>Two</UL>")
for i = 0, doc:node_count() - 1 do
  local node = doc:node_at(i)
  print(node.kind, node.tag or node.text or "")
end
```

HTTP strings are validated as bytes: addresses require printable ASCII and
responses preserve ASCII bytes including line endings. HTML strings must be
well-formed scalar UTF-8. Errors are typed Lua tables with `kind`, `offset`,
and `message`; offsets are zero-based byte positions, or `nil` where no input
byte applies.

The document exposes zero-based node and attribute indexes through
`node_at`, `attribute_at`, `nodes`, and `attributes`. Every returned record is
a detached copy. The parser keeps a flat private arena, coalesces adjacent text,
normalizes CRLF to LF, and uses indexed scope closures for omitted list,
glossary, and heading ends. Only `&lt;`, `&gt;`, and `&amp;` decode, once, in
ordinary text and recognized anchor values.

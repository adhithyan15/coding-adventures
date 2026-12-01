# Historical Web (Elixir)

An educational implementation of the CERN HTTP/0.9 request and response byte
rules and the archived November 1992 HTML Tags vocabulary from HWEB00. This
package keeps HTTP byte validation separate from strict UTF-8 HTML parsing and
returns a flat, detached tree arena for inspection.

## Use

```elixir
alias CodingAdventures.HistoricalWeb

request = HistoricalWeb.encode_http09_request("/index.html")
address = HistoricalWeb.parse_http09_request(request)
document = HistoricalWeb.parse_html_tags_1992("<A HREF='/home'>Home</A>")
root = HistoricalWeb.node_at(document, HistoricalWeb.first_root(document))
```

The parser recognizes the 1992 containers, empty markers, implied list and
heading ends, comments, raw text, and the archived three named entities. Errors
are raised as `%CodingAdventures.HistoricalWeb.Error{}` and include a zero-based
byte offset where applicable. The tree API is documented in
[HWEB16](../../../specs/HWEB16-historical-web-elixir.md); shared semantics and
historical sources are in [HWEB00](../../../specs/HWEB00-historical-web.md).

This package does not implement modern HTML parsing, rendering, URL resolution,
DTD processing, network access, or filesystem access.

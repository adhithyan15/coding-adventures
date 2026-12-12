# CodingAdventures::HistoricalWeb

An in-memory Perl implementation of CERN's 1991 HTTP/0.9 codec and the
archived November 1992 HTML Tags vocabulary. It parses profile data without
rendering, resolving URLs, or performing I/O.

## Why these profiles

HTTP/0.9 has a request line with no version or headers. HTML Tags 1992 is an
SGML-era vocabulary with implied ends, ASCII case-insensitive names, and
literal-text elements. These rules provide a small historical point of
comparison with the repository's XML parser, which requires explicit and
case-sensitive matching, and with current WHATWG-oriented HTML builders,
which model a much larger living standard.

The 1992 archive is not the later HTML 2.0 specification. See the shared
[HWEB00 profile](../../../specs/HWEB00-historical-web.md) and the Perl
[HWEB14 contract](../../../specs/HWEB14-historical-web-perl.md).

## Use

```perl
use CodingAdventures::HistoricalWeb qw(
    encode_http09_request
    parse_http09_request
    decode_http09_response
    parse_html_tags_1992
);

my $wire = encode_http09_request('/index.html');
my $address = parse_http09_request($wire);
my $body = decode_http09_response("Hello\n");
my $document = parse_html_tags_1992('<TITLE>Notes</TITLE><P>Hello');
my $nodes = $document->nodes;
```

HTTP calls use Perl scalars as byte strings. Their inputs are copied and
losslessly downgraded to one-byte values before octet validation; ASCII is
accepted whether or not Perl set the UTF-8 flag. The HTML parser uses Perl
character semantics and rejects surrogate and out-of-range values. Its
opaque flat arena exposes integer links and detached record copies, so deeply
nested input does not create recursively owned Perl objects.

Only `&lt;`, `&gt;`, and `&amp;` decode, once, in normal text and anchor values.
Malformed `<` stays text, unknown well-formed tags are skipped, and `xmp`,
`listing`, and `plaintext` preserve literal content under the HWEB00 rules.
The parser does not implement a browser's modern recovery behavior.

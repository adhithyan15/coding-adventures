# Historical Web (Go)

Dependency-free Go port of the 1991 CERN HTTP/0.9 and November 1992 HTML Tags
profiles, plus text-only HTML 2.0 `P`/`H1` and `UL`/`OL` slices from November
1995. It is an in-memory library with no network or filesystem behavior.

```go
request, _ := historicalweb.EncodeHTTP09Request("/index.html")
address, _ := historicalweb.ParseHTTP09Request(request)
body, _ := historicalweb.DecodeHTTP09Response([]byte("<TITLE>Early Web</TITLE>"))
tree, _ := historicalweb.ParseHTMLTags1992(body)
paragraphs, _ := historicalweb.ParseHTML2Paragraphs1995("<P>Early Web<P>history")
_, _, _, _ = request, address, tree, paragraphs
```

`Element.Attributes` uses `*string` so a recognized valueless attribute is
represented by a nil value. The parser uses manual scanning and indexed stack
scope handling, preserving HWEB00's early omission and raw-text behavior.
`ParseHTML2Paragraphs1995` is a separate profile: it returns text-bearing `p`
and `h1` elements, closes paragraphs implicitly, and requires explicit H1
closure. `HTML2ParagraphsError` reports the error kind and original source byte
offset; failures return no partial tree.

`ParseHTML2Lists1995` implements HWEB27's strict, text-only `UL`/`OL` subset.
It requires one root list with a matching explicit end tag and at least one
`LI`. An item end tag may be explicit or omitted before the next item or root
end. The result is one `Element` root with text-only `li` children. It shares
the tree types used by HWEB00 and the existing HWEB06 paragraph profile.

Go strings are scanned as bytes without UTF-8 validation. Item text preserves
all unchanged bytes, including malformed UTF-8. For valid UTF-8 sources,
HWEB27 produces the same tree semantics as the Python HWEB26 profile and
replays its shared [HWEB26 list vectors](../../../specs/fixtures/historical-web-html2-lists-v1/vectors.json).
Unlike Python character indexes, HWEB27 diagnostics use zero-based byte
offsets into the original Go string. CRLF normalization does not change those
coordinates. EOF diagnostics point to `len(source)`.

On failure, `ParseHTML2Lists1995` returns a nil node slice and a non-nil
`*HTML2ListsError`. Its `Kind` is one of `HTML2ListsUnsupportedMarkup`,
`HTML2ListsTextOutsideList`, `HTML2ListsTextOutsideItem`,
`HTML2ListsItemOutsideList`, `HTML2ListsUnmatchedItemEnd`,
`HTML2ListsNestedList`, `HTML2ListsMismatchedListEnd`,
`HTML2ListsUnmatchedListEnd`, `HTML2ListsEmptyList`,
`HTML2ListsMultipleRoots`, or `HTML2ListsUnclosedList`. The `Offset` identifies
the offending tag's `<`, the first invalid text byte, or EOF as defined in
[HWEB27](../../../specs/HWEB27-html2-lists-go.md).

The contracts are [HWEB02](../../../specs/HWEB02-historical-web-go.md),
[HWEB22](../../../specs/HWEB22-html2-paragraphs-go.md), and
[HWEB27](../../../specs/HWEB27-html2-lists-go.md), with shared profile
definitions in [HWEB00](../../../specs/HWEB00-historical-web.md),
[HWEB06](../../../specs/HWEB06-html2-paragraph-slice.md), and the Python
reference [HWEB26](../../../specs/HWEB26-html2-lists-1995.md).
Run `BUILD` (or its commands in `BUILD_windows`) with Go 1.26.

## Runnable list example

Save the following as `/tmp/hweb27-example.go` and run it from this package
directory with `GOTOOLCHAIN=local go run /tmp/hweb27-example.go`:

```go
package main

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

func main() {
	source := "<UL><LI>One<LI>Two</UL>"
	items, err := historicalweb.ParseHTML2Lists1995(source)
	if err != nil {
		panic(err)
	}
	legacy, err := historicalweb.ParseHTMLTags1992(source)
	if err != nil || !reflect.DeepEqual(items, legacy) {
		panic("HWEB27 unordered-list tree should match the supported HWEB00 tree")
	}
	list := items[0].(historicalweb.Element)
	fmt.Printf("%s: %q, %q (same as HWEB00)\n", list.Tag,
		list.Children[0].(historicalweb.Element).Children[0].(historicalweb.TextNode).Text,
		list.Children[1].(historicalweb.Element).Children[0].(historicalweb.TextNode).Text)

	// A Go string can carry arbitrary bytes. HWEB27 preserves them in item text.
	raw := []byte{0xff}
	byteTree, err := historicalweb.ParseHTML2Lists1995("<UL><LI>" + string(raw) + "</UL>")
	if err != nil {
		panic(err)
	}
	byteList := byteTree[0].(historicalweb.Element)
	byteItem := byteList.Children[0].(historicalweb.Element)
	text := byteItem.Children[0].(historicalweb.TextNode).Text
	if !bytes.Equal([]byte(text), raw) {
		panic("item text bytes changed")
	}
	fmt.Printf("preserved item bytes: %x\n", []byte(text))

	// The unsupported tag starts after an 8-byte prefix and 2-byte UTF-8 é.
	_, err = historicalweb.ParseHTML2Lists1995("<UL><LI>é</BOG></UL>")
	var diagnostic *historicalweb.HTML2ListsError
	if !errors.As(err, &diagnostic) ||
		diagnostic.Kind != historicalweb.HTML2ListsUnsupportedMarkup || diagnostic.Offset != 10 {
		panic("expected an unsupported-markup error at original byte offset 10")
	}
	fmt.Printf("%s at byte %d\n", diagnostic.Kind, diagnostic.Offset)
}
```

Expected output:

```text
ul: "One", "Two" (same as HWEB00)
preserved item bytes: ff
unsupported markup at byte 10
```

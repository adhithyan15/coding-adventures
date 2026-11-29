package historicalweb_test

import (
	"bytes"
	"encoding/json"
	"encoding/xml"
	"errors"
	"io"
	"math/rand"
	"reflect"
	"strings"
	"testing"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

type html2Fixture struct {
	Format               string            `json:"format"`
	Profile              string            `json:"profile"`
	Positive             []html2Positive   `json:"positive"`
	Negative             []html2Negative   `json:"negative"`
	XMLComparison        []html2XML        `json:"xml_comparison"`
	HistoricalComparison []html2Historical `json:"historical_comparison"`
}

type html2Positive struct {
	ID     string            `json:"id"`
	Source string            `json:"source"`
	Tree   []json.RawMessage `json:"tree"`
}

type html2Negative struct {
	ID     string `json:"id"`
	Source string `json:"source"`
	Error  string `json:"error"`
}

type html2XML struct {
	ID            string `json:"id"`
	Source        string `json:"source"`
	XMLWellFormed bool   `json:"xml_well_formed"`
	HTML2Vector   string `json:"html2_vector"`
}

type html2Historical struct {
	ID               string            `json:"id"`
	Source           string            `json:"source"`
	HTML2Tree        []json.RawMessage `json:"html2_tree"`
	HTMLTags1992Tree []json.RawMessage `json:"html_tags_1992_tree"`
}

func loadHTML2Fixture(t *testing.T) html2Fixture {
	t.Helper()
	var fixture html2Fixture
	readFixtureJSON(t, "../../../specs/fixtures/historical-web-html2-paragraphs-v1/vectors.json", &fixture)
	return fixture
}

type html2ModelError struct {
	kind   historicalweb.HTML2ParagraphsErrorKind
	offset int
}

type html2ModelBlock struct {
	tag      string
	children []string
}

type html2Mode uint8

const (
	html2Outside html2Mode = iota
	html2InParagraph
	html2InHeading
)

type html2Event uint8

const (
	html2OpenP html2Event = iota
	html2CloseP
	html2OpenH1
	html2CloseH1
)

// html2ModelTransition is a small independent state table, separate from the
// production scanner and transition implementation.
func html2ModelTransition(mode html2Mode, event html2Event) (html2Mode, historicalweb.HTML2ParagraphsErrorKind, bool) {
	switch mode {
	case html2Outside:
		switch event {
		case html2OpenP:
			return html2InParagraph, "", true
		case html2OpenH1:
			return html2InHeading, "", true
		case html2CloseP, html2CloseH1:
			return mode, historicalweb.HTML2UnmatchedEndTag, false
		}
	case html2InParagraph:
		switch event {
		case html2OpenP:
			return html2InParagraph, "", true
		case html2OpenH1:
			return html2InHeading, "", true
		case html2CloseP:
			return html2Outside, "", true
		case html2CloseH1:
			return mode, historicalweb.HTML2UnmatchedEndTag, false
		}
	case html2InHeading:
		switch event {
		case html2OpenP:
			return mode, historicalweb.HTML2ParagraphInsideHeading, false
		case html2OpenH1:
			return mode, historicalweb.HTML2NestedHeading, false
		case html2CloseP:
			return mode, historicalweb.HTML2UnmatchedEndTag, false
		case html2CloseH1:
			return html2Outside, "", true
		}
	}
	return mode, historicalweb.HTML2UnsupportedMarkup, false
}

func appendHTML2ModelText(block *html2ModelBlock, text string) {
	if text == "" {
		return
	}
	if len(block.children) > 0 {
		block.children[len(block.children)-1] += text
	} else {
		block.children = append(block.children, text)
	}
}

func html2Canonical(blocks []html2ModelBlock) []any {
	out := make([]any, len(blocks))
	for i, block := range blocks {
		children := make([]any, len(block.children))
		for j, text := range block.children {
			children[j] = text
		}
		out[i] = map[string]any{
			"tag": block.tag, "attributes": map[string]any{}, "children": children,
		}
	}
	return out
}

func isHTML2Whitespace(c byte) bool {
	return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f'
}

func appendDecodedHTML2Text(block *html2ModelBlock, text string) {
	var decoded strings.Builder
	decoded.Grow(len(text))
	for i := 0; i < len(text); {
		switch {
		case text[i] == '\r' && i+1 < len(text) && text[i+1] == '\n':
			decoded.WriteByte('\n')
			i += 2
		case strings.HasPrefix(text[i:], "&lt;"):
			decoded.WriteByte('<')
			i += 4
		case strings.HasPrefix(text[i:], "&gt;"):
			decoded.WriteByte('>')
			i += 4
		case strings.HasPrefix(text[i:], "&amp;"):
			decoded.WriteByte('&')
			i += 5
		default:
			decoded.WriteByte(text[i])
			i++
		}
	}
	appendHTML2ModelText(block, decoded.String())
}

func asciiEqualFoldModel(a, b string) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		x, y := a[i], b[i]
		if x >= 'A' && x <= 'Z' {
			x += 'a' - 'A'
		}
		if y >= 'A' && y <= 'Z' {
			y += 'a' - 'A'
		}
		if x != y {
			return false
		}
	}
	return true
}

func html2TagModel(source string, opening int) (html2Event, int, bool) {
	tags := []struct {
		spelling string
		event    html2Event
	}{
		{"<P>", html2OpenP}, {"</P>", html2CloseP},
		{"<H1>", html2OpenH1}, {"</H1>", html2CloseH1},
	}
	for _, candidate := range tags {
		end := opening + len(candidate.spelling)
		if end <= len(source) && asciiEqualFoldModel(source[opening:end], candidate.spelling) {
			return candidate.event, end, true
		}
	}
	return 0, opening, false
}

// html2Oracle scans source bytes independently, applies only the four fixed
// ASCII tags, and computes original-source byte offsets before normalization.
func html2Oracle(source string) ([]html2ModelBlock, *html2ModelError) {
	blocks := make([]html2ModelBlock, 0)
	active := -1
	mode := html2Outside
	for cursor := 0; cursor < len(source); {
		opening := strings.IndexByte(source[cursor:], '<')
		if opening < 0 {
			opening = len(source)
		} else {
			opening += cursor
		}
		text := source[cursor:opening]
		if active < 0 {
			for i := 0; i < len(text); i++ {
				if !isHTML2Whitespace(text[i]) {
					return nil, &html2ModelError{historicalweb.HTML2TextOutsideElement, cursor + i}
				}
			}
		} else {
			appendDecodedHTML2Text(&blocks[active], text)
		}
		if opening == len(source) {
			cursor = len(source)
			break
		}
		event, end, ok := html2TagModel(source, opening)
		if !ok {
			return nil, &html2ModelError{historicalweb.HTML2UnsupportedMarkup, opening}
		}
		next, kind, valid := html2ModelTransition(mode, event)
		if !valid {
			return nil, &html2ModelError{kind, opening}
		}
		switch event {
		case html2OpenP, html2OpenH1:
			tag := "p"
			if event == html2OpenH1 {
				tag = "h1"
			}
			blocks = append(blocks, html2ModelBlock{tag: tag})
			active = len(blocks) - 1
		case html2CloseP, html2CloseH1:
			active = -1
		}
		mode, cursor = next, end
	}
	if mode == html2InHeading {
		return nil, &html2ModelError{historicalweb.HTML2UnclosedHeading, len(source)}
	}
	return blocks, nil
}

func html2MarkerModel(tokens []string) ([]html2ModelBlock, *html2ModelError) {
	blocks := make([]html2ModelBlock, 0)
	active := -1
	mode := html2Outside
	offset := 0
	for _, token := range tokens {
		var event html2Event
		switch token {
		case "<P>":
			event = html2OpenP
		case "</P>":
			event = html2CloseP
		case "<H1>":
			event = html2OpenH1
		case "</H1>":
			event = html2CloseH1
		case "x":
			if active < 0 {
				return nil, &html2ModelError{historicalweb.HTML2TextOutsideElement, offset}
			}
			appendHTML2ModelText(&blocks[active], token)
			offset += len(token)
			continue
		default:
			panic("unknown marker token")
		}
		next, kind, valid := html2ModelTransition(mode, event)
		if !valid {
			return nil, &html2ModelError{kind, offset}
		}
		switch event {
		case html2OpenP, html2OpenH1:
			tag := "p"
			if event == html2OpenH1 {
				tag = "h1"
			}
			blocks = append(blocks, html2ModelBlock{tag: tag})
			active = len(blocks) - 1
		case html2CloseP, html2CloseH1:
			active = -1
		}
		mode = next
		offset += len(token)
	}
	if mode == html2InHeading {
		return nil, &html2ModelError{historicalweb.HTML2UnclosedHeading, offset}
	}
	return blocks, nil
}

func actualHTML2Blocks(t *testing.T, nodes []historicalweb.Node) []any {
	t.Helper()
	actual := actualTree(nodes)
	for i, raw := range actual {
		block, ok := raw.(map[string]any)
		if !ok {
			t.Fatalf("top-level HTML2 node %d is not an element: %#v", i, raw)
		}
		if block["tag"] != "p" && block["tag"] != "h1" {
			t.Fatalf("HTML2 block has unsupported tag: %#v", block["tag"])
		}
		if attrs, ok := block["attributes"].(map[string]any); !ok || len(attrs) != 0 {
			t.Fatalf("HTML2 block has attributes: %#v", block["attributes"])
		}
		children, ok := block["children"].([]any)
		if !ok {
			t.Fatalf("HTML2 children are not a list: %#v", block["children"])
		}
		for _, child := range children {
			if _, ok := child.(string); !ok {
				t.Fatalf("HTML2 child is not text: %#v", child)
			}
		}
	}
	return actual
}

func checkHTML2Model(t *testing.T, source string, want []html2ModelBlock, wantErr *html2ModelError) {
	t.Helper()
	actual, err := historicalweb.ParseHTML2Paragraphs1995(source)
	if wantErr != nil {
		if actual != nil {
			t.Fatalf("error returned partial tree: %#v", actual)
		}
		var typed *historicalweb.HTML2ParagraphsError
		if !errors.As(err, &typed) {
			t.Fatalf("expected typed HTML2 error, got %T %v", err, err)
		}
		if typed.Kind != wantErr.kind || typed.Offset != wantErr.offset {
			t.Fatalf("error got (%q, %d), want (%q, %d)", typed.Kind, typed.Offset, wantErr.kind, wantErr.offset)
		}
		return
	}
	if err != nil {
		t.Fatalf("unexpected HTML2 error for %q: %v", source, err)
	}
	got := actualHTML2Blocks(t, actual)
	if wantCanonical := html2Canonical(want); !reflect.DeepEqual(got, wantCanonical) {
		t.Fatalf("tree got %#v want %#v", got, wantCanonical)
	}
}

func checkHTML2SourceAgainstOracle(t *testing.T, source string) {
	t.Helper()
	want, wantErr := html2Oracle(source)
	checkHTML2Model(t, source, want, wantErr)
}

func TestHTML2ReplaysEverySharedValidAndInvalidVector(t *testing.T) {
	fixture := loadHTML2Fixture(t)
	if fixture.Format != "historical-web-html2-paragraphs-v1" || fixture.Profile != "html2-paragraphs-1995" {
		t.Fatalf("unexpected fixture identity %q %q", fixture.Format, fixture.Profile)
	}
	if len(fixture.Positive) != 9 || len(fixture.Negative) != 12 || len(fixture.XMLComparison) != 2 || len(fixture.HistoricalComparison) != 1 {
		t.Fatalf("fixture counts changed: positive=%d negative=%d XML=%d historical=%d", len(fixture.Positive), len(fixture.Negative), len(fixture.XMLComparison), len(fixture.HistoricalComparison))
	}
	for _, vector := range fixture.Positive {
		vector := vector
		t.Run("valid/"+vector.ID, func(t *testing.T) {
			want, modelErr := html2Oracle(vector.Source)
			if modelErr != nil {
				t.Fatalf("independent oracle rejected positive %s: %#v", vector.ID, modelErr)
			}
			got, err := historicalweb.ParseHTML2Paragraphs1995(vector.Source)
			if err != nil {
				t.Fatal(err)
			}
			if canonical := expectedTree(t, vector.Tree); !reflect.DeepEqual(actualHTML2Blocks(t, got), canonical) {
				t.Fatalf("fixture tree mismatch for %s: got %#v want %#v", vector.ID, actualTree(got), canonical)
			}
			if !reflect.DeepEqual(actualHTML2Blocks(t, got), html2Canonical(want)) {
				t.Fatalf("independent oracle mismatch for %s", vector.ID)
			}
		})
	}
	for _, vector := range fixture.Negative {
		vector := vector
		t.Run("invalid/"+vector.ID, func(t *testing.T) {
			want, modelErr := html2Oracle(vector.Source)
			if modelErr == nil {
				t.Fatalf("independent oracle accepted negative %s: %#v", vector.ID, want)
			}
			if vector.Error != "ValueError" {
				t.Fatalf("unexpected fixture error label %q", vector.Error)
			}
			checkHTML2Model(t, vector.Source, want, modelErr)
		})
	}
}

func xmlWellFormed(source string) bool {
	decoder := xml.NewDecoder(strings.NewReader(source))
	depth := 0
	for {
		token, err := decoder.Token()
		if errors.Is(err, io.EOF) {
			return depth == 0
		}
		if err != nil {
			return false
		}
		switch token.(type) {
		case xml.StartElement:
			depth++
		case xml.EndElement:
			depth--
		}
	}
}

func TestHTML2XMLAndHistoricalComparisonsStaySeparate(t *testing.T) {
	fixture := loadHTML2Fixture(t)
	if len(fixture.XMLComparison) != 2 || len(fixture.HistoricalComparison) != 1 {
		t.Fatalf("unexpected comparison vector counts")
	}
	positiveByID := make(map[string]html2Positive, len(fixture.Positive))
	for _, vector := range fixture.Positive {
		positiveByID[vector.ID] = vector
	}
	for _, example := range fixture.XMLComparison {
		if xmlWellFormed(example.Source) != example.XMLWellFormed {
			t.Errorf("%s: XML well-formedness mismatch", example.ID)
		}
		want, modelErr := html2Oracle(example.Source)
		if modelErr != nil {
			t.Fatalf("%s: independent HWEB06 oracle rejected XML comparison source: %#v", example.ID, modelErr)
		}
		got, err := historicalweb.ParseHTML2Paragraphs1995(example.Source)
		if err != nil || !reflect.DeepEqual(actualHTML2Blocks(t, got), html2Canonical(want)) {
			t.Errorf("%s: HTML2 canonical result mismatch: %v", example.ID, err)
		}
		if example.HTML2Vector != "" {
			vector, ok := positiveByID[example.HTML2Vector]
			if !ok || vector.Source != example.Source {
				t.Fatalf("%s does not refer to its exact positive HTML2 vector", example.ID)
			}
			vectorWant, modelErr := html2Oracle(vector.Source)
			if modelErr != nil {
				t.Fatal(modelErr)
			}
			got, err := historicalweb.ParseHTML2Paragraphs1995(vector.Source)
			if err != nil || !reflect.DeepEqual(actualHTML2Blocks(t, got), expectedTree(t, vector.Tree)) || !reflect.DeepEqual(html2Canonical(vectorWant), expectedTree(t, vector.Tree)) {
				t.Errorf("%s HTML2 omitted-end vector mismatch: %v", example.ID, err)
			}
		}
	}
	for _, example := range fixture.HistoricalComparison {
		wantHTML2, modelErr := html2Oracle(example.Source)
		if modelErr != nil {
			t.Fatal(modelErr)
		}
		gotHTML2, err := historicalweb.ParseHTML2Paragraphs1995(example.Source)
		if err != nil || !reflect.DeepEqual(actualHTML2Blocks(t, gotHTML2), expectedTree(t, example.HTML2Tree)) || !reflect.DeepEqual(html2Canonical(wantHTML2), expectedTree(t, example.HTML2Tree)) {
			t.Errorf("%s HWEB06 tree mismatch: %v", example.ID, err)
		}
		got1992, err := historicalweb.ParseHTMLTags1992(example.Source)
		if err != nil || !reflect.DeepEqual(actualTree(got1992), expectedTree(t, example.HTMLTags1992Tree)) {
			t.Errorf("%s changed the separate HWEB00 result: %v", example.ID, err)
		}
	}
}

var html2Tokens = []string{"<P>", "</P>", "<H1>", "</H1>", "x"}

func markerWord(value, length int) []string {
	word := make([]string, length)
	for i := range word {
		word[i] = html2Tokens[value%len(html2Tokens)]
		value /= len(html2Tokens)
	}
	return word
}

func markerSource(tokens []string) string { return strings.Join(tokens, "") }

func checkMarkerWord(t *testing.T, tokens []string) {
	t.Helper()
	want, wantErr := html2MarkerModel(tokens)
	checkHTML2Model(t, markerSource(tokens), want, wantErr)
}

func TestHTML2ExhaustiveIndependentMarkerStateModel(t *testing.T) {
	cases := 0
	for length, end := 0, 1; length <= 6; length++ {
		for value := 0; value < end; value++ {
			checkMarkerWord(t, markerWord(value, length))
			cases++
		}
		end *= len(html2Tokens)
	}
	if cases != 19_531 {
		t.Fatalf("state model ran %d cases, want 19531", cases)
	}
}

func TestHTML2SeededValidAndInvalidHistoryProperties(t *testing.T) {
	rng := rand.New(rand.NewSource(0x19950601))
	valid := 0
	for i := 0; i < 512; i++ {
		var source strings.Builder
		blocks := 1 + rng.Intn(8)
		for j := 0; j < blocks; j++ {
			if rng.Intn(2) == 0 {
				source.WriteByte(' ')
			}
			tag := "P"
			if rng.Intn(2) == 0 {
				tag = "H1"
			}
			source.WriteString("<" + tag + ">")
			fragments := []string{"alpha", "é🛰️", "&amp;lt;", "&unknown;", "\r\n", "\xff\x80"}
			for k := 0; k < rng.Intn(4); k++ {
				source.WriteString(fragments[rng.Intn(len(fragments))])
			}
			if tag == "H1" || rng.Intn(2) == 0 {
				source.WriteString("</" + tag + ">")
			}
		}
		checkHTML2SourceAgainstOracle(t, source.String())
		valid++
	}
	if valid != 512 {
		t.Fatalf("valid generated count=%d", valid)
	}

	validTokens, invalidTokens := 0, 0
	for i := 0; i < 512; i++ {
		length := rng.Intn(18)
		tokens := make([]string, length)
		for j := range tokens {
			tokens[j] = html2Tokens[rng.Intn(len(html2Tokens))]
		}
		_, modelErr := html2MarkerModel(tokens)
		checkMarkerWord(t, tokens)
		if modelErr == nil {
			validTokens++
		} else {
			invalidTokens++
		}
	}
	if validTokens == 0 || invalidTokens == 0 {
		t.Fatalf("generated histories did not include both outcomes: valid=%d invalid=%d", validTokens, invalidTokens)
	}
}

func TestHTML2StrictBoundariesAndOriginalByteOffsets(t *testing.T) {
	for _, whitespace := range []string{" ", "\t", "\n", "\r", "\f"} {
		checkHTML2SourceAgainstOracle(t, whitespace+"<p> x "+whitespace+"</p>"+whitespace)
	}
	for _, source := range []string{
		"<P >x</P>", "<P\t>x</P>", "<P/>x", "< P>x</P>", "<DIV>x</DIV>",
		"<!--comment-->", "<!DOCTYPE html>", "<P>x<B>y</B></P>", "<H1 x>title</H1>",
		"<", "<P", "</", "<H", "</H1",
		"\v<P>x</P>", "\u00a0<P>x</P>",
	} {
		checkHTML2SourceAgainstOracle(t, source)
	}
	for _, tail := range []string{"&", "&l", "&lt", "&g", "&gt", "&a", "&am", "&amp", "&<", "&&lt;"} {
		checkHTML2SourceAgainstOracle(t, "<P>"+tail+"</P>")
	}

	for _, source := range []string{
		" \x00<P>x</P>",
		"\r\n\té<P>x</P>",
		"<P>café\r\n< P>x</P>",
		"<P>😀</P>\r\n</P>",
		"<H1>é\r\nunterminated",
		"<P>valid</P><DIV>partial must not escape</DIV>",
	} {
		checkHTML2SourceAgainstOracle(t, source)
	}
	checks := []struct {
		source string
		kind   historicalweb.HTML2ParagraphsErrorKind
		offset int
	}{
		{"\r\n\té<P>x</P>", historicalweb.HTML2TextOutsideElement, len("\r\n\t")},
		{"<P>café\r\n< P>x</P>", historicalweb.HTML2UnsupportedMarkup, len("<P>café\r\n")},
		{"<P>😀</P>\r\n</P>", historicalweb.HTML2UnmatchedEndTag, len("<P>😀</P>\r\n")},
		{"<H1>é\r\nunterminated", historicalweb.HTML2UnclosedHeading, len("<H1>é\r\nunterminated")},
	}
	for _, test := range checks {
		_, err := historicalweb.ParseHTML2Paragraphs1995(test.source)
		var typed *historicalweb.HTML2ParagraphsError
		if !errors.As(err, &typed) || typed.Kind != test.kind || typed.Offset != test.offset {
			t.Errorf("source %q got %#v, want (%q,%d)", test.source, typed, test.kind, test.offset)
		}
	}
}

func TestHTML2TypedErrorStringIncludesOriginalByteOffset(t *testing.T) {
	source := "<P>é\r\n< P>x</P>"
	_, err := historicalweb.ParseHTML2Paragraphs1995(source)
	var typed *historicalweb.HTML2ParagraphsError
	if !errors.As(err, &typed) {
		t.Fatalf("expected typed parse error, got %T %v", err, err)
	}
	if got, want := typed.Error(), "unsupported markup at byte 7"; got != want {
		t.Fatalf("typed error string %q, want %q", got, want)
	}
}

func TestHTML2PreservesArbitraryBytesAndDecodesEntitiesOnce(t *testing.T) {
	content := []byte{'<', 'P', '>', 'a', '\xff', '\x80', '\r', '\n', '&', 'a', 'm', 'p', ';', 'l', 't', ';', ' ', '&', 'l', 't', ';', 'P', '&', 'g', 't', ';', ' ', '&', 'u', 'n', 'k', 'n', 'o', 'w', 'n', ';', '<', '/', 'P', '>'}
	source := string(content)
	checkHTML2SourceAgainstOracle(t, source)
	nodes, err := historicalweb.ParseHTML2Paragraphs1995(source)
	if err != nil {
		t.Fatal(err)
	}
	got := nodes[0].(historicalweb.Element).Children[0].(historicalweb.TextNode).Text
	want := string([]byte{'a', '\xff', '\x80', '\n', '&', 'l', 't', ';', ' ', '<', 'P', '>', ' ', '&', 'u', 'n', 'k', 'n', 'o', 'w', 'n', ';'})
	if got != want {
		t.Fatalf("byte/entity text got % x want % x", []byte(got), []byte(want))
	}
}

func TestHTML2LargeSequentialAndUnterminatedBoundaries(t *testing.T) {
	const paragraphCount = 30_000
	var sequence strings.Builder
	sequence.Grow(paragraphCount * len("<P>x"))
	for i := 0; i < paragraphCount; i++ {
		sequence.WriteString("<P>x")
	}
	nodes, err := historicalweb.ParseHTML2Paragraphs1995(sequence.String())
	if err != nil || len(nodes) != paragraphCount {
		t.Fatalf("large sequential P result count=%d error=%v", len(nodes), err)
	}
	for i, node := range nodes {
		element := node.(historicalweb.Element)
		if element.Tag != "p" || len(element.Attributes) != 0 || len(element.Children) != 1 || element.Children[0].(historicalweb.TextNode).Text != "x" {
			t.Fatalf("large sequential block %d has wrong canonical value", i)
		}
	}
	largeText := strings.Repeat("z", 1<<20)
	closed, err := historicalweb.ParseHTML2Paragraphs1995("<P>" + largeText)
	if err != nil || len(closed) != 1 || closed[0].(historicalweb.Element).Children[0].(historicalweb.TextNode).Text != largeText {
		t.Fatalf("large unterminated P text mismatch: %v", err)
	}
	openHeading := "<H1>" + largeText
	partial, err := historicalweb.ParseHTML2Paragraphs1995(openHeading)
	var typed *historicalweb.HTML2ParagraphsError
	if partial != nil || !errors.As(err, &typed) || typed.Kind != historicalweb.HTML2UnclosedHeading || typed.Offset != len(openHeading) {
		t.Fatalf("large unterminated H1 result=%#v error=%#v", partial, typed)
	}
}

func FuzzHTML2MarkerWords(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {0, 4, 4}, {2, 4, 1}, {2, 3}, {0, 1, 0, 4}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 64 {
			t.Skip()
		}
		tokens := make([]string, len(data))
		for i, value := range data {
			tokens[i] = html2Tokens[int(value)%len(html2Tokens)]
		}
		checkMarkerWord(t, tokens)
	})
}

func FuzzHTML2RawSource(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("<P>x</P>"), []byte("<P class=x>"), []byte("<!--"),
		[]byte("<H1>open"), []byte{0xff, 0x80, '<', 'P', '>', 'x', '<', '/', 'P', '>'},
		[]byte("<P>&amp;lt; &unknown;</P>"),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 4_096 {
			t.Skip()
		}
		checkHTML2SourceAgainstOracle(t, string(data))
	})
}

func TestHTML2NoCapabilityEscapesThroughArbitraryGoTextBytes(t *testing.T) {
	source := string(bytes.Join([][]byte{[]byte("<P>"), {0xff, 0x00, 0x80}, []byte("</P>")}, nil))
	checkHTML2SourceAgainstOracle(t, source)
}

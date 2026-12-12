package historicalweb_test

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"math/rand"
	"reflect"
	"strings"
	"testing"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

type html2ListsFixture struct {
	Format           string                 `json:"format"`
	Profile          string                 `json:"profile"`
	Positive         []html2ListsPositive   `json:"positive"`
	Negative         []html2ListsNegative   `json:"negative"`
	TypeErrors       []html2ListsTypeError  `json:"type_errors"`
	HWEB06Negative   []html2ListsHWEB06     `json:"hweb06_negative"`
	HWEB00Comparison []html2ListsComparison `json:"hweb00_comparison"`
}

type html2ListsPositive struct {
	ID        string            `json:"id"`
	Source    string            `json:"source"`
	Tree      []json.RawMessage `json:"tree"`
	Rationale string            `json:"rationale"`
}

type html2ListsNegative struct {
	ID        string `json:"id"`
	Source    string `json:"source"`
	Error     string `json:"error"`
	Rationale string `json:"rationale"`
}

type html2ListsTypeError struct {
	ID        string `json:"id"`
	Value     int    `json:"value"`
	Error     string `json:"error"`
	Rationale string `json:"rationale"`
}

type html2ListsHWEB06 struct {
	ID     string `json:"id"`
	Source string `json:"source"`
	Error  string `json:"error"`
}

type html2ListsComparison struct {
	ID         string            `json:"id"`
	Source     string            `json:"source"`
	HTML2Tree  []json.RawMessage `json:"html2_tree"`
	HTML00Tree []json.RawMessage `json:"html00_tree"`
}

func loadHTML2ListsFixture(t *testing.T) html2ListsFixture {
	t.Helper()
	var fixture html2ListsFixture
	readFixtureJSON(t, "../../../specs/fixtures/historical-web-html2-lists-v1/vectors.json", &fixture)
	return fixture
}

type html2ListsModelError struct {
	kind   historicalweb.HTML2ListsErrorKind
	offset int
}

type html2ListsModelItem struct {
	text []byte
}

type html2ListsModelRoot struct {
	tag   string
	items []html2ListsModelItem
}

type html2ListsMode uint8

const (
	html2ListsModelNoRoot html2ListsMode = iota
	html2ListsModelBeforeItem
	html2ListsModelInItem
	html2ListsModelBetweenItems
	html2ListsModelClosed
)

type html2ListsModelEvent uint8

const (
	html2ListsModelStartUL html2ListsModelEvent = iota
	html2ListsModelEndUL
	html2ListsModelStartOL
	html2ListsModelEndOL
	html2ListsModelStartLI
	html2ListsModelEndLI
	html2ListsModelEOF
)

type html2ListsModelTransition struct {
	next    html2ListsMode
	kind    historicalweb.HTML2ListsErrorKind
	valid   bool
	rootEnd bool
}

func listModelAccept(next html2ListsMode) html2ListsModelTransition {
	return html2ListsModelTransition{next: next, valid: true}
}

func listModelReject(kind historicalweb.HTML2ListsErrorKind) html2ListsModelTransition {
	return html2ListsModelTransition{kind: kind}
}

func listModelRootClose() html2ListsModelTransition {
	return html2ListsModelTransition{next: html2ListsModelClosed, valid: true, rootEnd: true}
}

// This declarative matrix models each state/token pair. Root-kind matching and
// the nonempty-list rule are the only conditions layered over the table.
var html2ListsModelTransitions = [5][7]html2ListsModelTransition{
	{
		listModelAccept(html2ListsModelBeforeItem),
		listModelReject(historicalweb.HTML2ListsUnmatchedListEnd),
		listModelAccept(html2ListsModelBeforeItem),
		listModelReject(historicalweb.HTML2ListsUnmatchedListEnd),
		listModelReject(historicalweb.HTML2ListsItemOutsideList),
		listModelReject(historicalweb.HTML2ListsItemOutsideList),
		listModelReject(historicalweb.HTML2ListsUnclosedList),
	},
	{
		listModelReject(historicalweb.HTML2ListsNestedList),
		listModelRootClose(),
		listModelReject(historicalweb.HTML2ListsNestedList),
		listModelRootClose(),
		listModelAccept(html2ListsModelInItem),
		listModelReject(historicalweb.HTML2ListsUnmatchedItemEnd),
		listModelReject(historicalweb.HTML2ListsUnclosedList),
	},
	{
		listModelReject(historicalweb.HTML2ListsNestedList),
		listModelRootClose(),
		listModelReject(historicalweb.HTML2ListsNestedList),
		listModelRootClose(),
		listModelAccept(html2ListsModelInItem),
		listModelAccept(html2ListsModelBetweenItems),
		listModelReject(historicalweb.HTML2ListsUnclosedList),
	},
	{
		listModelReject(historicalweb.HTML2ListsNestedList),
		listModelRootClose(),
		listModelReject(historicalweb.HTML2ListsNestedList),
		listModelRootClose(),
		listModelAccept(html2ListsModelInItem),
		listModelReject(historicalweb.HTML2ListsUnmatchedItemEnd),
		listModelReject(historicalweb.HTML2ListsUnclosedList),
	},
	{
		listModelReject(historicalweb.HTML2ListsMultipleRoots),
		listModelReject(historicalweb.HTML2ListsUnmatchedListEnd),
		listModelReject(historicalweb.HTML2ListsMultipleRoots),
		listModelReject(historicalweb.HTML2ListsUnmatchedListEnd),
		listModelReject(historicalweb.HTML2ListsItemOutsideList),
		listModelReject(historicalweb.HTML2ListsItemOutsideList),
		listModelAccept(html2ListsModelClosed),
	},
}

func listModelTransition(mode html2ListsMode, event html2ListsModelEvent, root string, itemCount int) (html2ListsMode, historicalweb.HTML2ListsErrorKind, bool) {
	if int(mode) >= len(html2ListsModelTransitions) || int(event) >= len(html2ListsModelTransitions[0]) {
		return mode, historicalweb.HTML2ListsUnclosedList, false
	}
	cell := html2ListsModelTransitions[mode][event]
	if cell.rootEnd {
		closingTag := "ul"
		if event == html2ListsModelEndOL {
			closingTag = "ol"
		}
		if closingTag != root {
			return mode, historicalweb.HTML2ListsMismatchedListEnd, false
		}
		if itemCount == 0 {
			return mode, historicalweb.HTML2ListsEmptyList, false
		}
	}
	return cell.next, cell.kind, cell.valid
}

var html2ListsModelTagMap = map[string]html2ListsModelEvent{
	"<ul>": html2ListsModelStartUL, "</ul>": html2ListsModelEndUL,
	"<ol>": html2ListsModelStartOL, "</ol>": html2ListsModelEndOL,
	"<li>": html2ListsModelStartLI, "</li>": html2ListsModelEndLI,
}

// Tag recognition takes an independently bounded span through the first '>'
// instead of checking every production spelling at the same cursor.
func listModelTagAt(source string, opening int) (html2ListsModelEvent, int, bool) {
	if opening < 0 || opening >= len(source) || source[opening] != '<' {
		return 0, opening, false
	}
	limit := opening + 5
	if limit > len(source) {
		limit = len(source)
	}
	relativeEnd := strings.IndexByte(source[opening:limit], '>')
	if relativeEnd < 0 {
		return 0, opening, false
	}
	end := opening + relativeEnd + 1
	candidate := source[opening:end]
	for index := 0; index < len(candidate); index++ {
		if candidate[index] >= 0x80 {
			return 0, opening, false
		}
	}
	event, ok := html2ListsModelTagMap[strings.ToLower(candidate)]
	return event, end, ok
}

func isListSeparatorModel(value byte) bool {
	return value == ' ' || value == '\t' || value == '\n' || value == '\r' || value == '\f'
}

func firstNonSeparatorModel(text string, offset int) int {
	for index := 0; index < len(text); index++ {
		if !isListSeparatorModel(text[index]) {
			return offset + index
		}
	}
	return -1
}

func decodeListTextModel(source string) []byte {
	input := []byte(source)
	out := make([]byte, 0, len(input))
	for index := 0; index < len(input); {
		switch {
		case index+1 < len(input) && input[index] == '\r' && input[index+1] == '\n':
			out = append(out, '\n')
			index += 2
		case bytes.HasPrefix(input[index:], []byte("&lt;")):
			out = append(out, '<')
			index += len("&lt;")
		case bytes.HasPrefix(input[index:], []byte("&gt;")):
			out = append(out, '>')
			index += len("&gt;")
		case bytes.HasPrefix(input[index:], []byte("&amp;")):
			out = append(out, '&')
			index += len("&amp;")
		default:
			out = append(out, input[index])
			index++
		}
	}
	return out
}

// html2ListsOracle scans original Go string bytes and models the list state
// machine separately from the production parser. Offsets are original bytes.
func html2ListsOracle(source string) (*html2ListsModelRoot, *html2ListsModelError) {
	mode := html2ListsModelNoRoot
	var root *html2ListsModelRoot
	rootTag := ""
	itemCount := 0
	cursor := 0
	for cursor < len(source) {
		relative := strings.IndexByte(source[cursor:], '<')
		opening := len(source)
		if relative >= 0 {
			opening = cursor + relative
		}
		text := source[cursor:opening]
		if len(text) > 0 {
			if mode == html2ListsModelInItem {
				root.items[len(root.items)-1].text = append(root.items[len(root.items)-1].text, decodeListTextModel(text)...)
			} else if bad := firstNonSeparatorModel(text, cursor); bad >= 0 {
				kind := historicalweb.HTML2ListsTextOutsideList
				if root != nil && mode != html2ListsModelClosed {
					kind = historicalweb.HTML2ListsTextOutsideItem
				}
				return nil, &html2ListsModelError{kind: kind, offset: bad}
			}
		}
		if opening == len(source) {
			break
		}
		event, end, ok := listModelTagAt(source, opening)
		if !ok {
			return nil, &html2ListsModelError{kind: historicalweb.HTML2ListsUnsupportedMarkup, offset: opening}
		}
		next, kind, valid := listModelTransition(mode, event, rootTag, itemCount)
		if !valid {
			return nil, &html2ListsModelError{kind: kind, offset: opening}
		}
		switch event {
		case html2ListsModelStartUL:
			rootTag = "ul"
			root = &html2ListsModelRoot{tag: rootTag}
		case html2ListsModelStartOL:
			rootTag = "ol"
			root = &html2ListsModelRoot{tag: rootTag}
		case html2ListsModelStartLI:
			root.items = append(root.items, html2ListsModelItem{})
			itemCount++
		}
		mode, cursor = next, end
	}
	if root == nil {
		return nil, &html2ListsModelError{kind: historicalweb.HTML2ListsUnclosedList, offset: len(source)}
	}
	_, kind, valid := listModelTransition(mode, html2ListsModelEOF, rootTag, itemCount)
	if !valid {
		return nil, &html2ListsModelError{kind: kind, offset: len(source)}
	}
	return root, nil
}

func canonicalListModel(root *html2ListsModelRoot) []any {
	items := make([]any, len(root.items))
	for index, item := range root.items {
		children := []any{}
		if len(item.text) > 0 {
			children = append(children, string(item.text))
		}
		items[index] = map[string]any{
			"tag": "li", "attributes": map[string]any{}, "children": children,
		}
	}
	return []any{map[string]any{
		"tag": root.tag, "attributes": map[string]any{}, "children": items,
	}}
}

func actualHTML2Lists(t *testing.T, nodes []historicalweb.Node) []any {
	t.Helper()
	if nodes == nil {
		t.Fatal("successful list parse returned nil nodes")
	}
	actual := actualTree(nodes)
	if len(actual) != 1 {
		t.Fatalf("list parse returned %d roots", len(actual))
	}
	root, ok := actual[0].(map[string]any)
	if !ok {
		t.Fatalf("root is not an element: %#v", actual[0])
	}
	if root["tag"] != "ul" && root["tag"] != "ol" {
		t.Fatalf("unsupported root tag %#v", root["tag"])
	}
	if attrs, ok := root["attributes"].(map[string]any); !ok || len(attrs) != 0 {
		t.Fatalf("root attributes are not empty: %#v", root["attributes"])
	}
	items, ok := root["children"].([]any)
	if !ok || len(items) == 0 {
		t.Fatalf("root must have item children: %#v", root["children"])
	}
	for _, rawItem := range items {
		item, ok := rawItem.(map[string]any)
		if !ok || item["tag"] != "li" {
			t.Fatalf("invalid list item: %#v", rawItem)
		}
		if attrs, ok := item["attributes"].(map[string]any); !ok || len(attrs) != 0 {
			t.Fatalf("item attributes are not empty: %#v", item["attributes"])
		}
		children, ok := item["children"].([]any)
		if !ok || len(children) > 1 {
			t.Fatalf("item has invalid text children: %#v", item["children"])
		}
		for _, child := range children {
			if _, ok := child.(string); !ok {
				t.Fatalf("item child is not text: %#v", child)
			}
		}
	}
	return actual
}

func checkHTML2ListsModel(t *testing.T, source string, want *html2ListsModelRoot, wantErr *html2ListsModelError) {
	t.Helper()
	got, err := historicalweb.ParseHTML2Lists1995(source)
	if wantErr != nil {
		if got != nil {
			t.Fatalf("failed parse returned a partial tree: %#v", actualTree(got))
		}
		var typed *historicalweb.HTML2ListsError
		if !errors.As(err, &typed) {
			t.Fatalf("expected typed HTML2 list error, got %T %v", err, err)
		}
		if typed.Kind != wantErr.kind || typed.Offset != wantErr.offset {
			t.Fatalf("error got (%q,%d), want (%q,%d)", typed.Kind, typed.Offset, wantErr.kind, wantErr.offset)
		}
		if !strings.Contains(typed.Error(), string(wantErr.kind)) || !strings.Contains(typed.Error(), fmt.Sprint(wantErr.offset)) {
			t.Fatalf("Error() omits kind or byte offset: %q", typed.Error())
		}
		return
	}
	if err != nil {
		t.Fatalf("unexpected list error for %q: %v", source, err)
	}
	if gotTree, wantTree := actualHTML2Lists(t, got), canonicalListModel(want); !reflect.DeepEqual(gotTree, wantTree) {
		t.Fatalf("tree got %#v want %#v", gotTree, wantTree)
	}
}

func checkHTML2ListSource(t *testing.T, source string) {
	t.Helper()
	want, wantErr := html2ListsOracle(source)
	checkHTML2ListsModel(t, source, want, wantErr)
}

func TestHTML2ListsReplaysSharedFixtureAndProfileBoundaries(t *testing.T) {
	fixture := loadHTML2ListsFixture(t)
	if fixture.Format != "historical-web-html2-lists-v1" || fixture.Profile != "html2-lists-1995" {
		t.Fatalf("unexpected fixture identity %q %q", fixture.Format, fixture.Profile)
	}
	if len(fixture.Positive) != 14 || len(fixture.Negative) != 24 || len(fixture.TypeErrors) != 1 || len(fixture.HWEB06Negative) != 1 || len(fixture.HWEB00Comparison) != 2 {
		t.Fatalf("fixture counts changed: positive=%d negative=%d type=%d HWEB06=%d HWEB00=%d", len(fixture.Positive), len(fixture.Negative), len(fixture.TypeErrors), len(fixture.HWEB06Negative), len(fixture.HWEB00Comparison))
	}
	for _, vector := range fixture.Positive {
		vector := vector
		t.Run("valid/"+vector.ID, func(t *testing.T) {
			if vector.Rationale == "" {
				t.Fatal("positive fixture needs a rationale")
			}
			wantModel, modelErr := html2ListsOracle(vector.Source)
			if modelErr != nil {
				t.Fatalf("independent oracle rejected positive %s: %#v", vector.ID, modelErr)
			}
			got, err := historicalweb.ParseHTML2Lists1995(vector.Source)
			if err != nil {
				t.Fatal(err)
			}
			if gotTree, wantTree := actualHTML2Lists(t, got), expectedTree(t, vector.Tree); !reflect.DeepEqual(gotTree, wantTree) {
				t.Fatalf("fixture tree mismatch got %#v want %#v", gotTree, wantTree)
			}
			if !reflect.DeepEqual(actualHTML2Lists(t, got), canonicalListModel(wantModel)) {
				t.Fatal("independent list model disagrees with fixture result")
			}
		})
	}
	for _, vector := range fixture.Negative {
		vector := vector
		t.Run("invalid/"+vector.ID, func(t *testing.T) {
			if vector.Error != "ValueError" || vector.Rationale == "" {
				t.Fatalf("unexpected shared negative metadata: %#v", vector)
			}
			want, modelErr := html2ListsOracle(vector.Source)
			if modelErr == nil {
				t.Fatalf("independent model accepted negative vector %s: %#v", vector.ID, want)
			}
			checkHTML2ListsModel(t, vector.Source, want, modelErr)
		})
	}

	// HWEB26's input type-errors are not representable by Go's string signature.
	// Go-specific wrong-type cases are therefore outside this shared vector set.
	for _, example := range fixture.HWEB00Comparison {
		historical, err := historicalweb.ParseHTMLTags1992(example.Source)
		if err != nil {
			t.Fatal(err)
		}
		if got, want := actualTree(historical), expectedTree(t, example.HTML00Tree); !reflect.DeepEqual(got, want) {
			t.Errorf("%s HWEB00 comparison got %#v want %#v", example.ID, got, want)
		}
		wantModel, modelErr := html2ListsOracle(example.Source)
		if modelErr != nil {
			t.Fatalf("%s HWEB26 source rejected by independent model: %#v", example.ID, modelErr)
		}
		got, err := historicalweb.ParseHTML2Lists1995(example.Source)
		if err != nil || !reflect.DeepEqual(actualHTML2Lists(t, got), expectedTree(t, example.HTML2Tree)) || !reflect.DeepEqual(actualHTML2Lists(t, got), canonicalListModel(wantModel)) {
			t.Errorf("%s HWEB27/HWEB26 parity mismatch: %v", example.ID, err)
		}
	}
	for _, example := range fixture.HWEB06Negative {
		if example.Error != "ValueError" {
			t.Errorf("unexpected HWEB06 comparison error label %q", example.Error)
		}
		if _, err := historicalweb.ParseHTML2Paragraphs1995(example.Source); err == nil {
			t.Errorf("HWEB06 unexpectedly accepted list vector %s", example.ID)
		}
	}
}

var html2ListsTokens = []string{"<UL>", "</UL>", "<OL>", "</OL>", "<LI>", "</LI>", "x", " ", "\t"}

func html2ListsMarkerWord(encoded, length int) []string {
	word := make([]string, length)
	for index := range word {
		word[index] = html2ListsTokens[encoded%len(html2ListsTokens)]
		encoded /= len(html2ListsTokens)
	}
	return word
}

func html2ListsMarkerSource(tokens []string) string { return strings.Join(tokens, "") }

func TestHTML2ListsExhaustiveIndependentTokenStateModel(t *testing.T) {
	cases := 0
	for length, end := 0, 1; length <= 5; length++ {
		for encoded := 0; encoded < end; encoded++ {
			checkHTML2ListSource(t, html2ListsMarkerSource(html2ListsMarkerWord(encoded, length)))
			cases++
		}
		end *= len(html2ListsTokens)
	}
	if cases != 66_430 {
		t.Fatalf("state model ran %d cases, want 66430", cases)
	}
}

func TestHTML2ListsExhaustiveShortArbitraryBytePayloads(t *testing.T) {
	cases := 0
	for length := 0; length <= 2; length++ {
		limit := 1
		for index := 0; index < length; index++ {
			limit *= 256
		}
		for encoded := 0; encoded < limit; encoded++ {
			payload := make([]byte, length)
			value := encoded
			for index := range payload {
				payload[index] = byte(value & 0xff)
				value >>= 8
			}
			source := "<UL><LI>" + string(payload) + "</LI></UL>"
			checkHTML2ListSource(t, source)
			cases++
		}
	}
	if cases != 65_793 {
		t.Fatalf("short byte domain ran %d cases, want 65793", cases)
	}
}

func TestHTML2ListsExactByteOffsetsAndAtomicErrors(t *testing.T) {
	sources := []string{
		"", "</UL>", "\r\n\té<UL><LI>x</LI></UL>",
		"<UL><LI>x</LI></UL>\r\né", "<UL><LI>é</LI>< OL>",
		"<UL><LI>é</LI></OL>", "<UL><LI>x</LI></UL><OL>",
		"<UL><LI>x</LI></UL></UL>", "<UL><LI>x</LI></UL></OL>",
		"<UL></UL>", "<UL><LI>x", "<UL><LI>x</LI>y</UL>",
		"<UL><LI>x</LI></UL></LI>", "<UL><LI>x</LI></UL><LI>",
	}
	for _, source := range sources {
		t.Run(strings.ReplaceAll(source, "/", "_"), func(t *testing.T) {
			checkHTML2ListSource(t, source)
		})
	}
	for _, source := range []string{
		"<UL><LI>é</LI><OL>", "<UL><LI>é</LI></OL>",
		"\r\n\té<UL><LI>x</LI></UL>", "<UL><LI>x</LI></UL>\r\né",
	} {
		_, wantErr := html2ListsOracle(source)
		if wantErr == nil {
			t.Fatalf("offset probe unexpectedly accepted %q", source)
		}
		checkHTML2ListsModel(t, source, nil, wantErr)
	}
}

func TestHTML2ListsPreservesEveryByteInsideTextAndNormalizesOnlyDocumentedPairs(t *testing.T) {
	for value := 0; value <= 255; value++ {
		payload := []byte{byte(value)}
		checkHTML2ListSource(t, "<UL><LI>"+string(payload)+"</LI></UL>")
	}
	payload := []byte{'A', 0xff, 0x80, 0x00, '\r', '\n', '&', 'a', 'm', 'p', ';', 'l', 't', ';', '&', 'l', 't', ';', 'P', '&', 'g', 't', ';', 0xfe}
	source := "<UL><LI>" + string(payload) + "</LI></UL>"
	want, wantErr := html2ListsOracle(source)
	if wantErr != nil {
		t.Fatal(wantErr)
	}
	got, err := historicalweb.ParseHTML2Lists1995(source)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(actualHTML2Lists(t, got), canonicalListModel(want)) {
		t.Fatalf("arbitrary-byte output mismatch: %#v", actualTree(got))
	}
	actualItem := got[0].(historicalweb.Element).Children[0].(historicalweb.Element)
	actualText := actualItem.Children[0].(historicalweb.TextNode).Text
	if bytes.Equal([]byte(actualText), payload) {
		t.Fatal("payload should have CRLF and single-pass entities normalized")
	}
	if !bytes.Contains([]byte(actualText), []byte{0xff, 0x80, 0x00}) || !bytes.Contains([]byte(actualText), []byte{0xfe}) {
		t.Fatalf("non-UTF-8 bytes were not preserved: % x", []byte(actualText))
	}
}

func TestHTML2ListsSeededRandomHistoriesMatchIndependentModel(t *testing.T) {
	rng := rand.New(rand.NewSource(0x1995_2701))
	valid, invalid := 0, 0
	for index := 0; index < 768; index++ {
		var source string
		if index%2 == 0 {
			rootTag := "UL"
			if rng.Intn(2) == 0 {
				rootTag = "OL"
			}
			source = makeValidListSource(rng, rootTag)
		} else {
			length := rng.Intn(18)
			tokens := make([]string, length)
			for tokenIndex := range tokens {
				tokens[tokenIndex] = html2ListsTokens[rng.Intn(len(html2ListsTokens))]
			}
			source = html2ListsMarkerSource(tokens)
		}
		_, modelErr := html2ListsOracle(source)
		checkHTML2ListSource(t, source)
		if modelErr == nil {
			valid++
		} else {
			invalid++
		}
	}
	if valid == 0 || invalid == 0 {
		t.Fatalf("random histories missed an outcome: valid=%d invalid=%d", valid, invalid)
	}
}

func makeValidListSource(rng *rand.Rand, rootTag string) string {
	var source strings.Builder
	source.WriteString(" \t<" + rootTag + ">\r\n")
	fragments := []string{"alpha", "é🛰️", " ", "\t", "\r\n", "\r", "&lt;", "&amp;lt;", "&unknown;", string([]byte{0xff, 0x80})}
	items := 1 + rng.Intn(8)
	for itemIndex := 0; itemIndex < items; itemIndex++ {
		source.WriteString("<LI>")
		for textPart := 0; textPart < rng.Intn(5); textPart++ {
			source.WriteString(fragments[rng.Intn(len(fragments))])
		}
		if rng.Intn(2) == 0 {
			source.WriteString("</LI> \t\r\n")
		}
	}
	source.WriteString("</" + rootTag + ">\f\r")
	return source.String()
}

func TestHTML2ListsSeededConstructiveTreesAndLIEndOmission(t *testing.T) {
	rng := rand.New(rand.NewSource(0x1995_2702))
	for index := 0; index < 768; index++ {
		rootTag := "UL"
		if rng.Intn(2) == 0 {
			rootTag = "OL"
		}
		source := makeValidListSource(rng, rootTag)
		want, wantErr := html2ListsOracle(source)
		if wantErr != nil {
			t.Fatalf("constructive generator made invalid source %q: %#v", source, wantErr)
		}
		checkHTML2ListsModel(t, source, want, nil)
		omitted := strings.ReplaceAll(source, "</LI> \t\r\n", "")
		omittedWant, omittedErr := html2ListsOracle(omitted)
		if omittedErr != nil || !reflect.DeepEqual(canonicalListModel(want), canonicalListModel(omittedWant)) {
			t.Fatalf("omitting explicit LI ends changed expected tree: %q", omitted)
		}
		checkHTML2ListsModel(t, omitted, omittedWant, nil)
	}
}

func TestHTML2ListsMutationControlsPinOptionalItemAndRequiredRootEnds(t *testing.T) {
	explicit := "<UL><LI>left</LI><LI>right</LI></UL>"
	omitted := strings.ReplaceAll(explicit, "</LI>", "")
	if omitted != "<UL><LI>left<LI>right</UL>" {
		t.Fatalf("unexpected omitted-end mutation %q", omitted)
	}
	checkHTML2ListSource(t, explicit)
	checkHTML2ListSource(t, omitted)

	mutations := []struct {
		source string
		kind   historicalweb.HTML2ListsErrorKind
	}{
		{strings.TrimSuffix(omitted, "</UL>"), historicalweb.HTML2ListsUnclosedList},
		{strings.Replace(omitted, "</UL>", "</OL>", 1), historicalweb.HTML2ListsMismatchedListEnd},
		{omitted + "<UL><LI>third</LI></UL>", historicalweb.HTML2ListsMultipleRoots},
		{omitted + "</LI>", historicalweb.HTML2ListsItemOutsideList},
	}
	for _, mutation := range mutations {
		want, modelErr := html2ListsOracle(mutation.source)
		if modelErr == nil || modelErr.kind != mutation.kind {
			t.Fatalf("mutation expected %q, got %#v", mutation.kind, modelErr)
		}
		checkHTML2ListsModel(t, mutation.source, want, modelErr)
	}
}

func TestHTML2ListsLargeFlatListAndLargeTextBoundaries(t *testing.T) {
	const itemCount = 30_000
	var source strings.Builder
	source.Grow(itemCount*len("<LI>x") + len("<UL></UL>"))
	source.WriteString("<UL>")
	for index := 0; index < itemCount; index++ {
		source.WriteString("<LI>x")
	}
	source.WriteString("</UL>")
	nodes, err := historicalweb.ParseHTML2Lists1995(source.String())
	if err != nil || len(nodes) != 1 {
		t.Fatalf("large list roots=%d error=%v", len(nodes), err)
	}
	root := nodes[0].(historicalweb.Element)
	if root.Tag != "ul" || len(root.Children) != itemCount {
		t.Fatalf("large list tag=%q items=%d", root.Tag, len(root.Children))
	}
	for _, index := range []int{0, itemCount / 2, itemCount - 1} {
		item := root.Children[index].(historicalweb.Element)
		if item.Tag != "li" || len(item.Children) != 1 || item.Children[0].(historicalweb.TextNode).Text != "x" {
			t.Fatalf("large list item %d has incorrect content", index)
		}
	}

	largeText := strings.Repeat("z", 1<<20)
	large, err := historicalweb.ParseHTML2Lists1995("<OL><LI>" + largeText + "</OL>")
	if err != nil {
		t.Fatal(err)
	}
	largeItem := large[0].(historicalweb.Element).Children[0].(historicalweb.Element)
	if got := largeItem.Children[0].(historicalweb.TextNode).Text; got != largeText {
		t.Fatal("large unterminated LI text mismatch")
	}
	if partial, err := historicalweb.ParseHTML2Lists1995("<UL><LI>x"); partial != nil {
		t.Fatalf("unclosed root leaked partial tree: %#v", actualTree(partial))
	} else {
		var typed *historicalweb.HTML2ListsError
		if !errors.As(err, &typed) || typed.Kind != historicalweb.HTML2ListsUnclosedList || typed.Offset != len("<UL><LI>x") {
			t.Fatalf("unclosed root got %v, want unclosed list at EOF", err)
		}
	}
}

func FuzzHTML2ListsTokenWords(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {0, 4, 4}, {2, 4, 1}, {2, 5, 3}, {0, 4, 6, 4, 7}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 1024 {
			data = data[:1024]
		}
		tokens := make([]string, len(data))
		for index, value := range data {
			tokens[index] = html2ListsTokens[int(value)%len(html2ListsTokens)]
		}
		checkHTML2ListSource(t, html2ListsMarkerSource(tokens))
	})
}

func FuzzHTML2ListsRawSource(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("<UL><LI>x</LI></UL>"), []byte("<OL><LI>a<LI>b</OL>"),
		[]byte("<UL><LI class=x>"), []byte("<!--<UL><LI>x</LI></UL>-->"),
		[]byte("<UL><LI>\xff\x80\r\n&amp;lt;</LI></UL>"),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 1024 {
			data = data[:1024]
		}
		checkHTML2ListSource(t, string(data))
	})
}

func FuzzHTML2ListsConstructedText(f *testing.F) {
	for _, seed := range [][]byte{{}, []byte("plain text"), {0xff, 0x80, '<', '&', '\r', '\n'}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, payload []byte) {
		if len(payload) > 1024 {
			payload = payload[:1024]
		}
		var encoded strings.Builder
		for _, value := range payload {
			switch value {
			case '<':
				encoded.WriteString("&lt;")
			case '&':
				encoded.WriteString("&amp;")
			default:
				encoded.WriteByte(value)
			}
		}
		source := "<UL><LI>" + encoded.String() + "</LI></UL>"
		want, wantErr := html2ListsOracle(source)
		if wantErr != nil {
			t.Fatalf("constructed text unexpectedly invalid: %#v", wantErr)
		}
		checkHTML2ListsModel(t, source, want, nil)
	})
}

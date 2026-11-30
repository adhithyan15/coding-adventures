package historicalweb_test

import (
	"encoding/json"
	"errors"
	"math/rand"
	"reflect"
	"strings"
	"testing"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

const (
	shellUnsupported  = "unsupported markup"
	shellOutsideText  = "text outside TITLE or BODY"
	shellTransition   = "invalid shell transition"
	shellMissingTitle = "TITLE is required and must close explicitly"
)

type shellModelError struct {
	kind   string
	offset int
}

type shellTag struct {
	spelling string
	name     string
	closing  bool
}

var shellTags = [...]shellTag{
	{"<HTML>", "html", false}, {"</HTML>", "html", true},
	{"<HEAD>", "head", false}, {"</HEAD>", "head", true},
	{"<TITLE>", "title", false}, {"</TITLE>", "title", true},
	{"<BODY>", "body", false}, {"</BODY>", "body", true},
}

func shellSpaceModel(value byte) bool {
	return value == ' ' || value == '\t' || value == '\n' || value == '\r' || value == '\f'
}

func shellTagAtModel(source string, opening int) (shellTag, int, bool) {
	for _, tag := range shellTags {
		end := opening + len(tag.spelling)
		if end <= len(source) && shellASCIIEqualFoldOracle(source[opening:end], tag.spelling) {
			return tag, end, true
		}
	}
	return shellTag{}, opening, false
}

func shellASCIIEqualFoldOracle(a, b string) bool {
	if len(a) != len(b) {
		return false
	}
	for index := range a {
		left, right := a[index], b[index]
		if left >= 'A' && left <= 'Z' {
			left += 'a' - 'A'
		}
		if right >= 'A' && right <= 'Z' {
			right += 'a' - 'A'
		}
		if left != right {
			return false
		}
	}
	return true
}

func shellAppendTextModel(output *strings.Builder, text string) {
	for cursor := 0; cursor < len(text); {
		switch {
		case text[cursor] == '\r' && cursor+1 < len(text) && text[cursor+1] == '\n':
			output.WriteByte('\n')
			cursor += 2
		case strings.HasPrefix(text[cursor:], "&lt;"):
			output.WriteByte('<')
			cursor += 4
		case strings.HasPrefix(text[cursor:], "&gt;"):
			output.WriteByte('>')
			cursor += 4
		case strings.HasPrefix(text[cursor:], "&amp;"):
			output.WriteByte('&')
			cursor += 5
		default:
			output.WriteByte(text[cursor])
			cursor++
		}
	}
}

func firstShellTextByteModel(text string) int {
	for index := 0; index < len(text); index++ {
		if !shellSpaceModel(text[index]) {
			return index
		}
	}
	return -1
}

func shellOnlySpaceModel(text string) (int, bool) {
	for index := 0; index < len(text); index++ {
		if !shellSpaceModel(text[index]) {
			return index, false
		}
	}
	return 0, true
}

// html2DocumentShellOracle is a byte scanner and shell state model independent
// of the production parser and its helpers. Its offsets count original bytes.
func html2DocumentShellOracle(source string) ([]any, *shellModelError) {
	const (
		beforeTitle = iota
		inTitle
		afterTitle
		inBody
		afterBody
		afterHTML
	)
	state := beforeTitle
	htmlStarted, htmlClosed := false, false
	headStarted, headEnded := false, false
	titleStarted, titleClosed := false, false
	bodyStarted := false
	shellTagSeen := false
	var titleText, bodyText strings.Builder

	for cursor := 0; cursor < len(source); {
		relative := strings.IndexByte(source[cursor:], '<')
		opening := len(source)
		if relative >= 0 {
			opening = cursor + relative
		}
		text := source[cursor:opening]
		switch state {
		case beforeTitle:
			if index, onlySpace := shellOnlySpaceModel(text); !onlySpace {
				return nil, &shellModelError{shellOutsideText, cursor + index}
			}
		case inTitle:
			shellAppendTextModel(&titleText, text)
		case afterTitle:
			if first := firstShellTextByteModel(text); first >= 0 {
				state = inBody
				bodyStarted = true
				shellAppendTextModel(&bodyText, text[first:])
			}
		case inBody:
			shellAppendTextModel(&bodyText, text)
		case afterBody, afterHTML:
			if index, onlySpace := shellOnlySpaceModel(text); !onlySpace {
				return nil, &shellModelError{shellOutsideText, cursor + index}
			}
		}
		if opening == len(source) {
			cursor = len(source)
			break
		}

		tag, end, ok := shellTagAtModel(source, opening)
		if !ok {
			return nil, &shellModelError{shellUnsupported, opening}
		}
		badTransition := func() ([]any, *shellModelError) {
			return nil, &shellModelError{shellTransition, opening}
		}
		switch tag.name {
		case "html":
			if tag.closing {
				if htmlClosed || !titleClosed || !(state == afterTitle || state == inBody || state == afterBody) {
					return badTransition()
				}
				htmlClosed = true
				state = afterHTML
			} else {
				if state != beforeTitle || shellTagSeen || htmlStarted || htmlClosed {
					return badTransition()
				}
				htmlStarted = true
				shellTagSeen = true
			}
		case "head":
			if tag.closing {
				if state != afterTitle || headEnded || bodyStarted {
					return badTransition()
				}
				headEnded = true
				shellTagSeen = true
			} else {
				if state != beforeTitle || headStarted || headEnded {
					return badTransition()
				}
				headStarted = true
				shellTagSeen = true
			}
		case "title":
			if tag.closing {
				if state != inTitle {
					return badTransition()
				}
				state = afterTitle
				titleClosed = true
			} else {
				if state != beforeTitle || titleStarted {
					return badTransition()
				}
				state = inTitle
				titleStarted = true
				shellTagSeen = true
			}
		case "body":
			if tag.closing {
				if state == afterTitle && !bodyStarted {
					bodyStarted = true
					state = afterBody
				} else if state == inBody && bodyStarted {
					state = afterBody
				} else {
					return badTransition()
				}
			} else {
				if state != afterTitle || bodyStarted {
					return badTransition()
				}
				bodyStarted = true
				state = inBody
			}
		}
		cursor = end
	}

	if !titleStarted || !titleClosed || state == inTitle {
		return nil, &shellModelError{shellMissingTitle, len(source)}
	}
	textChild := func(text string) []any {
		if text == "" {
			return []any{}
		}
		return []any{text}
	}
	element := func(tag string, children []any) map[string]any {
		return map[string]any{
			"tag": tag, "attributes": map[string]any{}, "children": children,
		}
	}
	title := element("title", textChild(titleText.String()))
	head := element("head", []any{title})
	body := element("body", textChild(bodyText.String()))
	root := element("html", []any{head, body})
	return []any{root}, nil
}

type html2DocumentShellFixture struct {
	Format     string                       `json:"format"`
	Profile    string                       `json:"profile"`
	Positive   []html2DocumentShellPositive `json:"positive"`
	Negative   []html2DocumentShellNegative `json:"negative"`
	TypeErrors []json.RawMessage            `json:"type_errors"`
}

type html2DocumentShellPositive struct {
	ID     string `json:"id"`
	Source string `json:"source"`
	Title  string `json:"title"`
	Body   string `json:"body"`
}

type html2DocumentShellNegative struct {
	ID     string `json:"id"`
	Source string `json:"source"`
}

func loadHTML2DocumentShellFixture(t *testing.T) html2DocumentShellFixture {
	t.Helper()
	var fixture html2DocumentShellFixture
	readFixtureJSON(t, "../../../specs/fixtures/historical-web-html2-document-shell-v1/vectors.json", &fixture)
	return fixture
}

func shellFixtureTree(titleText, bodyText string) []any {
	textNode := func(value string) []any {
		if value == "" {
			return []any{}
		}
		return []any{value}
	}
	element := func(tag string, children []any) map[string]any {
		return map[string]any{"tag": tag, "attributes": map[string]any{}, "children": children}
	}
	return []any{element("html", []any{
		element("head", []any{element("title", textNode(titleText))}),
		element("body", textNode(bodyText)),
	})}
}

func checkDocumentShellSource(t *testing.T, source string) {
	t.Helper()
	wantTree, wantError := html2DocumentShellOracle(source)
	got, err := historicalweb.ParseHTML2DocumentShell1995(source)
	if wantError != nil {
		if got != nil {
			t.Fatalf("error returned partial document tree: %#v", actualTree(got))
		}
		var typed *historicalweb.HTML2DocumentShellError
		if !errors.As(err, &typed) {
			t.Fatalf("expected typed shell error, got %T %v", err, err)
		}
		if string(typed.Kind) != wantError.kind || typed.Offset != wantError.offset {
			t.Fatalf("error got (%q,%d), want (%q,%d)", typed.Kind, typed.Offset, wantError.kind, wantError.offset)
		}
		return
	}
	if err != nil {
		t.Fatalf("unexpected shell parse error for bytes % x: %v", []byte(source), err)
	}
	if !reflect.DeepEqual(actualTree(got), wantTree) {
		t.Fatalf("shell tree mismatch for bytes % x: got %#v want %#v", []byte(source), actualTree(got), wantTree)
	}
}

func TestHTML2DocumentShellReplaysSharedPythonVectors(t *testing.T) {
	fixture := loadHTML2DocumentShellFixture(t)
	if fixture.Format != "historical-web-html2-document-shell-v1" || fixture.Profile != "html2-document-shell-1995" {
		t.Fatalf("unexpected fixture identity %q %q", fixture.Format, fixture.Profile)
	}
	if len(fixture.Positive) != 20 || len(fixture.Negative) != 35 {
		t.Fatalf("fixture counts changed: positive=%d negative=%d", len(fixture.Positive), len(fixture.Negative))
	}
	for _, vector := range fixture.Positive {
		vector := vector
		t.Run("valid/"+vector.ID, func(t *testing.T) {
			checkDocumentShellSource(t, vector.Source)
			got, err := historicalweb.ParseHTML2DocumentShell1995(vector.Source)
			if err != nil {
				t.Fatal(err)
			}
			want := shellFixtureTree(vector.Title, vector.Body)
			if !reflect.DeepEqual(actualTree(got), want) {
				t.Fatalf("fixture field mismatch: got %#v want %#v", actualTree(got), want)
			}
		})
	}
	for _, vector := range fixture.Negative {
		vector := vector
		t.Run("invalid/"+vector.ID, func(t *testing.T) {
			checkDocumentShellSource(t, vector.Source)
		})
	}
}

func shellOptionalVariant(htmlStart, htmlEnd, headStart, headEnd, bodyStart, bodyEnd bool) string {
	var source strings.Builder
	if htmlStart {
		source.WriteString("<HTML>")
	}
	if headStart {
		source.WriteString("<HEAD>")
	}
	source.WriteString("<TITLE>#title#</TITLE>")
	if headEnd {
		source.WriteString("</HEAD>")
	}
	if bodyStart {
		source.WriteString("<BODY>")
	}
	source.WriteString("%body%")
	if bodyEnd {
		source.WriteString("</BODY>")
	}
	if htmlEnd {
		source.WriteString("</HTML>")
	}
	return source.String()
}

func TestHTML2DocumentShellAll64OptionalStartEndVariants(t *testing.T) {
	cases := 0
	for mask := 0; mask < 1<<6; mask++ {
		flags := [6]bool{}
		for bit := range flags {
			flags[bit] = mask&(1<<bit) != 0
		}
		source := shellOptionalVariant(flags[0], flags[1], flags[2], flags[3], flags[4], flags[5])
		checkDocumentShellSource(t, source)
		cases++
	}
	if cases != 64 {
		t.Fatalf("checked %d optional shell variants, want 64", cases)
	}
}

func shellWord(value, length int, tokens []string) string {
	var source strings.Builder
	for index := 0; index < length; index++ {
		source.WriteString(tokens[value%len(tokens)])
		value /= len(tokens)
	}
	return source.String()
}

func TestHTML2DocumentShellExhaustiveShortTagAndByteTokenWords(t *testing.T) {
	tokens := []string{"<HTML>", "</HTML>", "<HEAD>", "</HEAD>", "<TITLE>", "</TITLE>", "<BODY>", "</BODY>", "x", " ", "<Q>"}
	cases := 0
	for length, end := 0, 1; length <= 5; length++ {
		for value := 0; value < end; value++ {
			checkDocumentShellSource(t, shellWord(value, length, tokens))
			cases++
		}
		end *= len(tokens)
	}
	want := 0
	for power := 0; power <= 5; power++ {
		want += integerPower(len(tokens), power)
	}
	if cases != want {
		t.Fatalf("enumerated %d shell token words, want %d", cases, want)
	}
}

func integerPower(base, exponent int) int {
	result := 1
	for index := 0; index < exponent; index++ {
		result *= base
	}
	return result
}

func TestHTML2DocumentShellExhaustiveByteTextAndOriginalOffsets(t *testing.T) {
	checkedTitle, checkedBody, checkedOutside := 0, 0, 0
	for octet := 0; octet < 256; octet++ {
		value := string([]byte{byte(octet)})
		checkDocumentShellSource(t, "<TITLE>"+value+"</TITLE>")
		checkedTitle++
		checkDocumentShellSource(t, "<TITLE>T</TITLE><BODY>"+value+"</BODY>")
		checkedBody++
		checkDocumentShellSource(t, value+"<TITLE>T</TITLE>")
		checkedOutside++
	}
	if checkedTitle != 256 || checkedBody != 256 || checkedOutside != 256 {
		t.Fatalf("byte matrix counts title=%d body=%d outside=%d", checkedTitle, checkedBody, checkedOutside)
	}

	checkedPairs := 0
	for first := 0; first < 256; first++ {
		for second := 0; second < 256; second++ {
			text := string([]byte{byte(first), byte(second)})
			checkDocumentShellSource(t, "<TITLE>"+text+"</TITLE><BODY>"+text+"</BODY>")
			checkedPairs++
		}
	}
	if checkedPairs != 256*256 {
		t.Fatalf("checked %d arbitrary byte pairs, want 65536", checkedPairs)
	}
}

func TestHTML2DocumentShellOriginalByteOffsetsAndOnePassText(t *testing.T) {
	for _, source := range []string{
		"<TITLE>é\r\n\xff</TITLE><BODY>🛰️\r\n\x80</BODY>",
		"<TITLE>&amp;lt; &lt; &gt; &unknown;</TITLE><BODY>&amp;amp; &lt;BODY&gt;</BODY>",
		"\r\n\t<TITLE>title</TITLE>\f<BODY> \tbody \r </BODY>\r\n",
		"<TITLE>T</TITLE> \t\nbody \xff",
	} {
		checkDocumentShellSource(t, source)
	}
	checks := []struct {
		source string
		kind   string
		offset int
	}{
		{"\r\n\té<TITLE>T</TITLE>", shellOutsideText, len("\r\n\t")},
		{"<TITLE>é\r\n< Q></TITLE>", shellUnsupported, len("<TITLE>é\r\n")},
		{"<TITLE>T</TITLE>abc</HEAD>", shellTransition, len("<TITLE>T</TITLE>abc")},
		{"<TITLE>é\r\nopen", shellMissingTitle, len("<TITLE>é\r\nopen")},
		{"<TITLE>T</TITLE></HTML>\xff", shellOutsideText, len("<TITLE>T</TITLE></HTML>")},
	}
	for _, test := range checks {
		_, err := historicalweb.ParseHTML2DocumentShell1995(test.source)
		var typed *historicalweb.HTML2DocumentShellError
		if !errors.As(err, &typed) || string(typed.Kind) != test.kind || typed.Offset != test.offset {
			t.Errorf("bytes % x got %#v, want (%q,%d)", []byte(test.source), typed, test.kind, test.offset)
		}
	}
}

func TestHTML2DocumentShellGeneratedValidAndInvalidProperties(t *testing.T) {
	rng := rand.New(rand.NewSource(0x485745423332))
	fragments := []string{"alpha", "é", "🛰️", "\xff\x80", "\r\n", "\r", "&lt;", "&amp;lt;", "&unknown;", " \t"}
	for index := 0; index < 512; index++ {
		flags := [6]bool{}
		for bit := range flags {
			flags[bit] = rng.Intn(2) == 0
		}
		source := shellOptionalVariant(flags[0], flags[1], flags[2], flags[3], flags[4], flags[5])
		// Replace the fixed title/body markers with deterministic mixed bytes.
		title := fragments[rng.Intn(len(fragments))]
		body := fragments[rng.Intn(len(fragments))]
		source = strings.Replace(source, "#title#", title, 1)
		source = strings.Replace(source, "%body%", body, 1)
		checkDocumentShellSource(t, source)
	}
	for index := 0; index < 512; index++ {
		length := rng.Intn(40)
		var source strings.Builder
		for range length {
			value := byte(rng.Intn(256))
			source.WriteByte(value)
		}
		checkDocumentShellSource(t, source.String())
	}
}

func TestHTML2DocumentShellLargeTextAndRepeatedTransitionsAreBounded(t *testing.T) {
	large := strings.Repeat("z", 1<<20)
	source := "<TITLE>" + large + "</TITLE><BODY>" + large + "</BODY>"
	nodes, err := historicalweb.ParseHTML2DocumentShell1995(source)
	if err != nil || len(nodes) != 1 {
		t.Fatalf("large document result=%d err=%v", len(nodes), err)
	}
	if !reflect.DeepEqual(actualTree(nodes), func() []any {
		want, modelErr := html2DocumentShellOracle(source)
		if modelErr != nil {
			t.Fatal(modelErr)
		}
		return want
	}()) {
		t.Fatal("large title/body bytes were not preserved")
	}
	for _, source := range []string{
		"<TITLE>T</TITLE><BODY>x</BODY><BODY>y</BODY>",
		"<HTML><HEAD><TITLE>T</TITLE></HEAD><BODY>x</BODY></HTML>",
		"<TITLE>T</TITLE><BODY>x</BODY></HTML>",
	} {
		checkDocumentShellSource(t, source)
	}
}

var html2DocumentShellTokens = []string{
	"<HTML>", "</HTML>", "<HEAD>", "</HEAD>",
	"<TITLE>", "</TITLE>", "<BODY>", "</BODY>", "x", " ", "<Q>",
}

func FuzzHTML2DocumentShellMarkerWords(f *testing.F) {
	for _, seed := range [][]byte{
		{}, {0}, {4, 8, 5}, {0, 2, 4, 5, 3, 6, 8, 7, 1},
		{4, 5, 6, 8, 7}, {8, 4, 8, 5}, {4, 5, 1},
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 64 {
			t.Skip()
		}
		var source strings.Builder
		for _, value := range data {
			source.WriteString(html2DocumentShellTokens[int(value)%len(html2DocumentShellTokens)])
		}
		checkDocumentShellSource(t, source.String())
	})
}

func FuzzHTML2DocumentShellRawSource(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("<TITLE>x</TITLE>"),
		[]byte("<HTML><HEAD><TITLE>T</TITLE></HEAD><BODY>B</BODY></HTML>"),
		[]byte("<TITLE><Q>"),
		[]byte("<TITLE>open"),
		[]byte("<TITLE>é\r\n\xff</TITLE><BODY>&amp;lt;</BODY>"),
		[]byte{0xff, 0x80, '<', 'T', 'I', 'T', 'L', 'E', '>', 'x', '<', '/', 'T', 'I', 'T', 'L', 'E', '>'},
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 4096 {
			t.Skip()
		}
		checkDocumentShellSource(t, string(data))
	})
}

func TestHTML2DocumentShellNoPartialOutputOnLateFailure(t *testing.T) {
	source := "<TITLE>done</TITLE><BODY>complete</BODY></BODY>"
	nodes, err := historicalweb.ParseHTML2DocumentShell1995(source)
	var typed *historicalweb.HTML2DocumentShellError
	if nodes != nil || !errors.As(err, &typed) || string(typed.Kind) != shellTransition || typed.Offset != len("<TITLE>done</TITLE><BODY>complete</BODY>") {
		t.Fatalf("late failure returned %#v, %#v", nodes, err)
	}
}

func TestHTML2DocumentShellSharedHWEB00BehaviorRemainsSeparate(t *testing.T) {
	legacy, err := historicalweb.ParseHTMLTags1992("<TITLE>Old</TITLE>")
	if err != nil || len(legacy) != 1 {
		t.Fatalf("legacy parser changed: nodes=%d err=%v", len(legacy), err)
	}
	if _, err := historicalweb.ParseHTML2DocumentShell1995("<TITLE>Old</TITLE>"); err != nil {
		t.Fatalf("HTML2 shell should accept a minimal title document: %v", err)
	}
}

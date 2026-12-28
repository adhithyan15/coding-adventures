// kernel_test.go — the Kernel section: the dump reader, the pages and --check.

package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"testing"
	"testing/fstest"
)

// dump joins lines, TAB separating the fields written here as "|".
func dump(lines ...string) string {
	return strings.ReplaceAll(strings.Join(lines, "\n"), "|", "\t") + "\n"
}

var goodRoster = dump("mosaic-kernel-roster|1", "primitive|HostButton", "end")

var goodDump = dump(
	"mosaic-kernel-dump|1",
	"primitive|HostButton|Button",
	"story|enabled|Enabled",
	"case|Authored name",
	"input|4|Save",
	"node|0|group|-||-|-",
	"node|1|button|authored|Save|-|invoke:irreversible,focus:safe",
	"say|Save, button",
	"summary|2|1|0",
	"endcase",
	"case|Refused one",
	"input|9|Save \\u{202e}x",
	"refused|a name cannot hold a control or override (byte 5)",
	"endcase",
	"endstory",
	"end",
)

func kernelFixture(roster, button string) fstest.MapFS {
	return fstest.MapFS{
		kernelRosterFile:   {Data: []byte(roster)},
		"HostButton.kdump": {Data: []byte(button)},
	}
}

func reasonOf(t *testing.T, err error) kernelReason {
	t.Helper()
	var typed *kernelDumpError
	if !errors.As(err, &typed) {
		t.Fatalf("error %v is not a *kernelDumpError", err)
	}
	return typed.Reason
}

func TestAGoodBookLoads(t *testing.T) {
	book, err := loadKernelBook(kernelFixture(goodRoster, goodDump))
	if err != nil {
		t.Fatal(err)
	}
	p, story, ok := book.find("HostButton", "enabled")
	if !ok || p.Title != "Button" || len(story.Cases) != 2 || book.storyCount() != 1 {
		t.Fatalf("unexpected book: %+v", book)
	}
	mounted, refused := story.Cases[0], story.Cases[1]
	if len(mounted.Nodes) != 2 || mounted.Nodes[1].Name != "Save" || mounted.Said[0] != "Save, button" || len(mounted.Findings) != 0 {
		t.Fatalf("unexpected case: %+v", mounted)
	}
	if refused.Input != "Save \u202ex" || refused.Refused == "" || len(refused.Nodes) != 0 {
		t.Fatalf("unexpected refused case: %+v", refused)
	}
}

// The committed files, as main embeds them: the four stories UI97 asks of the
// pilot button.
func TestTheEmbeddedBookIsCompleteAndHasThePilotStories(t *testing.T) {
	book, err := loadKernelBook(embeddedKernel())
	if err != nil {
		t.Fatal(err)
	}
	for _, id := range []string{"enabled", "disabled", "long-name", "hostile-name"} {
		if _, _, ok := book.find("HostButton", id); !ok {
			t.Errorf("missing story %s", id)
		}
	}
}

func TestEveryCutOfAGoodFileIsATypedError(t *testing.T) {
	for name, whole := range map[string]string{"HostButton.kdump": goodDump, kernelRosterFile: goodRoster} {
		for cut := 0; cut < len(whole); cut++ {
			roster, button := goodRoster, goodDump
			if name == kernelRosterFile {
				roster = whole[:cut]
			} else {
				button = whole[:cut]
			}
			_, err := loadKernelBook(kernelFixture(roster, button))
			if err == nil {
				t.Fatalf("%s cut at %d loaded", name, cut)
			}
			reasonOf(t, err)
		}
	}
}

func TestBadDumpsAreTypedErrorsThatQuoteNothing(t *testing.T) {
	const marker = "<script>marker</script>"
	replace := func(old, new string) string { return strings.Replace(goodDump, old, new, 1) }
	tab := func(s string) string { return strings.ReplaceAll(s, "|", "\t") }
	cases := map[string]struct {
		dump string
		want kernelReason
	}{
		"empty":                {"", reasonTruncated},
		"wrong version":        {replace("mosaic-kernel-dump\t1", "mosaic-kernel-dump\t2"), reasonVersion},
		"wrong kind":           {goodRoster, reasonVersion},
		"other primitive":      {replace("primitive\tHostButton", "primitive\tOther"), reasonSyntax},
		"markup as a keyword":  {replace("story\t", marker+"\t"), reasonSyntax},
		"story id is a path":   {replace("story\tenabled", "story\t../../etc"), reasonSyntax},
		"story id with a dot":  {replace("story\tenabled", "story\ta.b"), reasonSyntax},
		"role is markup":       {replace("node\t1\tbutton", tab("node|1|<b>")), reasonSyntax},
		"name without origin":  {replace(tab("-||-|-"), tab("-|x|-|-")), reasonSyntax},
		"raw control byte":     {replace("say\tSave", "say\t\x1bSave"), reasonNotASCII},
		"raw non-ASCII":        {replace("say\tSave", "say\tSav\u00e9"), reasonNotASCII},
		"carriage return":      {strings.ReplaceAll(goodDump, "\n", "\r\n"), reasonNotASCII},
		"unknown escape":       {replace("say\tSave", `say`+"\t"+`\n`), reasonEscape},
		"lone backslash":       {replace("say\tSave, button", "say\tSave\\"), reasonEscape},
		"open escape":          {replace("say\tSave", "say\t\\u{41"), reasonEscape},
		"empty escape":         {replace("say\tSave", "say\t\\u{}"), reasonEscape},
		"long escape":          {replace("say\tSave", "say\t\\u{0000041}"), reasonEscape},
		"surrogate":            {replace("say\tSave", "say\t\\u{d800}"), reasonEscape},
		"past Unicode":         {replace("say\tSave", "say\t\\u{110000}"), reasonEscape},
		"signed escape":        {replace("say\tSave", "say\t\\u{+41}"), reasonEscape},
		"wrong count":          {replace("summary\t2\t1\t0", "summary\t2\t1\t1"), reasonCount},
		"no summary":           {replace("summary\t2\t1\t0\n", ""), reasonTruncated},
		"finding off the end":  {replace("summary\t2\t1\t0", tab("finding|unnamed|2")), reasonSyntax},
		"refused and mounted":  {replace("say\tSave, button", "refused\tx"), reasonSyntax},
		"negative input size":  {replace("input\t4", "input\t-4"), reasonSyntax},
		"text after the end":   {goodDump + marker + "\n", reasonSyntax},
		"repeated story":       {replace("endstory\nend", tab("endstory\nstory|enabled|Again\nend")), reasonDuplicate},
		"no stories":           {dump("mosaic-kernel-dump|1", "primitive|HostButton|Button", "end"), reasonEmpty},
		"long field":           {replace("say\tSave, button", "say\t"+strings.Repeat("x", kernelMaxFieldBytes+1)), reasonFieldLong},
		"long line":            {replace("say\tSave, button", "say\t"+strings.Repeat("x", kernelMaxLineBytes)), reasonLineLong},
		"oversized file":       {goodDump + strings.Repeat("x", kernelMaxFileBytes), reasonTooLarge},
		"too many stories":     {manyStories(kernelMaxStories + 1), reasonTooMany},
		"too many said lines":  {replace("say\tSave, button\n", strings.Repeat("say\ta\n", kernelMaxSaid+1)), reasonTooMany},
		"too many nodes":       {replace("say\t", strings.Repeat(tab("node|1|group|-||-|-\n"), kernelMaxNodes)+"say\t"), reasonTooMany},
		"too many lines total": {manyLines(), reasonTooMany},
	}
	for name, tc := range cases {
		t.Run(name, func(t *testing.T) {
			book, err := loadKernelBook(kernelFixture(goodRoster, tc.dump))
			if err == nil {
				t.Fatal("loaded")
			}
			if got := reasonOf(t, err); got != tc.want {
				t.Errorf("reason %q, want %q (%v)", got, tc.want, err)
			}
			if strings.Contains(err.Error(), "marker") || strings.Contains(err.Error(), "etc") {
				t.Errorf("the error quotes the file: %v", err)
			}
			if len(book.Primitives) != 0 {
				t.Errorf("a refused file still produced an entry")
			}
		})
	}
}

func manyStories(n int) string {
	lines := []string{"mosaic-kernel-dump|1", "primitive|HostButton|Button"}
	for i := range n {
		lines = append(lines, "story|s"+string(rune('a'+i/26))+string(rune('a'+i%26))+"|S",
			"case|c", "input|0|", "refused|no", "endcase", "endstory")
	}
	return dump(append(lines, "end")...)
}

// Inside every per-item cap, but past the cap on lines.
func manyLines() string {
	lines := []string{"mosaic-kernel-dump|1", "primitive|HostButton|Button"}
	for i := range kernelMaxStories {
		lines = append(lines, "story|s"+string(rune('a'+i/26))+string(rune('a'+i%26))+"|S")
		for range kernelMaxCases {
			lines = append(lines, "case|c", "input|0|", "refused|no", "endcase")
		}
		lines = append(lines, "endstory")
	}
	return dump(append(lines, "end")...)
}

func TestBadRosters(t *testing.T) {
	for name, tc := range map[string]struct {
		roster string
		want   kernelReason
	}{
		"a path":      {dump("mosaic-kernel-roster|1", "primitive|../secret", "end"), reasonSyntax},
		"a separator": {dump("mosaic-kernel-roster|1", "primitive|a/b", "end"), reasonSyntax},
		"a backslash": {dump("mosaic-kernel-roster|1", `primitive|a\\b`, "end"), reasonSyntax},
		"absolute":    {dump("mosaic-kernel-roster|1", "primitive|/etc/passwd", "end"), reasonSyntax},
		"empty":       {dump("mosaic-kernel-roster|1", "end"), reasonEmpty},
		"repeated":    {dump("mosaic-kernel-roster|1", "primitive|A", "primitive|A", "end"), reasonDuplicate},
		"version":     {dump("mosaic-kernel-roster|9", "end"), reasonVersion},
	} {
		t.Run(name, func(t *testing.T) {
			fsys := &recordingFS{fsys: kernelFixture(tc.roster, goodDump)}
			_, err := loadKernelBook(fsys)
			if got := reasonOf(t, err); got != tc.want {
				t.Errorf("reason %q, want %q", got, tc.want)
			}
			// A bad roster opens nothing else.
			if len(fsys.opened) != 1 || fsys.opened[0] != kernelRosterFile {
				t.Errorf("opened %v", fsys.opened)
			}
		})
	}
}

// recordingFS notes what was asked for.
type recordingFS struct {
	fsys   fs.FS
	opened []string
}

func (r *recordingFS) Open(name string) (fs.File, error) {
	r.opened = append(r.opened, name)
	return r.fsys.Open(name)
}

// Path-like text in a dump is only ever text.
func TestPathsInsideADumpOpenNothing(t *testing.T) {
	hostile := strings.ReplaceAll(goodDump, "Save", "../../etc/passwd")
	fsys := &recordingFS{fsys: kernelFixture(goodRoster, hostile)}
	if _, err := loadKernelBook(fsys); err != nil {
		t.Fatal(err)
	}
	for _, name := range fsys.opened {
		if name != "." && name != kernelRosterFile && name != "HostButton.kdump" {
			t.Errorf("opened %q", name)
		}
	}
}

func TestARosterPrimitiveWithNoEntryAndAStrayFileAreProblems(t *testing.T) {
	roster := dump("mosaic-kernel-roster|1", "primitive|HostButton", "primitive|Text", "end")
	fsys := kernelFixture(roster, goodDump)
	fsys["Old.kdump"] = &fstest.MapFile{Data: []byte(goodDump)}
	book, err := loadKernelBook(fsys)
	if err == nil {
		t.Fatal("loaded")
	}
	for _, want := range []string{
		"kernel dump Text.kdump: " + string(reasonMissing),
		`kernel dump "Old.kdump": ` + string(reasonUnexpected),
	} {
		if !strings.Contains(err.Error(), want) {
			t.Errorf("error %q lacks %q", err, want)
		}
	}
	// What did load is still shown.
	if len(book.Primitives) != 1 {
		t.Errorf("entries: %d", len(book.Primitives))
	}
}

// --check, with its negative control: the same call on the same directory
// passes the Kernel step when complete (and then fails later, on the empty
// component catalogue), and fails at the Kernel step when an entry is gone.
func TestCheckFailsWhenARosterPrimitiveHasNoKernelEntry(t *testing.T) {
	complete := kernelFixture(goodRoster, goodDump)
	server := &Server{root: t.TempDir(), compilerPath: "unused", kernelFS: complete}
	_, err := server.checkStories(context.Background(), 1, "")
	if err == nil || strings.Contains(err.Error(), "Kernel") {
		t.Fatalf("a complete Kernel section must pass its step: %v", err)
	}

	delete(complete, "HostButton.kdump")
	_, err = server.checkStories(context.Background(), 1, "")
	if err == nil || !strings.Contains(err.Error(), "invalid MosaicBook Kernel section") ||
		reasonOf(t, err) != reasonMissing {
		t.Fatalf("a missing entry must fail --check: %v", err)
	}

	server.kernelFS = nil
	if _, err = server.checkStories(context.Background(), 1, ""); err == nil || reasonOf(t, err) != reasonUnreadable {
		t.Fatalf("no Kernel directory at all must fail closed: %v", err)
	}
}

func get(t *testing.T, s *Server, path string) *httptest.ResponseRecorder {
	t.Helper()
	w := httptest.NewRecorder()
	s.mux.ServeHTTP(w, httptest.NewRequest(http.MethodGet, path, nil))
	return w
}

func TestTheAPIListsTheKernelAndReportsProblems(t *testing.T) {
	s := newServer(t.TempDir(), "unused")
	s.loadKernel(kernelFixture(goodRoster, goodDump))
	var response struct {
		Primitives []struct {
			ID, Title string
			Stories   []struct{ ID, Title string }
		}
		Error string
	}
	if err := json.Unmarshal(get(t, s, "/api/kernel").Body.Bytes(), &response); err != nil {
		t.Fatal(err)
	}
	if len(response.Primitives) != 1 || response.Primitives[0].Stories[0].ID != "enabled" || response.Error != "" {
		t.Fatalf("unexpected response: %+v", response)
	}

	s.loadKernel(kernelFixture(goodRoster, "broken"))
	body := get(t, s, "/api/kernel").Body.String()
	if !strings.Contains(body, string(reasonTruncated)) || !strings.Contains(body, `"primitives": []`) {
		t.Fatalf("unexpected response: %s", body)
	}
}

func TestEveryStringOnThePageIsEscaped(t *testing.T) {
	const hostile = `<script>alert("x")</script>`
	const attr = `"><img src=x onerror=alert(1)>`
	// Every free-text field of the format carries markup.
	button := dump(
		"mosaic-kernel-dump|1",
		"primitive|HostButton|"+hostile,
		"story|enabled|"+attr,
		"case|"+hostile,
		"input|4|"+attr,
		"node|0|button|remote|"+hostile+"\\u{202e}\\u{a}|-|-",
		"say|"+attr+"\\u{202e}",
		"finding|unnamed|0",
		"summary|1|1|1",
		"endcase",
		"case|refused",
		"input|1|"+hostile,
		"refused|"+attr,
		"endcase",
		"endstory",
		"end",
	)
	s := newServer(t.TempDir(), "unused")
	s.loadKernel(kernelFixture(goodRoster, button))
	if s.kernelErr != nil {
		t.Fatal(s.kernelErr)
	}
	w := get(t, s, "/kernel/HostButton/enabled")
	body := w.Body.String()
	if w.Code != http.StatusOK {
		t.Fatalf("status %d", w.Code)
	}
	for _, raw := range []string{"<script", "<img", "\u202e"} {
		if strings.Contains(body, raw) {
			t.Errorf("raw %q reached the page", raw)
		}
	}
	for _, shown := range []string{"&lt;script&gt;", "&lt;img", `\u{202e}`, `\u{a}`, "<strong>unnamed</strong> at outline line 0"} {
		if !strings.Contains(body, shown) {
			t.Errorf("page lacks %q", shown)
		}
	}
	if csp := w.Header().Get("Content-Security-Policy"); !strings.HasPrefix(csp, "default-src 'none'") {
		t.Errorf("CSP %q", csp)
	}
	if w.Header().Get("X-Content-Type-Options") != "nosniff" {
		t.Error("no nosniff")
	}
}

func TestUnknownKernelStoriesAre404AndNotEchoed(t *testing.T) {
	s := newServer(t.TempDir(), "unused")
	s.loadKernel(embeddedKernel())
	for _, path := range []string{
		"/kernel/HostButton/nope",
		"/kernel/Nope/enabled",
		"/kernel/%3Cscript%3E/enabled",
		"/kernel/HostButton/..%2F..%2Fetc",
	} {
		w := get(t, s, path)
		if w.Code != http.StatusNotFound || strings.Contains(w.Body.String(), "script") {
			t.Errorf("%s: %d %q", path, w.Code, w.Body.String())
		}
	}
}

// PF02's cheap half. Widths are measured in a browser by hand; this stops the
// two things that make a phone layout impossible from coming back unnoticed.
func TestTheShellAndKernelPageKeepTheirNarrowScreenRules(t *testing.T) {
	s := newServer(t.TempDir(), "unused")
	s.loadKernel(embeddedKernel())
	shell := get(t, s, "/").Body.String()
	page := get(t, s, "/kernel/HostButton/long-name").Body.String()
	for _, body := range []string{shell, page} {
		if !strings.Contains(body, `content="width=device-width, initial-scale=1"`) {
			t.Error("no viewport meta")
		}
	}
	if !strings.Contains(shell, "@media (max-width: 640px)") || !strings.Contains(shell, "flex-direction: column; height: 100dvh") {
		t.Error("the shell lost its narrow layout")
	}
	if !strings.Contains(page, "overflow-wrap: anywhere") || strings.Contains(page, "overflow: hidden") {
		t.Error("the kernel page must wrap, not clip")
	}
}

// A heading's node line carries its level as a seventh field. Nothing else may.
func TestAHeadingLevelIsReadAndShownForHeadingsOnly(t *testing.T) {
	heading := func(node string) string {
		return dump("mosaic-kernel-dump|1", "primitive|Heading|Heading", "story|levels|Levels",
			"case|Level 2", "input|1|T", node, "say|T, heading, level 2",
			"summary|1|1|0", "endcase", "endstory", "end")
	}
	got, err := parseKernelDump("Heading.kdump", "Heading", []byte(heading("node|0|heading|authored|T|-|-|2")))
	if err != nil {
		t.Fatal(err)
	}
	if level := got.Stories[0].Cases[0].Nodes[0].Level; level != "2" {
		t.Fatalf("level = %q", level)
	}
	var page bytes.Buffer
	if err := kernelPageTemplate.Execute(&page, kernelPageData{got, got.Stories[0]}); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(page.String(), "<strong>heading</strong> level 2 named") {
		t.Fatalf("the level is not shown:\n%s", page.String())
	}
	for _, bad := range []string{
		"node|0|heading|authored|T|-|-|0",
		"node|0|heading|authored|T|-|-|4",
		"node|0|heading|authored|T|-|-|12",
		"node|0|heading|authored|T|-|-|",
		"node|0|text|authored|T|-|-|2",
		"node|0|heading|authored|T|-|-|2|2",
	} {
		_, err := parseKernelDump("Heading.kdump", "Heading", []byte(heading(bad)))
		if err == nil || reasonOf(t, err) != reasonSyntax {
			t.Errorf("%q: %v", bad, err)
		}
	}
}

// The committed Text and Heading entries say what the Rust tool wrote: the
// server must be able to show each of their stories.
func TestTheCommittedTextAndHeadingStoriesAreThere(t *testing.T) {
	book, err := loadKernelBook(embeddedKernel())
	if err != nil {
		t.Fatal(err)
	}
	for tag, stories := range map[string][]string{
		"Text":    {"plain", "empty", "long", "right-to-left", "hostile-marks"},
		"Heading": {"levels", "outline", "empty", "long", "hostile"},
	} {
		for _, id := range stories {
			if _, _, ok := book.find(tag, id); !ok {
				t.Errorf("no story %s/%s", tag, id)
			}
		}
	}
}

// The committed container entries (UI97 brick 5) load: reading order, a named
// group's start and end, the empty-container finding, 100 children and the
// deepest nest a kit builds (the recorder's root and 63 levels).
func TestTheCommittedContainerStoriesAreThere(t *testing.T) {
	book, err := loadKernelBook(embeddedKernel())
	if err != nil {
		t.Fatal(err)
	}
	for tag, ids := range map[string][]string{
		"Column": {"text", "children", "empty", "deep", "wide"},
		"Row":    {"mixed", "empty"},
		"Group":  {"named", "unnamed", "nested", "empty", "hostile-name"},
	} {
		for _, id := range ids {
			if _, _, ok := book.find(tag, id); !ok {
				t.Errorf("no story %s/%s", tag, id)
			}
		}
	}
	_, deep, _ := book.find("Column", "deep")
	atCap, over := deep.Cases[0], deep.Cases[1]
	if len(atCap.Nodes) != 64 || atCap.Nodes[63].Depth != 63 {
		t.Errorf("the deepest case has %d nodes", len(atCap.Nodes))
	}
	if over.Refused != "nested deeper than 63 levels" {
		t.Errorf("one over the cap: %q", over.Refused)
	}
	_, many, _ := book.find("Column", "children")
	if got := len(many.Cases[1].Said); got != 100 {
		t.Errorf("100 children said %d lines", got)
	}
	_, empty, _ := book.find("Group", "empty")
	c := empty.Cases[0]
	if len(c.Findings) != 1 || c.Findings[0].Problem != "empty-container" {
		t.Errorf("findings: %v", c.Findings)
	}
	want := []string{"Delivery address, group", "Delivery address, end of group"}
	if !slices.Equal(c.Said, want) {
		t.Errorf("said %v", c.Said)
	}
}

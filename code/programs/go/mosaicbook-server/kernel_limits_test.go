// kernel_limits_test.go — every cap at its limit and one past it, the version
// line, and the loader's and page's error branches.

package main

import (
	"errors"
	"io"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"strconv"
	"strings"
	"testing"
	"testing/fstest"
)

// tabbed is one line with "|" standing for TAB.
func tabbed(line string) string { return strings.ReplaceAll(line, "|", "\t") + "\n" }

func repeated(line string, n int) string { return strings.Repeat(tabbed(line), n) }

// oneStory wraps case text in a complete dump.
func oneStory(cases string) string {
	return dump("mosaic-kernel-dump|1", "primitive|HostButton|Button", "story|enabled|Enabled") +
		cases + dump("endstory", "end")
}

// screen is a mounted case: nodes, then said lines, then findings, counted.
func screen(nodes, said, findings int) string {
	return tabbed("case|c") + tabbed("input|0|") +
		repeated("node|0|group|-||-|-", nodes) +
		repeated("say|a", said) +
		repeated("finding|unnamed|-", findings) +
		tabbed("summary|"+strconv.Itoa(nodes)+"|"+strconv.Itoa(said)+"|"+strconv.Itoa(findings)) +
		tabbed("endcase")
}

const refusedCase = "case|c\ninput|0|\nrefused|no\nendcase\n"

func refusedCases(n int) string {
	return strings.Repeat(strings.ReplaceAll(refusedCase, "|", "\t"), n)
}

func numberedStories(n int) string {
	var b strings.Builder
	b.WriteString(dump("mosaic-kernel-dump|1", "primitive|HostButton|Button"))
	for i := range n {
		b.WriteString(tabbed("story|s"+strconv.Itoa(i)+"|S") + refusedCases(1) + tabbed("endstory"))
	}
	b.WriteString(tabbed("end"))
	return b.String()
}

// exactLines is a valid dump of 4037+said lines, inside every other cap.
func exactLines(total int) string {
	var b strings.Builder
	b.WriteString(dump("mosaic-kernel-dump|1", "primitive|HostButton|Button"))
	for i := range kernelMaxStories - 1 {
		b.WriteString(tabbed("story|s"+strconv.Itoa(i)+"|S") + refusedCases(kernelMaxCases) + tabbed("endstory"))
	}
	// 2 header lines, 31 stories of 130, then story, a case of 5+said,
	// endstory and end.
	said := total - 2 - 31*130 - 8
	b.WriteString(tabbed("story|last|S") + screen(1, said, 0) + dump("endstory", "end"))
	return b.String()
}

// sayLineOfBytes is a `say` line of exactly n bytes whose field still decodes
// inside the field cap: each \u{000001} is ten bytes of line for one of text.
func sayLineOfBytes(n int) string {
	line := "say\t" + strings.Repeat(`\u{000001}`, (n-4)/10)
	return line + strings.Repeat("a", n-len(line))
}

// list is a comma-or-colon word of n letters, as states and actions are.
func list(n int) string { return strings.Repeat("a", n) }

func TestEveryCapHoldsAtItsLimitAndRefusesOnePast(t *testing.T) {
	said := func(line string) string {
		return oneStory(strings.Replace(screen(1, 1, 0), "say\ta", line, 1))
	}
	node := func(depth, role, states, actions string) string {
		return oneStory(strings.Replace(screen(1, 0, 0), tabbed("node|0|group|-||-|-"),
			tabbed("node|"+depth+"|"+role+"|-||"+states+"|"+actions), 1))
	}
	storyID := func(id string) string {
		return strings.Replace(oneStory(refusedCases(1)), "story\tenabled", "story\t"+id, 1)
	}
	part := strings.Repeat("a", 32)
	cases := []struct {
		name          string
		at, past      string
		refusedReason kernelReason
	}{
		{"lines", exactLines(kernelMaxLines), exactLines(kernelMaxLines + 1), reasonTooMany},
		{"line bytes", said(sayLineOfBytes(kernelMaxLineBytes)), said(sayLineOfBytes(kernelMaxLineBytes + 1)), reasonLineLong},
		{"plain field", said("say\t" + strings.Repeat("x", kernelMaxFieldBytes)), said("say\t" + strings.Repeat("x", kernelMaxFieldBytes+1)), reasonFieldLong},
		{"escaped field", said("say\t" + strings.Repeat(`\u{e9}`, kernelMaxFieldBytes/2)), said("say\t" + strings.Repeat(`\u{e9}`, kernelMaxFieldBytes/2) + "x"), reasonFieldLong},
		{"escape digits", said("say\t\\u{000041}"), said("say\t\\u{0000041}"), reasonEscape},
		{"highest character", said("say\t\\u{10ffff}"), said("say\t\\u{110000}"), reasonEscape},
		{"stories", numberedStories(kernelMaxStories), numberedStories(kernelMaxStories + 1), reasonTooMany},
		{"cases", oneStory(refusedCases(kernelMaxCases)), oneStory(refusedCases(kernelMaxCases + 1)), reasonTooMany},
		{"nodes", oneStory(screen(kernelMaxNodes, 0, 0)), oneStory(screen(kernelMaxNodes+1, 0, 0)), reasonTooMany},
		{"said", oneStory(screen(1, kernelMaxSaid, 0)), oneStory(screen(1, kernelMaxSaid+1, 0)), reasonTooMany},
		{"findings", oneStory(screen(1, 0, kernelMaxFindings)), oneStory(screen(1, 0, kernelMaxFindings+1)), reasonTooMany},
		{"depth", node("63", "group", "-", "-"), node("64", "group", "-", "-"), reasonSyntax},
		{"role", node("0", list(64), "-", "-"), node("0", list(65), "-", "-"), reasonSyntax},
		{"states", node("0", "group", list(512), "-"), node("0", "group", list(513), "-"), reasonSyntax},
		{"actions", node("0", "group", "-", list(512)), node("0", "group", "-", list(513)), reasonSyntax},
		{"story id part", storyID(part), storyID(part + "a"), reasonSyntax},
		{"story id parts", storyID("a-b-c-d"), storyID("a-b-c-d-e"), reasonSyntax},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if _, err := loadKernelBook(kernelFixture(goodRoster, tc.at)); err != nil {
				t.Fatalf("at the limit: %v", err)
			}
			_, err := loadKernelBook(kernelFixture(goodRoster, tc.past))
			if err == nil {
				t.Fatal("one past the limit loaded")
			}
			if got := reasonOf(t, err); got != tc.refusedReason {
				t.Errorf("reason %q, want %q", got, tc.refusedReason)
			}
		})
	}
}

func TestTheFileSizeCapIsExact(t *testing.T) {
	for size, want := range map[int]kernelReason{kernelMaxFileBytes: "", kernelMaxFileBytes + 1: reasonTooLarge} {
		data, err := readKernelFile(fstest.MapFS{"f": {Data: make([]byte, size)}}, "f")
		if want == "" {
			if err != nil || len(data) != size {
				t.Errorf("%d bytes: %d read, %v", size, len(data), err)
			}
		} else if reasonOf(t, err) != want {
			t.Errorf("%d bytes: %v", size, err)
		}
	}
}

func TestTheRosterAndStrayCapsAreExact(t *testing.T) {
	book := func(n, strays int) (kernelBook, error) {
		fsys := fstest.MapFS{}
		roster := tabbed("mosaic-kernel-roster|1")
		for i := range n {
			tag := "P" + strconv.Itoa(i)
			roster += tabbed("primitive|" + tag)
			text := strings.Replace(goodDump, "HostButton", tag, 1)
			fsys[tag+kernelDumpSuffix] = &fstest.MapFile{Data: []byte(text)}
		}
		fsys[kernelRosterFile] = &fstest.MapFile{Data: []byte(roster + tabbed("end"))}
		for i := range strays {
			fsys["stray"+strconv.Itoa(i)] = &fstest.MapFile{}
		}
		return loadKernelBook(fsys)
	}
	if got, err := book(kernelMaxPrimitives, 0); err != nil || len(got.Primitives) != kernelMaxPrimitives {
		t.Fatalf("at the limit: %d, %v", len(got.Primitives), err)
	}
	if _, err := book(kernelMaxPrimitives+1, 0); err == nil || reasonOf(t, err) != reasonTooMany {
		t.Fatalf("past the limit: %v", err)
	}
	// However many stray files there are, the report stays bounded.
	for strays, reported := range map[int]int{kernelMaxPrimitives: kernelMaxPrimitives, kernelMaxPrimitives + 1: kernelMaxPrimitives} {
		_, err := book(1, strays)
		if err == nil || strings.Count(err.Error(), string(reasonUnexpected)) != reported {
			t.Errorf("%d strays: %v", strays, err)
		}
	}
	// A tag is at most 64 characters.
	for length, ok := range map[int]bool{64: true, 65: false} {
		_, err := parseKernelRoster([]byte(dump("mosaic-kernel-roster|1", "primitive|"+strings.Repeat("A", length), "end")))
		if (err == nil) != ok {
			t.Errorf("tag of %d: %v", length, err)
		}
	}
}

func TestOnlyVersionOneIsRead(t *testing.T) {
	for _, header := range []string{
		"mosaic-kernel-dump|0", "mosaic-kernel-dump|2", "mosaic-kernel-dump|01",
		"mosaic-kernel-dump|1.0", "mosaic-kernel-dump", "mosaic-kernel-dump|1|x",
		"mosaic-kernel-roster|1",
	} {
		text := strings.Replace(goodDump, tabbed("mosaic-kernel-dump|1"), tabbed(header), 1)
		if _, err := loadKernelBook(kernelFixture(goodRoster, text)); err == nil || reasonOf(t, err) != reasonVersion {
			t.Errorf("dump header %q: %v", header, err)
		}
	}
	for _, header := range []string{
		"mosaic-kernel-roster|2", "mosaic-kernel-roster", "mosaic-kernel-roster|1|x", "mosaic-kernel-dump|1",
	} {
		text := strings.Replace(goodRoster, tabbed("mosaic-kernel-roster|1"), tabbed(header), 1)
		if _, err := loadKernelBook(kernelFixture(text, goodDump)); err == nil || reasonOf(t, err) != reasonVersion {
			t.Errorf("roster header %q: %v", header, err)
		}
	}
}

func TestMisplacedLinesAreRefused(t *testing.T) {
	for name, tc := range map[string]struct {
		text string
		want kernelReason
	}{
		"a story with no case":     {oneStory(""), reasonEmpty},
		"not a case":               {oneStory(tabbed("say|a")), reasonSyntax},
		"a case with no title":     {oneStory(tabbed("case|")), reasonSyntax},
		"end inside a story":       {oneStory(tabbed("end")), reasonSyntax},
		"no input line":            {oneStory(tabbed("case|c") + tabbed("refused|no")), reasonSyntax},
		"size is not a number":     {oneStory(tabbed("case|c") + tabbed("input|x|y")), reasonSyntax},
		"empty refusal":            {oneStory(tabbed("case|c") + tabbed("input|0|") + tabbed("refused|")), reasonSyntax},
		"refused after a node":     {oneStory(tabbed("case|c") + tabbed("input|0|") + tabbed("node|0|group|-||-|-") + tabbed("refused|no")), reasonSyntax},
		"a node after speech":      {oneStory(tabbed("case|c") + tabbed("input|0|") + tabbed("say|a") + tabbed("node|0|group|-||-|-")), reasonSyntax},
		"speech after a finding":   {oneStory(tabbed("case|c") + tabbed("input|0|") + tabbed("finding|unnamed|-") + tabbed("say|a")), reasonSyntax},
		"a finding that is a word": {oneStory(tabbed("case|c") + tabbed("input|0|") + tabbed("finding|Bad|-")), reasonSyntax},
		"a finding at minus one":   {oneStory(tabbed("case|c") + tabbed("input|0|") + tabbed("node|0|group|-||-|-") + tabbed("finding|unnamed|-1")), reasonSyntax},
		"a screen with no node":    {oneStory(screen(0, 0, 0)), reasonCount},
		"no endcase":               {oneStory(strings.TrimSuffix(screen(1, 0, 0), tabbed("endcase"))), reasonSyntax},
		"negative depth":           {oneStory(strings.Replace(screen(1, 0, 0), "node\t0", "node\t-1", 1)), reasonSyntax},
	} {
		t.Run(name, func(t *testing.T) {
			_, err := loadKernelBook(kernelFixture(goodRoster, tc.text))
			if err == nil {
				t.Fatal("loaded")
			}
			if got := reasonOf(t, err); got != tc.want {
				t.Errorf("reason %q, want %q", got, tc.want)
			}
		})
	}
}

// failingFS fails to open, read or list one name.
type failingFS struct {
	files  fstest.MapFS
	open   string
	read   string
	noList bool
}

type failingFile struct{ fs.File }

func (failingFile) Read([]byte) (int, error) { return 0, io.ErrUnexpectedEOF }

func (f failingFS) Open(name string) (fs.File, error) {
	switch {
	case name == f.open || (name == "." && f.noList):
		return nil, fs.ErrPermission
	case name == f.read:
		file, err := f.files.Open(name)
		return failingFile{file}, err
	}
	return f.files.Open(name)
}

func TestAFileSystemThatFailsIsATypedError(t *testing.T) {
	files := kernelFixture(goodRoster, goodDump)
	for name, fsys := range map[string]failingFS{
		"cannot open the roster": {files: files, open: kernelRosterFile},
		"cannot read the roster": {files: files, read: kernelRosterFile},
		"cannot open a dump":     {files: files, open: "HostButton.kdump"},
		"cannot read a dump":     {files: files, read: "HostButton.kdump"},
		"cannot list":            {files: files, noList: true},
	} {
		t.Run(name, func(t *testing.T) {
			_, err := loadKernelBook(fsys)
			if err == nil || reasonOf(t, err) != reasonUnreadable {
				t.Fatalf("got %v", err)
			}
		})
	}
}

func TestAnErrorSaysTheFileTheLineAndTheReason(t *testing.T) {
	_, err := loadKernelBook(kernelFixture(goodRoster, strings.Replace(goodDump, "story\t", "tale\t", 1)))
	want := "kernel dump HostButton.kdump line 3: " + string(reasonSyntax)
	if err == nil || err.Error() != want {
		t.Fatalf("got %v, want %q", err, want)
	}
}

type failingRenderer struct{}

func (failingRenderer) Execute(w io.Writer, _ any) error {
	io.WriteString(w, "half a page") //nolint:errcheck
	return errors.New("broken")
}

func TestARenderFailureSendsNoPartOfThePage(t *testing.T) {
	w := httptest.NewRecorder()
	writeKernelPage(w, failingRenderer{}, kernelPageData{})
	if w.Code != http.StatusInternalServerError || strings.Contains(w.Body.String(), "half") {
		t.Fatalf("%d %q", w.Code, w.Body.String())
	}
}

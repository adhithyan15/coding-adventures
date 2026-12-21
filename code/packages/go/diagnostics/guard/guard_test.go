package guard_test

import (
	"errors"
	"io/fs"
	"reflect"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"
	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics/guard"
)

// # The guards' own negative controls
//
// Every check here runs on an in-memory tree, so each "bad" case is a
// planted fault the guard must catch: an fmt import, a sentence outside the
// catalog, a file that does not parse, a directory that is not there.

func file(src string) *fstest.MapFile { return &fstest.MapFile{Data: []byte(src)} }

var tree = fstest.MapFS{
	"a.go":          file("package p\n\nimport \"strconv\"\n\nvar _ = strconv.Itoa\n"),
	"b.go":          file("//go:build windows\n\npackage p\n\nimport (\n\tf \"fmt\"\n\t_ \"os\"\n)\n\nvar _ = f.Sprint\n"),
	"a_test.go":     file("package p\n\nimport \"fmt\"\n\nvar _ = fmt.Sprint(\"a test may say anything\")\n"),
	"notes.txt":     file("not go at all"),
	"messages.go":   file("package p\n\nvar english = []string{\"a sentence lives here\"}\n"),
	"tokens.go":     file("package p\n\nconst usage = \"tokens may hold one too\"\n"),
	"say.go":        file("package p\n\nvar a = \"read failed\"\nvar b = `raw  sentence`\nvar c = \"host-roots.json\"\nvar d = 'x'\n"),
	"sub/c.go":      file("package sub\n\nvar s = \"in a subdirectory\"\n"),
	"sub/tokens.go": file("package sub\n\nconst t = \"a token file anywhere\"\n"),
	"broken/x.go":   file("package broken\n\nfunc {\n"),
	"broken.go/y":   file("a directory whose name ends in .go is not a file"),
}

func TestShippedFiles(t *testing.T) {
	got, err := guard.ShippedFiles(tree)
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"a.go", "b.go", "messages.go", "say.go", "tokens.go"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ShippedFiles(.) = %q, want %q", got, want)
	}
	got, err = guard.ShippedFiles(tree, "sub", ".")
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != 7 || got[0] != "a.go" || got[4] != "sub/c.go" || got[6] != "tokens.go" {
		t.Errorf("ShippedFiles(sub, .) = %q", got)
	}
}

func TestShippedFilesMissingDirectoryFails(t *testing.T) {
	_, err := guard.ShippedFiles(tree, "nowhere")
	if !errors.Is(err, guard.ProblemUnlistable) || !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("err = %v", err)
	}
	if strings.Contains(err.Error(), "nowhere") {
		t.Errorf("Error() echoes the directory: %q", err)
	}
	var e *guard.Error
	if !errors.As(err, &e) || len(e.Fields) != 1 || e.Fields[0].Value != "nowhere" {
		t.Errorf("fields = %+v", e)
	}
}

func TestImportsOutside(t *testing.T) {
	bad, err := guard.ImportsOutside(tree, []string{"a.go", "b.go"}, []string{"strconv"})
	if err != nil {
		t.Fatal(err)
	}
	// b.go is for windows only, and is checked here anyway; a renamed or
	// blank import is still an import.
	want := []guard.Import{{File: "b.go", Path: "fmt"}, {File: "b.go", Path: "os"}}
	if !reflect.DeepEqual(bad, want) {
		t.Errorf("ImportsOutside = %+v, want %+v", bad, want)
	}
	if bad, err := guard.ImportsOutside(tree, []string{"a.go"}, []string{"strconv"}); err != nil || bad != nil {
		t.Errorf("clean file: %+v, %v", bad, err)
	}
}

func TestInlineSentences(t *testing.T) {
	files, _ := guard.ShippedFiles(tree, ".", "sub")
	lits, err := guard.InlineSentences(tree, files)
	if err != nil {
		t.Fatal(err)
	}
	// messages.go and tokens.go (in any directory) are where sentences
	// belong; the rest are caught, raw strings included.
	want := []guard.Literal{
		{File: "say.go", Text: "read failed"},
		{File: "say.go", Text: "raw  sentence"},
		{File: "sub/c.go", Text: "in a subdirectory"},
	}
	if !reflect.DeepEqual(lits, want) {
		t.Errorf("InlineSentences = %+v, want %+v", lits, want)
	}
}

func TestUnreadableAndUnparsableFilesFail(t *testing.T) {
	check := func(name string, err error, p guard.Problem) {
		t.Helper()
		if !errors.Is(err, p) {
			t.Errorf("%s: err = %v, want %v", name, err, p)
			return
		}
		if strings.Contains(err.Error(), "broken") || strings.Contains(err.Error(), "gone") {
			t.Errorf("%s: Error() echoes the file name: %q", name, err)
		}
	}
	_, err := guard.ImportsOutside(tree, []string{"gone.go"}, nil)
	check("missing import file", err, guard.ProblemUnreadable)
	_, err = guard.InlineSentences(tree, []string{"gone.go"})
	check("missing sentence file", err, guard.ProblemUnreadable)
	_, err = guard.ImportsOutside(tree, []string{"broken/x.go"}, nil)
	check("broken import file", err, guard.ProblemUnparsable)
	_, err = guard.InlineSentences(tree, []string{"broken/x.go"})
	check("broken sentence file", err, guard.ProblemUnparsable)
}

func TestIsSentence(t *testing.T) {
	for _, s := range []string{"read failed", "a b", "policyfix: a b", "x   y", "Two Words"} {
		if !guard.IsSentence(s) {
			t.Errorf("IsSentence(%q) = false", s)
		}
	}
	for _, s := range []string{"", "a", "a ", "a  ", " a", "host-roots.json", "GIT_PAGER=cat", "a 1", "1 a", "a\tb", "--no-pager"} {
		if guard.IsSentence(s) {
			t.Errorf("IsSentence(%q) = true", s)
		}
	}
}

func TestOwnCatalogAndCodes(t *testing.T) {
	m := guard.English()
	if !diagnostics.MessagesComplete(m, guard.ProblemUnparsable+1) {
		t.Fatal("English catalog has a gap")
	}
	if diagnostics.MessagesComplete(m, guard.ProblemUnparsable+2) {
		t.Fatal("problemEnd is past ProblemUnparsable")
	}
	codes := []string{}
	for p := guard.ProblemNone; p <= guard.ProblemUnparsable; p++ {
		codes = append(codes, p.String())
	}
	if !diagnostics.CodesValid(codes, guard.ProblemUnparsable+1) {
		t.Errorf("codes = %q", codes)
	}
	if guard.Problem(99).String() != diagnostics.UnknownCode {
		t.Error("out-of-range code")
	}
	if got := guard.ProblemUnreadable.Error(); got != "diagnostics/guard: a Go file could not be read" {
		t.Errorf("Error = %q", got)
	}
}

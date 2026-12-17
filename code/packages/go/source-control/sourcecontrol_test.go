package sourcecontrol_test

import (
	"bytes"
	"context"
	"errors"
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime"
	"strconv"
	"strings"
	"testing"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	"github.com/adhithyan15/coding-adventures/code/packages/go/source-control/simulated"
)

func rev(t testing.TB, s string) sc.Revision {
	t.Helper()
	r, err := sc.NewRevision(s)
	if err != nil {
		t.Fatalf("NewRevision(%q): %v", s, err)
	}
	return r
}

func query(t testing.TB) sc.Query { return sc.Query{From: rev(t, "base"), To: rev(t, "head")} }

func set(t testing.TB, changes ...sc.Change) sc.ChangeSet {
	t.Helper()
	s, err := sc.NewChangeSet(changes, sc.DefaultLimits())
	if err != nil {
		t.Fatalf("NewChangeSet: %v", err)
	}
	return s
}

func problemOf(err error) sc.Problem {
	var e *sc.Error
	if errors.As(err, &e) {
		return e.Problem
	}
	return sc.ProblemNone
}

// --- Kinds, revisions, limits -------------------------------------------

func TestKindStrings(t *testing.T) {
	for k, want := range map[sc.Kind]string{sc.Added: "added", sc.Modified: "modified", sc.Deleted: "deleted", 0: "unknown", 9: "unknown"} {
		if got := k.String(); got != want {
			t.Errorf("Kind(%d) = %q, want %q", k, got, want)
		}
	}
}

func TestRevisions(t *testing.T) {
	for _, ok := range []string{"main", "origin/main", "a1b2c3", "HEAD~1", "snapshot:2026-12-17", strings.Repeat("r", 256), "é"} {
		r, err := sc.NewRevision(ok)
		if err != nil || r.Text() != ok || r.IsZero() {
			t.Errorf("NewRevision(%q) = %v, %v", ok, r, err)
		}
	}
	for _, bad := range []string{"", "a b", "a\tb", "a\nb", "a\x00", "a\x7f", strings.Repeat("r", 257), "\xff", "a\u00a0b", "a\u202eb", "a\ufeff", "a\u0085"} {
		_, err := sc.NewRevision(bad)
		if !errors.Is(err, sc.ProblemInvalidRevision) {
			t.Errorf("NewRevision(%q) err = %v, want invalid-revision", bad, err)
		}
	}
	var zero sc.Revision
	if !zero.IsZero() || (sc.Query{From: zero, To: rev(t, "x")}).Valid() || (sc.Query{From: rev(t, "x")}).Valid() {
		t.Error("zero revision handling")
	}
}

func TestLimits(t *testing.T) {
	if !sc.DefaultLimits().Valid() {
		t.Fatal("defaults invalid")
	}
	for _, l := range []sc.Limits{{}, {MaxChanges: 1, MaxPathBytes: 1}, {MaxChanges: -1, MaxPathBytes: 1, MaxInput: 1}, {MaxChanges: 1, MaxPathBytes: 0, MaxInput: 1}} {
		if l.Valid() {
			t.Errorf("%+v should be invalid", l)
		}
		if _, err := sc.NewChangeSet(nil, l); !errors.Is(err, sc.ProblemInvalidLimits) {
			t.Errorf("NewChangeSet with %+v: %v", l, err)
		}
	}
}

// --- Paths ----------------------------------------------------------------

func TestValidatePath(t *testing.T) {
	cases := map[string]sc.Problem{
		"code/a.go":             sc.ProblemNone,
		"a b/c d.txt":           sc.ProblemNone,
		"héllo/ünï.md":          sc.ProblemNone,
		".github/workflows/x":   sc.ProblemNone,
		"a..b/c":                sc.ProblemNone,
		"":                      sc.ProblemEmptyPath,
		strings.Repeat("a", 9):  sc.ProblemPathTooLong,
		"a\xffb":                sc.ProblemPathNotUTF8,
		"/etc/passwd":           sc.ProblemAbsolutePath,
		"a\nb":                  sc.ProblemControlCharacter,
		"a\x00b":                sc.ProblemControlCharacter,
		"a\x7fb":                sc.ProblemControlCharacter,
		`a\b`:                   sc.ProblemBackslash,
		"C:x":                   sc.ProblemColon,
		"a//b":                  sc.ProblemEmptySegment,
		"a/":                    sc.ProblemEmptySegment,
		"a/./b":                 sc.ProblemDotSegment,
		"../x":                  sc.ProblemDotSegment,
		"..":                    sc.ProblemDotSegment,
		"a./b":                  sc.ProblemNotPortable,
		"a /b":                  sc.ProblemNotPortable,
		"a/b.":                  sc.ProblemNotPortable,
		"nul":                   sc.ProblemNotPortable,
		"x/Con.txt":             sc.ProblemNotPortable,
		"com1.tar.gz":           sc.ProblemNotPortable,
		"LPT9":                  sc.ProblemNotPortable,
		"a?b":                   sc.ProblemNotPortable,
		"a|b":                   sc.ProblemNotPortable,
		`a"b`:                   sc.ProblemNotPortable,
		"a<b>":                  sc.ProblemNotPortable,
		"a*":                    sc.ProblemNotPortable,
		"CODE~1/x":              sc.ProblemNotPortable,
		"e\u0301.md":            sc.ProblemNotPortable,
		"a\u200cb":              sc.ProblemNotPortable,
		"a\u202eb":              sc.ProblemNotPortable,
		"COM\u00b9/x":           sc.ProblemNotPortable,
		"conin$":                sc.ProblemNotPortable,
		"CONOUT$.x":             sc.ProblemNotPortable,
		"clock$":                sc.ProblemNotPortable,
		"nul .txt":              sc.ProblemNotPortable,
		"\u1112\u1161\u11ab.md": sc.ProblemNotPortable,
		"\u2126/x":              sc.ProblemNotPortable,
		"\u212b":                sc.ProblemNotPortable,
		"\uf900":                sc.ProblemNotPortable,
		"\U0002f800":            sc.ProblemNotPortable,
		"\u037e":                sc.ProblemNotPortable,
		"한.md":                  sc.ProblemNone,
		"Ω/Å":                   sc.ProblemNone,
		"console.log":           sc.ProblemNone,
		"nullable/x":            sc.ProblemNone,
		"com10":                 sc.ProblemNone,
		"a~b/c~":                sc.ProblemNone,
		"é.md":                  sc.ProblemNone,
		".hidden":               sc.ProblemNone,
	}
	for p, want := range cases {
		limit := 4096
		if want == sc.ProblemPathTooLong {
			limit = len(p) - 1
		}
		if got := sc.ValidatePath(p, limit); got != want {
			t.Errorf("ValidatePath(%q) = %v, want %v", p, got, want)
		}
	}
}

// --- Change sets ------------------------------------------------------------

func TestChangeSetIsCanonical(t *testing.T) {
	// Same facts, different order and duplication: one value.
	a := set(t, sc.Change{Path: "b", Kind: sc.Added}, sc.Change{Path: "a", Kind: sc.Deleted}, sc.Change{Path: "b", Kind: sc.Added})
	b := set(t, sc.Change{Path: "a", Kind: sc.Deleted}, sc.Change{Path: "b", Kind: sc.Added})
	if !reflect.DeepEqual(a.Changes(), b.Changes()) {
		t.Fatalf("not canonical: %v vs %v", a.Changes(), b.Changes())
	}
	if got := a.Paths(); !reflect.DeepEqual(got, []string{"a", "b"}) {
		t.Errorf("Paths = %v", got)
	}
	if a.Len() != 2 || a.IsEverything() {
		t.Error("Len/IsEverything")
	}
}

func TestChangeSetMergesKinds(t *testing.T) {
	for _, c := range []struct{ a, b, want sc.Kind }{
		{sc.Added, sc.Added, sc.Added},
		{sc.Deleted, sc.Deleted, sc.Deleted},
		{sc.Deleted, sc.Added, sc.Modified}, // a rename onto an existing path
		{sc.Added, sc.Deleted, sc.Modified},
		{sc.Modified, sc.Added, sc.Modified},
	} {
		s := set(t, sc.Change{Path: "p", Kind: c.a}, sc.Change{Path: "p", Kind: c.b})
		if got := s.Changes()[0].Kind; got != c.want {
			t.Errorf("%v+%v = %v, want %v", c.a, c.b, got, c.want)
		}
	}
}

func TestChangeSetAccessorsCopy(t *testing.T) {
	s := set(t, sc.Change{Path: "a", Kind: sc.Added})
	s.Changes()[0].Path = "mutated"
	s.Paths()[0] = "mutated"
	if s.Changes()[0].Path != "a" {
		t.Fatal("accessor exposed internal storage")
	}
	in := []sc.Change{{Path: "b", Kind: sc.Added}, {Path: "a", Kind: sc.Added}}
	_ = set(t, in...)
	if in[0].Path != "b" {
		t.Fatal("NewChangeSet reordered its input")
	}
}

func TestChangeSetRefusals(t *testing.T) {
	l := sc.DefaultLimits()
	_, err := sc.NewChangeSet([]sc.Change{{Path: "ok", Kind: sc.Added}, {Path: "x", Kind: 0}}, l)
	var e *sc.Error
	if !errors.As(err, &e) || e.Problem != sc.ProblemUnknownKind || e.Index != 1 {
		t.Errorf("unknown kind: %v", err)
	}
	_, err = sc.NewChangeSet([]sc.Change{{Path: "../x", Kind: sc.Added}}, l)
	if !errors.As(err, &e) || e.Problem != sc.ProblemDotSegment || e.Index != 0 {
		t.Errorf("bad path: %v", err)
	}
	if strings.Contains(err.Error(), "../x") {
		t.Error("error text echoed the path")
	}
	l.MaxChanges = 1
	if _, err := sc.NewChangeSet(make([]sc.Change, 2), l); !errors.Is(err, sc.ProblemTooManyChanges) {
		t.Errorf("too many: %v", err)
	}
	if _, err := sc.NewChangeSet([]sc.Change{{Path: "a", Kind: 4}}, sc.DefaultLimits()); problemOf(err) != sc.ProblemUnknownKind {
		t.Errorf("kind 4: %v", err)
	}
}

func TestEverythingAndZero(t *testing.T) {
	e := sc.EverythingChanged()
	if !e.IsEverything() || e.Len() != 0 || len(e.Changes()) != 0 || len(e.Paths()) != 0 {
		t.Error("EverythingChanged")
	}
	var zero sc.ChangeSet
	if zero.IsEverything() || zero.Len() != 0 {
		t.Error("zero value must be the precise empty answer")
	}
}

// --- ChangesOrEverything ------------------------------------------------------

func TestChangesOrEverything(t *testing.T) {
	good := set(t, sc.Change{Path: "a", Kind: sc.Added}, sc.Change{Path: "bb", Kind: sc.Modified})
	l := sc.DefaultLimits()
	tight := sc.Limits{MaxChanges: 1, MaxPathBytes: 10, MaxInput: 10}
	short := sc.Limits{MaxChanges: 10, MaxPathBytes: 1, MaxInput: 10}
	cases := []struct {
		name    string
		p       sc.ChangeProvider
		q       sc.Query
		l       sc.Limits
		want    sc.Outcome
		problem sc.Problem
	}{
		{"answered", &simulated.Provider{Answer: good}, query(t), l, sc.Answered, sc.ProblemNone},
		{"nil provider", nil, query(t), l, sc.NoProvider, sc.ProblemNone},
		{"incomplete query", &simulated.Provider{Answer: good}, sc.Query{To: rev(t, "x")}, l, sc.InvalidQuery, sc.ProblemIncompleteQuery},
		{"bad limits", &simulated.Provider{Answer: good}, query(t), sc.Limits{}, sc.OverLimit, sc.ProblemInvalidLimits},
		{"provider error", &simulated.Provider{Err: errors.New("disk on fire")}, query(t), l, sc.ProviderFailed, sc.ProblemNone},
		{"too many for caller", &simulated.Provider{Answer: good}, query(t), tight, sc.OverLimit, sc.ProblemTooManyChanges},
		{"path too long for caller", &simulated.Provider{Answer: good}, query(t), short, sc.OverLimit, sc.ProblemPathTooLong},
		{"provider said everything", &simulated.Provider{Answer: sc.EverythingChanged()}, query(t), l, sc.Answered, sc.ProblemNone},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			rec := &simulated.Recorder{}
			got, outcome := sc.ChangesOrEverything(context.Background(), c.p, c.q, c.l, rec)
			if outcome != c.want {
				t.Fatalf("outcome = %v, want %v", outcome, c.want)
			}
			if outcome != sc.Answered && !got.IsEverything() {
				t.Fatal("a fallback must be EverythingChanged")
			}
			ev := rec.Events()
			if len(ev) != 1 || ev[0].Outcome != c.want || ev[0].Problem != c.problem {
				t.Fatalf("events = %+v", ev)
			}
			if c.name == "provider error" && ev[0].ProviderError == nil {
				t.Fatal("provider error not passed through")
			}
		})
	}
	// A nil recorder records nothing and still answers.
	if _, o := sc.ChangesOrEverything(context.Background(), &simulated.Provider{Answer: good}, query(t), l, nil); o != sc.Answered {
		t.Fatal("nil recorder")
	}
	if _, o := sc.ChangesOrEverything(context.Background(), &simulated.Provider{Answer: good}, query(t), l, sc.Discard{}); o != sc.Answered {
		t.Fatal("Discard")
	}
}

func TestLateAndHungProviders(t *testing.T) {
	good := set(t, sc.Change{Path: "a", Kind: sc.Added})
	ctx, cancel := context.WithCancel(context.Background())
	p := &simulated.Provider{Answer: good, Cancel: cancel}
	got, o := sc.ChangesOrEverything(ctx, p, query(t), sc.DefaultLimits(), nil)
	if o != sc.TooLate || !got.IsEverything() {
		t.Fatalf("late answer used: %v", o)
	}
	ctx2, cancel2 := context.WithCancel(context.Background())
	cancel2()
	hung := &simulated.Provider{Hang: true}
	if _, o := sc.ChangesOrEverything(ctx2, hung, query(t), sc.DefaultLimits(), nil); o != sc.ProviderFailed {
		t.Fatalf("hung provider: %v", o)
	}
	if qs := hung.Queries(); len(qs) != 1 || qs[0] != query(t) {
		t.Fatalf("queries = %v", qs)
	}
}

// --- Change lists ---------------------------------------------------------------

const sampleList = "kiln.change-list/1\nfrom base\nto head\nadded a b/c.go\ndeleted d\nmodified e/f\n"

func TestChangeListRoundTrip(t *testing.T) {
	q, s, err := sc.DecodeChangeList([]byte(sampleList), sc.DefaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	if q != query(t) {
		t.Fatalf("query = %v", q)
	}
	want := []sc.Change{{Path: "a b/c.go", Kind: sc.Added}, {Path: "d", Kind: sc.Deleted}, {Path: "e/f", Kind: sc.Modified}}
	if !reflect.DeepEqual(s.Changes(), want) {
		t.Fatalf("changes = %v", s.Changes())
	}
	out, err := sc.EncodeChangeList(q, s)
	if err != nil || string(out) != sampleList {
		t.Fatalf("re-encode = %q, %v", out, err)
	}
	ev := "kiln.change-list/1\nfrom base\nto head\neverything\n"
	_, s, err = sc.DecodeChangeList([]byte(ev), sc.DefaultLimits())
	if err != nil || !s.IsEverything() {
		t.Fatalf("everything: %v", err)
	}
	if out, _ := sc.EncodeChangeList(q, s); string(out) != ev {
		t.Fatalf("everything re-encode = %q", out)
	}
	empty := "kiln.change-list/1\nfrom base\nto head\n"
	if _, s, err := sc.DecodeChangeList([]byte(empty), sc.DefaultLimits()); err != nil || s.IsEverything() || s.Len() != 0 {
		t.Fatalf("empty list: %v", err)
	}
	if _, err := sc.EncodeChangeList(sc.Query{}, s); !errors.Is(err, sc.ProblemIncompleteQuery) {
		t.Fatalf("encode incomplete query: %v", err)
	}
}

func TestChangeListRefusals(t *testing.T) {
	h := "kiln.change-list/1\nfrom base\nto head\n"
	cases := []struct {
		in      string
		problem sc.Problem
		line    int
	}{
		{"", sc.ProblemMissingFinalNewline, -1},
		{strings.TrimSuffix(sampleList, "\n"), sc.ProblemMissingFinalNewline, -1},
		{"kiln.change-list/1\nfrom base\n", sc.ProblemIncompleteHeader, -1},
		{"kiln.change-list/2\nfrom base\nto head\n", sc.ProblemWrongFormat, 1},
		{"kiln.change-list/1\r\nfrom base\nto head\n", sc.ProblemWrongFormat, 1},
		{"kiln.change-list/1\nfrom  base\nto head\n", sc.ProblemBadFromLine, 2},
		{"kiln.change-list/1\nto head\nfrom base\n", sc.ProblemBadFromLine, 2},
		{"kiln.change-list/1\nfrom base\nto \n", sc.ProblemBadToLine, 3},
		{"kiln.change-list/1\nfrom base\nto head\r\n", sc.ProblemBadToLine, 3},
		{h + "\n", sc.ProblemNotAChange, 4},
		{h + "added\n", sc.ProblemNotAChange, 4},
		{h + "renamed a\n", sc.ProblemUnknownKind, 4},
		{h + "Added a\n", sc.ProblemUnknownKind, 4},
		{h + "added /a\n", sc.ProblemAbsolutePath, 4},
		{h + "added a\r\n", sc.ProblemControlCharacter, 4},
		{h + "added b\nadded a\n", sc.ProblemOutOfOrder, 5},
		{h + "added a\ndeleted a\n", sc.ProblemOutOfOrder, 5},
		{h + "everything\nadded a\n", sc.ProblemNotAChange, 4},
		{h + "added a\neverything\n", sc.ProblemNotAChange, 5},
		{h + "everything\n\n", sc.ProblemNotAChange, 4},
	}
	for _, c := range cases {
		_, _, err := sc.DecodeChangeList([]byte(c.in), sc.DefaultLimits())
		var e *sc.Error
		if !errors.As(err, &e) || e.Problem != c.problem || e.Index != c.line {
			t.Errorf("Decode(%q) = %v (%+v), want %v at line %d", c.in, err, e, c.problem, c.line)
		}
	}
	l := sc.DefaultLimits()
	l.MaxInput = 10
	if _, _, err := sc.DecodeChangeList([]byte(sampleList), l); !errors.Is(err, sc.ProblemInputTooLarge) {
		t.Errorf("input limit: %v", err)
	}
	l = sc.DefaultLimits()
	l.MaxChanges = 2
	if _, _, err := sc.DecodeChangeList([]byte(sampleList), l); !errors.Is(err, sc.ProblemTooManyChanges) {
		t.Errorf("change limit: %v", err)
	}
	if _, _, err := sc.DecodeChangeList([]byte(sampleList), sc.Limits{}); !errors.Is(err, sc.ProblemInvalidLimits) {
		t.Errorf("limits: %v", err)
	}
}

func TestChangeListProvider(t *testing.T) {
	p := sc.ChangeList{Data: []byte(sampleList), Limits: sc.DefaultLimits()}
	got, o := sc.ChangesOrEverything(context.Background(), p, query(t), sc.DefaultLimits(), nil)
	if o != sc.Answered || got.Len() != 3 {
		t.Fatalf("answered: %v %v", o, got.Len())
	}
	other := sc.Query{From: rev(t, "base"), To: rev(t, "other")}
	if _, err := p.Changes(context.Background(), other); !errors.Is(err, sc.ProblemQueryMismatch) {
		t.Fatalf("mismatch: %v", err)
	}
	if _, err := (sc.ChangeList{Data: []byte("x"), Limits: sc.DefaultLimits()}).Changes(context.Background(), query(t)); err == nil {
		t.Fatal("malformed list accepted")
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := p.Changes(ctx, query(t)); !errors.Is(err, context.Canceled) {
		t.Fatalf("cancelled: %v", err)
	}
}

// --- Diagnostics and messages ---------------------------------------------------------

func TestProblemAndOutcomeNames(t *testing.T) {
	seen := map[string]bool{}
	for p := sc.Problem(0); p < 64; p++ {
		name := p.String()
		if name == "unknown" {
			if p <= sc.ProblemNotPortable {
				t.Errorf("problem %d has no code", p)
			}
			continue
		}
		if seen[name] {
			t.Errorf("duplicate code %q", name)
		}
		seen[name] = true
	}
	for o := sc.Outcome(0); o < 64; o++ {
		if name := o.String(); name == "" || (o <= sc.OverLimit && name == "unknown") || (o > sc.OverLimit && name != "unknown") {
			t.Errorf("outcome %d = %q", o, name)
		}
	}
	err := error(&sc.Error{Problem: sc.ProblemColon, Index: 3})
	if err.Error() != sc.English().Problem(sc.ProblemColon) || !errors.Is(err, sc.ProblemColon) || errors.Is(err, sc.ProblemBackslash) {
		t.Errorf("Error: %q", err)
	}
}

func TestEnglishCatalogIsComplete(t *testing.T) {
	m := sc.English()
	if !sc.MessagesComplete(m) {
		t.Fatal("English catalog has a missing sentence")
	}
	if m.Problem(sc.Problem(200)) != m.Prefix+"unknown" || m.Outcome(sc.Outcome(200)) != "unknown" {
		t.Error("out-of-range lookups")
	}
	if m.Outcome(sc.TooLate) == "" {
		t.Error("outcome sentence")
	}
	// A translated catalog is just a modified copy, and does not leak back.
	fr := sc.English()
	fr.Problems[sc.ProblemColon] = "un chemin contient deux-points"
	if sc.English().Problems[sc.ProblemColon] == fr.Problems[sc.ProblemColon] {
		t.Error("English() shares storage")
	}
	fr.Outcomes[sc.TooLate] = ""
	if sc.MessagesComplete(fr) {
		t.Error("missing outcome not detected")
	}
	fr = sc.English()
	fr.Problems[sc.ProblemColon] = ""
	if sc.MessagesComplete(fr) {
		t.Error("missing problem not detected")
	}
}

func TestRenderEvent(t *testing.T) {
	cases := map[string]sc.Event{
		"outcome=answered changes=3":                  {Outcome: sc.Answered, Changes: 3},
		"outcome=over-limit problem=too-many-changes": {Outcome: sc.OverLimit, Problem: sc.ProblemTooManyChanges},
		"outcome=provider-failed provider-error=yes":  {Outcome: sc.ProviderFailed, ProviderError: errors.New("secret detail")},
	}
	for want, e := range cases {
		if got := sc.RenderEvent(e); got != want {
			t.Errorf("RenderEvent = %q, want %q", got, want)
		}
	}
}

// --- Guards on the package itself ----------------------------------------------------------

// TestImportAllowlist keeps this package free of formatting and host
// services: its shipped code may import only these. fmt is deliberately
// absent (see diagnostics.go); so are os, io, net, time and syscall.
func TestImportAllowlist(t *testing.T) {
	allowed := map[string]bool{
		"bytes": true, "context": true, "sort": true, "strconv": true, "strings": true,
		"sync": true, "unicode": true, "unicode/utf8": true,
		"github.com/adhithyan15/coding-adventures/code/packages/go/source-control": true,
	}
	files, _ := filepath.Glob("*.go")
	more, _ := filepath.Glob("simulated/*.go")
	files = append(files, more...)
	checked := 0
	for _, f := range files {
		if strings.HasSuffix(f, "_test.go") {
			continue
		}
		src, err := os.ReadFile(f)
		if err != nil {
			t.Fatal(err)
		}
		parsed, err := parser.ParseFile(token.NewFileSet(), f, src, parser.ImportsOnly)
		if err != nil {
			t.Fatal(err)
		}
		for _, imp := range parsed.Imports {
			path, _ := strconv.Unquote(imp.Path.Value)
			if !allowed[path] {
				t.Errorf("%s imports %s, which is not on the allowlist", f, path)
			}
		}
		checked++
	}
	if checked < 6 {
		t.Fatalf("checked only %d files", checked)
	}
}

// TestNoInlineMessages keeps sentences in messages.go: other files may hold
// string literals only for tokens (tokens.go) and short structural pieces.
func TestNoInlineMessages(t *testing.T) {
	files, _ := filepath.Glob("*.go")
	more, _ := filepath.Glob("simulated/*.go")
	for _, f := range append(files, more...) {
		if strings.HasSuffix(f, "_test.go") || f == "messages.go" || f == "tokens.go" {
			continue
		}
		for _, lit := range sentenceLiterals(t, f) {
			t.Errorf("%s has an inline sentence %q; move it to messages.go", f, lit)
		}
	}
}

// sentenceLiterals returns the string literals in file f that look like a
// sentence: two words separated by a space. Those belong in messages.go.
func sentenceLiterals(t *testing.T, f string) []string {
	t.Helper()
	parsed, err := parser.ParseFile(token.NewFileSet(), f, nil, 0)
	if err != nil {
		t.Fatal(err)
	}
	var out []string
	ast.Inspect(parsed, func(n ast.Node) bool {
		if lit, ok := n.(*ast.BasicLit); ok && lit.Kind == token.STRING {
			s, _ := strconv.Unquote(lit.Value)
			if wordSpaceWord.MatchString(s) {
				out = append(out, s)
			}
		}
		return true
	})
	return out
}

var wordSpaceWord = regexp.MustCompile(`[A-Za-z] +[A-Za-z]`)

// --- Memory stays bounded on hostile input ------------------------------------------------

// allocated returns the bytes f allocates.
func allocated(f func()) uint64 {
	var before, after runtime.MemStats
	runtime.GC()
	runtime.ReadMemStats(&before)
	f()
	runtime.ReadMemStats(&after)
	return after.TotalAlloc - before.TotalAlloc
}

func TestDecodeChangeListMemoryIsBounded(t *testing.T) {
	// 16 MiB of empty lines: refused on line 1 without splitting the input.
	blank := bytes.Repeat([]byte("\n"), 16<<20)
	if got := allocated(func() { _, _, _ = sc.DecodeChangeList(blank, sc.DefaultLimits()) }); got > 1<<20 {
		t.Errorf("blank input allocated %d bytes", got)
	}
	// Many valid change lines over a small limit: stops at the limit.
	var b bytes.Buffer
	b.WriteString("kiln.change-list/1\nfrom a\nto b\n")
	for i := 0; i < 200000; i++ {
		b.WriteString("added p" + strconv.Itoa(1000000+i) + "\n")
	}
	l := sc.DefaultLimits()
	l.MaxChanges = 100
	var err error
	if got := allocated(func() { _, _, err = sc.DecodeChangeList(b.Bytes(), l) }); got > 1<<20 {
		t.Errorf("long list allocated %d bytes", got)
	}
	if !errors.Is(err, sc.ProblemTooManyChanges) {
		t.Errorf("long list: %v", err)
	}
}

// --- Fuzzing ------------------------------------------------------------------------------------

// FuzzChangeList checks that decoding never panics, and that whatever it
// accepts re-encodes to exactly the same bytes (one spelling per answer).
func FuzzChangeList(f *testing.F) {
	f.Add([]byte(sampleList))
	f.Add([]byte("kiln.change-list/1\nfrom a\nto b\neverything\n"))
	f.Add([]byte("kiln.change-list/1\nfrom a\nto b\n"))
	f.Add([]byte("kiln.change-list/1\nfrom a\nto b\nadded x\nadded x\n"))
	f.Fuzz(func(t *testing.T, data []byte) {
		l := sc.Limits{MaxChanges: 64, MaxPathBytes: 64, MaxInput: 4096}
		q, s, err := sc.DecodeChangeList(data, l)
		if err != nil {
			if problemOf(err) == sc.ProblemNone {
				t.Fatalf("error without a problem: %v", err)
			}
			return
		}
		out, err := sc.EncodeChangeList(q, s)
		if err != nil || !bytes.Equal(out, data) {
			t.Fatalf("round trip: %q -> %q (%v)", data, out, err)
		}
	})
}

// FuzzNewChangeSet checks that construction is canonical: shuffling or
// duplicating input never changes the result.
func FuzzNewChangeSet(f *testing.F) {
	f.Add("a\x00b\x00a", []byte{1, 3, 2})
	f.Fuzz(func(t *testing.T, joined string, kinds []byte) {
		paths := strings.Split(joined, "\x00")
		var in []sc.Change
		for i, p := range paths {
			k := sc.Added
			if i < len(kinds) {
				k = sc.Kind(kinds[i]%3 + 1)
			}
			in = append(in, sc.Change{Path: p, Kind: k})
		}
		a, err := sc.NewChangeSet(in, sc.DefaultLimits())
		if err != nil {
			return
		}
		rev := make([]sc.Change, len(in))
		for i := range in {
			rev[i] = in[len(in)-1-i]
		}
		b, err := sc.NewChangeSet(append(rev, a.Changes()...), sc.DefaultLimits())
		if err != nil {
			t.Fatalf("reordered input refused: %v", err)
		}
		if !reflect.DeepEqual(a.Changes(), b.Changes()) {
			t.Fatalf("order or duplication changed the answer: %v vs %v", a.Changes(), b.Changes())
		}
		got := a.Paths()
		for i := 1; i < len(got); i++ {
			if got[i-1] >= got[i] {
				t.Fatalf("not strictly sorted: %v", got)
			}
		}
	})
}

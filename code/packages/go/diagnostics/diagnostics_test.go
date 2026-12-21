package diagnostics_test

import (
	"errors"
	"io/fs"
	"strconv"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"
	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics/simulated"
)

// # A package that adopts the shape
//
// These tests play the part of an adopting package, "widget", written the
// way KILN20 §4 says: a closed enum, a code table, an English catalog and an
// Error alias. A second enum, "gadget", has the same numbers, to show that
// two packages' problems never match each other.

type widget uint8

const (
	widgetNone widget = iota
	widgetReadFailed
	widgetBadLine
	widgetEnd // one past the last; keep last
)

var widgetCodes = [widgetEnd]string{
	widgetNone:       "none",
	widgetReadFailed: "read-failed",
	widgetBadLine:    "bad-line",
}

func (p widget) String() string { return diagnostics.Code(p, widgetCodes[:]) }
func (p widget) Error() string  { return widgetEnglish().Problem(p) }

type widgetError = diagnostics.Error[widget]

func widgetEnglish() diagnostics.Messages[widget] {
	return diagnostics.Messages[widget]{
		Prefix: "widget: ",
		Problems: []string{
			widgetNone:       "no problem",
			widgetReadFailed: "the widget file could not be read",
			widgetBadLine:    "a widget line is malformed",
		},
	}
}

// gadget has the same numbers as widget, in a uint16, to show both that a
// wider enum satisfies the constraint and that the types stay apart.
type gadget uint16

const (
	gadgetNone gadget = iota
	gadgetReadFailed
	gadgetEnd
)

func (p gadget) String() string { return diagnostics.Code(p, []string{"none", "read-failed"}) }
func (p gadget) Error() string {
	return diagnostics.Messages[gadget]{Prefix: "gadget: ", Problems: []string{"no problem", "gadget unreadable"}}.Problem(p)
}

// wrapper is a foreign error type that wraps another with Unwrap() error,
// standing in for a caller's own wrapping (this test file does not use fmt).
type wrapper struct{ inner error }

func (w wrapper) Error() string { return "outer" }
func (w wrapper) Unwrap() error { return w.inner }

// secretCause is a cause whose text is outside data, such as an OS error
// that names a path. It must never show up in our error text.
var secretCause = &fs.PathError{Op: "open", Path: "/home/someone/secret.json", Err: fs.ErrNotExist}

// --- Codes and tokens ------------------------------------------------------

func TestCode(t *testing.T) {
	if got := widgetReadFailed.String(); got != "read-failed" {
		t.Errorf("String = %q", got)
	}
	if got := widget(200).String(); got != diagnostics.UnknownCode {
		t.Errorf("out of range = %q", got)
	}
	if got := diagnostics.Code(widgetBadLine, []string{"none", "read-failed", ""}); got != diagnostics.UnknownCode {
		t.Errorf("empty entry = %q", got)
	}
}

func TestCodesValid(t *testing.T) {
	if !diagnostics.CodesValid(widgetCodes[:], widgetEnd) {
		t.Fatal("widget codes should be valid")
	}
	bad := map[string][]string{
		"short":     {"none", "read-failed"},
		"long":      {"none", "read-failed", "bad-line", "extra"},
		"repeat":    {"none", "read-failed", "read-failed"},
		"not token": {"none", "read failed", "bad-line"},
		"empty":     {"none", "", "bad-line"},
	}
	for name, codes := range bad {
		if diagnostics.CodesValid(codes, widgetEnd) {
			t.Errorf("%s: accepted %q", name, codes)
		}
	}
}

func TestIsToken(t *testing.T) {
	for _, s := range []string{"a", "read-failed", "utf8", "a-b-c", "x1-2y"} {
		if !diagnostics.IsToken(s) {
			t.Errorf("IsToken(%q) = false", s)
		}
	}
	for _, s := range []string{"", "-", "-a", "a-", "a--b", "Read", "a b", "a=b", "a_b", "é", "a\n"} {
		if diagnostics.IsToken(s) {
			t.Errorf("IsToken(%q) = true", s)
		}
	}
}

// --- Errors ----------------------------------------------------------------

// The heart of the package: an error's text is the catalog's sentence and
// nothing else, however much outside data and cause it carries.
func TestErrorTextIsOnlyTheSentence(t *testing.T) {
	path := diagnostics.Field{Key: "path", Value: "/home/someone/secret.json"}
	errs := []error{
		diagnostics.Fail(widgetReadFailed, path),
		diagnostics.FailAt(widgetReadFailed, 7, path),
		diagnostics.Wrap(widgetReadFailed, secretCause, path),
		&widgetError{Problem: widgetReadFailed, Index: 3, Fields: []diagnostics.Field{path}, Err: secretCause},
	}
	want := "widget: the widget file could not be read"
	for i, err := range errs {
		if got := err.Error(); got != want {
			t.Errorf("%d: Error() = %q, want %q", i, got, want)
		}
		for _, leak := range []string{"secret", "someone", "7", "3", "open"} {
			if strings.Contains(err.Error(), leak) {
				t.Errorf("%d: Error() leaks %q", i, leak)
			}
		}
	}
}

func TestUnwrapSeesProblemAndCause(t *testing.T) {
	err := error(wrapper{diagnostics.Wrap(widgetReadFailed, secretCause)})

	// The problem, through a foreign wrapper.
	if !errors.Is(err, widgetReadFailed) {
		t.Error("errors.Is(problem) = false")
	}
	if errors.Is(err, widgetBadLine) {
		t.Error("matched a different problem")
	}
	// Another package's problem with the same number never matches.
	if errors.Is(err, gadgetReadFailed) {
		t.Error("matched another package's problem")
	}
	// The cause, as %w would have kept it.
	if !errors.Is(err, fs.ErrNotExist) {
		t.Error("errors.Is(cause) = false")
	}
	var pathErr *fs.PathError
	if !errors.As(err, &pathErr) || pathErr.Path != secretCause.Path {
		t.Error("errors.As(cause) failed")
	}
	// The error itself, with its typed fields.
	var e *widgetError
	if !errors.As(err, &e) || e.Problem != widgetReadFailed || e.Err != secretCause || e.Index != diagnostics.NoIndex {
		t.Errorf("errors.As(*Error) = %+v", e)
	}
	var g *diagnostics.Error[gadget]
	if errors.As(err, &g) {
		t.Error("errors.As matched another package's Error")
	}
}

func TestFailAndFailAtHaveNoCause(t *testing.T) {
	var e *widgetError
	if !errors.As(diagnostics.Fail(widgetBadLine), &e) || e.Index != diagnostics.NoIndex || e.Err != nil || e.Fields != nil {
		t.Errorf("Fail = %+v", e)
	}
	if got := e.Unwrap(); len(got) != 1 || got[0] != widgetBadLine {
		t.Errorf("Unwrap = %v", got)
	}
	if !errors.As(diagnostics.FailAt(widgetBadLine, 12), &e) || e.Index != 12 {
		t.Errorf("FailAt = %+v", e)
	}
	if !errors.As(diagnostics.Wrap(widgetBadLine, nil), &e) || e.Err != nil || len(e.Unwrap()) != 1 {
		t.Errorf("Wrap(nil) = %+v", e)
	}
	if got := (&widgetError{Problem: widgetBadLine, Err: secretCause}).Unwrap(); len(got) != 2 || got[1] != secretCause {
		t.Errorf("Unwrap with cause = %v", got)
	}
}

// A caller that reuses its slice must not change an error it already
// returned.
func TestFieldsAreCopied(t *testing.T) {
	fields := []diagnostics.Field{{Key: "path", Value: "a"}}
	errs := []error{
		diagnostics.Fail(widgetReadFailed, fields...),
		diagnostics.FailAt(widgetReadFailed, 1, fields...),
		diagnostics.Wrap(widgetReadFailed, nil, fields...),
	}
	fields[0].Value = "changed"
	for i, err := range errs {
		var e *widgetError
		errors.As(err, &e)
		if e.Fields[0].Value != "a" {
			t.Errorf("%d: fields shared with the caller", i)
		}
	}
}

// --- Events and recorders -----------------------------------------------------

func TestEventOf(t *testing.T) {
	err := wrapper{&widgetError{Problem: widgetBadLine, Index: 4, Fields: []diagnostics.Field{{Key: "path", Value: "p"}}, Err: secretCause}}
	e, ok := diagnostics.EventOf[widget](err)
	if !ok || e.Problem != widgetBadLine || e.Index != 4 || e.Err != secretCause || len(e.Fields) != 1 {
		t.Fatalf("EventOf = %+v, %v", e, ok)
	}
	// The event's fields are its own.
	e.Fields[0].Value = "changed"
	var w *widgetError
	errors.As(err, &w)
	if w.Fields[0].Value != "p" {
		t.Error("event shares fields with the error")
	}
	for _, other := range []error{nil, secretCause, diagnostics.Fail(gadgetReadFailed)} {
		if _, ok := diagnostics.EventOf[widget](other); ok {
			t.Errorf("EventOf(%v) = true", other)
		}
	}
}

func TestRenderEvent(t *testing.T) {
	type ev = diagnostics.Event[widget]
	cases := []struct {
		e    ev
		want string
	}{
		{ev{Problem: widgetReadFailed, Index: diagnostics.NoIndex}, "problem=read-failed"},
		{ev{Problem: widgetBadLine, Index: 3}, "problem=bad-line index=3"},
		{ev{Problem: widgetBadLine, Index: 0}, "problem=bad-line index=0"},
		{
			ev{Problem: widgetReadFailed, Index: diagnostics.NoIndex, Fields: []diagnostics.Field{{Key: "path", Value: "/tmp/a b"}}, Err: secretCause},
			`problem=read-failed path="/tmp/a b" cause=yes`,
		},
		// A value cannot forge a record or a field; a bad key is replaced.
		{
			ev{Problem: widgetReadFailed, Index: diagnostics.NoIndex, Fields: []diagnostics.Field{
				{Key: "path", Value: "x\nproblem=none"},
				{Key: "bad key=", Value: `" cause=yes`},
			}},
			`problem=read-failed path="x\nproblem=none" invalid-key="\" cause=yes"`,
		},
		{ev{Problem: widget(99), Index: diagnostics.NoIndex}, "problem=unknown"},
		// A field may not reuse a name RenderEvent writes itself, or a
		// last-key-wins reader would see the wrong problem, index or cause.
		{
			ev{Problem: widgetBadLine, Index: diagnostics.NoIndex, Fields: []diagnostics.Field{
				{Key: "problem", Value: "none"},
				{Key: "index", Value: "9"},
				{Key: "cause", Value: "no"},
				{Key: "invalid-key", Value: "x"},
			}},
			`problem=bad-line invalid-key="none" invalid-key="9" invalid-key="no" invalid-key="x"`,
		},
	}
	for _, c := range cases {
		if got := diagnostics.RenderEvent(c.e); got != c.want {
			t.Errorf("RenderEvent = %q, want %q", got, c.want)
		}
	}
	if strings.Contains(diagnostics.RenderEvent(cases[3].e), "secret") {
		t.Error("RenderEvent wrote the cause's text")
	}
}

// report is how an adopting package takes a Recorder: as a parameter.
func report(rec diagnostics.Recorder[diagnostics.Event[widget]], err error) {
	if e, ok := diagnostics.EventOf[widget](err); ok {
		rec.Record(e)
	}
}

func TestRecorders(t *testing.T) {
	report(diagnostics.Discard[diagnostics.Event[widget]]{}, diagnostics.Fail(widgetBadLine))

	rec := &simulated.Recorder[diagnostics.Event[widget]]{}
	report(rec, diagnostics.FailAt(widgetBadLine, 2))
	report(rec, secretCause) // not ours: nothing recorded
	report(rec, diagnostics.Wrap(widgetReadFailed, secretCause))
	got := rec.Events()
	if len(got) != 2 || got[0].Problem != widgetBadLine || got[0].Index != 2 || got[1].Err != secretCause {
		t.Fatalf("events = %+v", got)
	}
}

// --- Catalogs -----------------------------------------------------------------

func TestMessages(t *testing.T) {
	m := widgetEnglish()
	if got := m.Problem(widgetBadLine); got != "widget: a widget line is malformed" {
		t.Errorf("Problem = %q", got)
	}
	if got := m.Problem(widget(50)); got != "widget: unknown" {
		t.Errorf("out of range = %q", got)
	}
	m.Problems[widgetBadLine] = ""
	if got := m.Problem(widgetBadLine); got != "widget: unknown" {
		t.Errorf("empty entry = %q", got)
	}
	if got := gadgetReadFailed.Error(); got != "gadget: gadget unreadable" {
		t.Errorf("gadget = %q", got)
	}
}

func TestMessagesComplete(t *testing.T) {
	if !diagnostics.MessagesComplete(widgetEnglish(), widgetEnd) {
		t.Fatal("widget English should be complete")
	}
	missing := widgetEnglish()
	missing.Problems[widgetReadFailed] = ""
	short := widgetEnglish()
	short.Problems = short.Problems[:widgetEnd-1]
	long := widgetEnglish()
	long.Problems = append(long.Problems, "an extra sentence")
	for name, m := range map[string]diagnostics.Messages[widget]{"missing": missing, "short": short, "long": long} {
		if diagnostics.MessagesComplete(m, widgetEnd) {
			t.Errorf("%s catalog accepted", name)
		}
	}
	if !diagnostics.MessagesComplete(diagnostics.Messages[gadget]{Problems: []string{"a", "b"}}, gadgetEnd) {
		t.Error("uint16 catalog")
	}
}

// A translation is a modified copy of English and does not change English.
func TestTranslationIsACopy(t *testing.T) {
	fr := widgetEnglish()
	fr.Prefix = "widget : "
	fr.Problems[widgetReadFailed] = "le fichier du widget n'a pas pu être lu"
	if !diagnostics.MessagesComplete(fr, widgetEnd) {
		t.Error("French incomplete")
	}
	if widgetEnglish().Problems[widgetReadFailed] == fr.Problems[widgetReadFailed] {
		t.Error("English shares storage with its copies")
	}
	// Error() stays English: programs and logs read codes, not translations.
	if widgetReadFailed.Error() != "widget: the widget file could not be read" {
		t.Error("Error() changed")
	}
}

// --- Fuzz: one event is always one unambiguous record ------------------------

// FuzzRenderEvent checks that whatever a field holds, RenderEvent writes one
// line, and the line can be read back into exactly the fields it came from.
func FuzzRenderEvent(f *testing.F) {
	f.Add("path", "/tmp/a b", 3, true)
	f.Add("bad key", "x\nproblem=none", -1, false)
	f.Add("", `"`, 0, true)
	f.Add("problem", "none", -1, false)
	f.Add("index", "9", 2, false)
	f.Add("cause", "yes", -1, true)
	f.Add("invalid-key", "x", -1, false)
	f.Fuzz(func(t *testing.T, key, value string, index int, withCause bool) {
		e := diagnostics.Event[widget]{Problem: widgetBadLine, Index: index, Fields: []diagnostics.Field{{Key: key, Value: value}}}
		if withCause {
			e.Err = secretCause
		}
		line := diagnostics.RenderEvent(e)
		if strings.ContainsAny(line, "\n\r") {
			t.Fatalf("not one line: %q", line)
		}
		rest, ok := strings.CutPrefix(line, "problem=bad-line")
		if !ok {
			t.Fatalf("prefix: %q", line)
		}
		if index != diagnostics.NoIndex {
			if rest, ok = strings.CutPrefix(rest, " index="+strconv.Itoa(index)); !ok {
				t.Fatalf("index: %q", line)
			}
		}
		wantKey := key
		if !diagnostics.IsToken(key) || reserved[key] {
			wantKey = "invalid-key"
		}
		// Each of RenderEvent's own names appears exactly once, at most:
		// no field can repeat one.
		for _, name := range []string{"problem=", "index=", "cause="} {
			if n := countKey(line, name); n > 1 {
				t.Fatalf("%s appears %d times: %q", name, n, line)
			}
		}
		if rest, ok = strings.CutPrefix(rest, " "+wantKey+"="); !ok {
			t.Fatalf("key: %q", line)
		}
		quoted, err := strconv.QuotedPrefix(rest)
		if err != nil {
			t.Fatalf("value not quoted: %q", line)
		}
		if got, _ := strconv.Unquote(quoted); got != value {
			t.Fatalf("value %q read back as %q", value, got)
		}
		rest = rest[len(quoted):]
		want := ""
		if withCause {
			want = " cause=yes"
		}
		if rest != want {
			t.Fatalf("tail %q, want %q", rest, want)
		}
	})
}

// reserved holds the names RenderEvent writes itself; a field key that
// repeats one is rendered as invalid-key.
var reserved = map[string]bool{"problem": true, "index": true, "cause": true, "invalid-key": true}

// countKey counts the places name (such as "problem=") starts a key: at the
// start of line, or after a space outside a quoted value.
func countKey(line, name string) int {
	n := 0
	for i := 0; i < len(line); {
		if line[i] == '"' {
			q, err := strconv.QuotedPrefix(line[i:])
			if err != nil {
				return n
			}
			i += len(q)
			continue
		}
		if (i == 0 || line[i-1] == ' ') && strings.HasPrefix(line[i:], name) {
			n++
		}
		i++
	}
	return n
}

// A typed nil *Error is a valid error value (for example, as another
// error's cause). errors.Is, errors.As and Error() must not panic on it.
func TestTypedNilErrorDoesNotPanic(t *testing.T) {
	var typedNil *widgetError
	err := wrapper{typedNil}
	if errors.Is(err, widgetReadFailed) || errors.Is(err, fs.ErrNotExist) {
		t.Error("a nil *Error matched a problem or a cause")
	}
	var pathErr *fs.PathError
	if errors.As(err, &pathErr) {
		t.Error("errors.As found a cause inside a nil *Error")
	}
	var e *widgetError
	if !errors.As(err, &e) || e != nil {
		t.Errorf("errors.As(*Error) = %v", e)
	}
	if got := typedNil.Error(); got != diagnostics.UnknownCode {
		t.Errorf("Error() = %q", got)
	}
	if typedNil.Unwrap() != nil {
		t.Error("Unwrap of nil is not nil")
	}
	// EventOf reaches the nil through errors.As; it must report no event.
	for _, chain := range []error{typedNil, err} {
		if ev, ok := diagnostics.EventOf[widget](chain); ok {
			t.Errorf("EventOf(%T) = %+v, true; want no event", chain, ev)
		}
	}
	// The same nil as the cause of one of our own errors.
	outer := diagnostics.Wrap(widgetBadLine, typedNil)
	if !errors.Is(outer, widgetBadLine) || errors.Is(outer, widgetReadFailed) {
		t.Error("outer error lost its problem")
	}
	if outer.Error() != widgetBadLine.Error() {
		t.Errorf("outer Error() = %q", outer)
	}
}

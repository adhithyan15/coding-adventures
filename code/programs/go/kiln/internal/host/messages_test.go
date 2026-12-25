package host

import (
	"bytes"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// TestMessagesMatchTheFmtOutput: every error and every report line is
// byte-for-byte what the fmt calls the package used before wrote. The
// expected values are built with those very fmt calls (fmt is fine in
// tests: the ratchet counts only non-test files).
func TestMessagesMatchTheFmtOutput(t *testing.T) {
	for _, c := range []struct {
		got  error
		want string
	}{
		{errEventPathUnset, fmt.Errorf("GITHUB_EVENT_PATH is not set").Error()},
		{errEventNotRegular, fmt.Errorf("event file is not a regular file").Error()},
		{errEventTooLarge, fmt.Errorf("event file exceeds %d bytes", maxEventBytes).Error()},
		{errEventNoDefaultBranch, fmt.Errorf("event file has no repository.default_branch").Error()},
	} {
		if c.got.Error() != c.want {
			t.Errorf("got %q, want %q", c.got.Error(), c.want)
		}
	}

	// The report writers, over every level, with titles, multi-line
	// messages and text that needs escaping or defusing.
	events := []Event{
		{Level: Info, Message: "plain\nsecond ::line"},
		{Level: Notice, Message: "n"},
		{Level: Warning, Title: "W t", Message: "w1\nw2"},
		{Level: Error, Title: "E\nt%", Message: "e 50%\r\n::x::"},
		{Level: GroupStart, Message: "group\none"},
		{Level: GroupEnd},
		{Level: Error, Message: ""},
	}
	var gotGH, wantGH, gotPlain, wantPlain bytes.Buffer
	for _, e := range events {
		NewGitHub(nil, &gotGH).Report(e)
		fmtReportGitHub(&wantGH, e)
		reportPlain(&gotPlain, e)
		fmtReportPlain(&wantPlain, e)
	}
	if gotGH.String() != wantGH.String() {
		t.Errorf("GitHub report:\ngot  %q\nwant %q", gotGH.String(), wantGH.String())
	}
	if gotPlain.String() != wantPlain.String() {
		t.Errorf("plain report:\ngot  %q\nwant %q", gotPlain.String(), wantPlain.String())
	}
}

// fmtReportGitHub is GitHub.Report as it was, with fmt.
func fmtReportGitHub(out *bytes.Buffer, e Event) {
	cmd := func(name string) {
		props := ""
		if e.Title != "" {
			props = " title=" + escapeProperty(cleanKeepNL(e.Title))
		}
		fmt.Fprintf(out, "::%s%s::%s\n", name, props, escapeData(cleanKeepNL(e.Message)))
	}
	switch e.Level {
	case Error:
		cmd("error")
	case Warning:
		cmd("warning")
	case Notice:
		cmd("notice")
	case GroupStart:
		fmt.Fprintf(out, "::group::%s\n", escapeData(cleanKeepNL(e.Message)))
	case GroupEnd:
		fmt.Fprintln(out, "::endgroup::")
	default:
		for _, l := range lines(e.Message) {
			fmt.Fprintln(out, plainLine(l))
		}
	}
}

// fmtReportPlain is reportPlain as it was, with fmt.
func fmtReportPlain(out *bytes.Buffer, e Event) {
	switch e.Level {
	case GroupStart:
		for _, l := range lines(e.Message) {
			fmt.Fprintln(out, plainLine("== "+l+" =="))
		}
	case GroupEnd:
	default:
		prefix := map[Level]string{Warning: "warning: ", Error: "error: ", Notice: "note: "}[e.Level]
		if e.Title != "" {
			prefix += strings.Join(lines(e.Title), " ") + ": "
		}
		for _, l := range lines(e.Message) {
			fmt.Fprintln(out, plainLine(prefix+l))
		}
	}
}

// countingWriter counts Write calls.
type countingWriter struct{ writes int }

func (w *countingWriter) Write(p []byte) (int, error) { w.writes++; return len(p), nil }

// TestReportWritesOneLinePerWrite: like fmt.Fprintln, each line is one
// Write, so a line is never split between writers sharing a stream.
func TestReportWritesOneLinePerWrite(t *testing.T) {
	var w countingWriter
	NewGitHub(nil, &w).Report(Event{Level: Info, Message: "a\nb\nc"})
	reportPlain(&w, Event{Level: Error, Title: "t", Message: "x\ny"})
	NewGitHub(nil, &w).Report(Event{Level: Error, Message: "z"})
	if w.writes != 3+2+1 {
		t.Fatalf("%d writes, want 6", w.writes)
	}
}

// TestEventErrorsAreTheSentinels: eventDefaultBranch returns the message
// constants' errors, so callers can match them with errors.Is.
func TestEventErrorsAreTheSentinels(t *testing.T) {
	dir := t.TempDir()
	write := func(name, body string) string {
		p := filepath.Join(dir, name)
		if err := os.WriteFile(p, []byte(body), 0o600); err != nil {
			t.Fatal(err)
		}
		return p
	}
	for _, c := range []struct {
		path string
		want error
	}{
		{"", errEventPathUnset},
		{dir, errEventNotRegular},
		{write("big.json", strings.Repeat(" ", maxEventBytes+1)), errEventTooLarge},
		{write("none.json", `{"repository":{}}`), errEventNoDefaultBranch},
	} {
		g := NewGitHub(env(map[string]string{"GITHUB_EVENT_PATH": c.path}), nil)
		if _, err := g.eventDefaultBranch(); err != c.want {
			t.Errorf("%q: got %v, want %v", c.path, err, c.want)
		}
	}
}

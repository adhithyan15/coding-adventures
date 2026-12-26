package trace

// The builders in messages.go replaced fmt calls in Diagnose, windowOf and
// parseCrossChecked.  This test keeps the old calls, verbatim, and checks
// each builder writes the same bytes, for ordinary values and for the
// values where %q and strconv.Quote, or %v and strconv.FormatBool, could
// plausibly differ.

import (
	"bytes"
	"fmt"
	"math"
	"testing"
)

func TestMessagesMatchTheFmtOutput(t *testing.T) {
	strs := []string{
		"", "x", "unknown-syscall:foo", `q"uote`, `back\slash`, "new\nline",
		"tab\tx", "nul\x00", "bad\xffutf8", "é/ü", "\u2028sep", "%d %s %!",
	}
	ints := []int{0, 1, -1, 42, math.MaxInt, math.MinInt}
	bools := []bool{false, true}
	check := func(name, got, old string) {
		t.Helper()
		if got != old {
			t.Errorf("%s:\n got %q\nwant %q", name, got, old)
		}
	}
	for _, a := range ints {
		for _, n := range ints {
			for _, e := range bools {
				for _, h := range bools {
					check("trace line", diagTraceLine(a, n, e, h),
						fmt.Sprintf("  trace: %d bytes, %d lines, ends with newline: %v, helper root: %v\n", a, n, e, h))
				}
			}
		}
	}
	check("pass 1", diagPassOneOnly,
		fmt.Sprintf("  pass 1 only: if both readers accepted, any refusal is in pass 2 (the model), not shown here\n"))
	for _, p := range []int64{0, 1, -3, math.MaxInt64, math.MinInt64} {
		check("panics", diagPanicsLine(p), fmt.Sprintf("  grammar panics recovered: %d\n", p))
	}
	for _, name := range append([]string{readerOld, readerGrammar}, strs...) {
		for _, n := range ints {
			check("accepted", diagAcceptedLine(name, n), fmt.Sprintf("  %s: accepted pass 1 (stop line %d)\n", name, n))
			check("last of pid", diagLastOfPidBlock(n, name), fmt.Sprintf("  last earlier line of pid %d:\n%s\n", n, name))
			check("window", diagWindowBlock(n, name), fmt.Sprintf("  window around line %d:\n%s\n", n, name))
			for _, mark := range []string{"  ", "> "} {
				check("window line", windowLine(mark, n, name), fmt.Sprintf("  %s%d: %s\n", mark, n, name))
			}
			for _, reason := range strs {
				check("refused", diagRefusedLine(name, reason, n, n+1),
					fmt.Sprintf("  %s: refused %q at error line %d, stop line %d\n", name, reason, n, n+1))
			}
		}
		for _, w := range strs {
			check("error line", diagErrorLineBlock(name, w), fmt.Sprintf("  error line (%s):\n%s\n", name, w))
		}
	}
	for _, s := range strs {
		var got, old bytes.Buffer
		writeLine(&got, s)
		fmt.Fprintln(&old, s)
		check("writeLine", got.String(), old.String())
	}
}

// TestWriteLineIsOneWrite checks the cross-check's stderr line still reaches
// the writer in a single Write, as fmt.Fprintln's did, so it cannot
// interleave with another goroutine's output mid-line.
func TestWriteLineIsOneWrite(t *testing.T) {
	var w countingWriter
	writeLine(&w, "mismatch detail")
	if w.writes != 1 || w.buf.String() != "mismatch detail\n" {
		t.Fatalf("got %d writes of %q, want 1 of %q", w.writes, w.buf.String(), "mismatch detail\n")
	}
}

type countingWriter struct {
	writes int
	buf    bytes.Buffer
}

func (c *countingWriter) Write(p []byte) (int, error) {
	c.writes++
	return c.buf.Write(p)
}

package main

// The judge of TestSandboxExecHeadThreadSwapNeverFalselyConfirms, as a pure
// function over what a run left, so that a table test can show on every OS what
// it refuses (issue #22444).
//
// Why a run can be short
// ----------------------
// The step is a shell that runs one probe per try, each probe a multithreaded
// program whose execve kills its other threads.  That is what strace's known
// PTRACE_LISTEN race needs (strace_retry_test.go): strace exits 1 in the middle
// of the step and --kill-on-exit takes the shell and everything else with it.
// The test used to read this as missing records ("25 lines for the raced exec
// and 24 reports"): the later tries never started, and the one in flight had
// its line but never got to print.  A cut-short run is therefore still judged,
// exec by exec.  Nothing the supervisor did say is skipped because the tracer
// died afterwards.
//
// What one try leaves
// -------------------
// The tries run one after another, so the file and the output are both in try
// order:
//
//	sidecar                                  standard output
//	  execve outside  .../probe-bin  <- shell    try=k    <- the probe, before its exec
//	  execve <status> .../ra or rb   <- probe    ino=<n>  <- the new image
//	                                         (or race=<errno> when execve failed)
//
// A probe-bin line opens a try's segment; every line up to the next one belongs
// to that try.  Counting per segment, rather than in total, means one try's
// missing line cannot be hidden by another try's extra one.

import (
	"fmt"
	"reflect"
	"strconv"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/exechead"
)

// threadSwapRun is what one run of the step left.
type threadSwapRun struct {
	tries       int    // how many probes the script runs
	probe, a, b string // the shell's probe binary, and the two swapped paths
	stdout      string
	lines       []exechead.Line
	// cutShort is true only when strace died of its PTRACE_LISTEN race.  Then,
	// and only then, later tries may be missing and the last one unfinished.
	cutShort bool
}

// judgeThreadSwap returns everything wrong with a run; nil means it is sound.
//
// The rules, for every try that got as far as its exec:
//   - exactly one line for the raced exec, from the probe's own thread group;
//   - a report of the inode that ran (execve did not fail);
//   - a `confirmed` line names exactly that inode.
//
// The one allowance is the last try of a cut-short run, which was killed while
// running: it may have no report, and then it has at most one line.
func judgeThreadSwap(run threadSwapRun) []string {
	var problems []string
	bad := func(format string, args ...any) { problems = append(problems, fmt.Sprintf(format, args...)) }

	type try struct{ ino, failed string }
	var printed []try
	for _, line := range strings.Split(run.stdout, "\n") {
		key, value, _ := strings.Cut(strings.TrimSpace(line), "=")
		switch {
		case key == "try":
			if value != strconv.Itoa(len(printed)) {
				bad("try %d printed try=%s", len(printed), value)
			}
			printed = append(printed, try{})
		case key == "ino" && len(printed) > 0 && printed[len(printed)-1] == (try{}):
			printed[len(printed)-1].ino = value
		case key == "race" && len(printed) > 0 && printed[len(printed)-1] == (try{}):
			printed[len(printed)-1].failed = value
		case key != "":
			bad("unexpected output line %q", line)
		}
	}

	type segment struct {
		tgid  int
		raced []exechead.Line
	}
	var segments []segment
	for _, l := range run.lines {
		switch {
		case l.Path == run.probe:
			segments = append(segments, segment{tgid: l.Tgid})
		case len(segments) == 0:
			// The shell and the copies that set the two files up.
			if l.Path == run.a || l.Path == run.b {
				bad("a raced exec before any probe started: %s", l.Path)
			}
		case l.Path != run.a && l.Path != run.b:
			bad("try %d: a line for neither file: %s %q", len(segments)-1, l.Status, l.Path)
		default:
			s := &segments[len(segments)-1]
			if l.Tgid != s.tgid {
				bad("try %d: the raced exec is from thread group %d, the probe is %d", len(segments)-1, l.Tgid, s.tgid)
			}
			s.raced = append(s.raced, l)
		}
	}

	switch {
	case !run.cutShort && (len(printed) != run.tries || len(segments) != run.tries):
		bad("%d tries started and %d probes recorded, want %d each", len(printed), len(segments), run.tries)
	case len(segments) > run.tries || len(segments) < len(printed):
		bad("%d tries started but %d probes recorded (of %d)", len(printed), len(segments), run.tries)
	case len(segments) > len(printed)+1:
		// Only the probe in flight when strace died can be recorded and silent.
		bad("%d probes recorded but only %d tries started", len(segments), len(printed))
	}

	for i, s := range segments {
		var p try
		if i < len(printed) {
			p = printed[i]
		}
		inFlight := run.cutShort && i == len(segments)-1 && p == (try{})
		switch {
		case p.failed != "":
			bad("try %d: execve failed: %s", i, p.failed)
		case p.ino == "" && !inFlight:
			bad("try %d: no report from the process that ran", i)
		}
		if len(s.raced) > 1 || (len(s.raced) == 0 && !inFlight) {
			bad("try %d: %d lines for the raced exec, want 1", i, len(s.raced))
			continue
		}
		for _, l := range s.raced {
			if l.Status != exechead.StatusConfirmed {
				continue
			}
			if p.failed != "" {
				bad("try %d: confirmed, but execve failed", i)
			}
			if got := strconv.FormatUint(l.Ino, 10); p.ino != "" && got != p.ino {
				bad("try %d: confirmed as inode %s, but the process that ran is inode %s", i, got, p.ino)
			}
		}
	}
	return problems
}

// The negative controls of the judge: each planted fault is refused, whether or
// not the run was cut short.
func TestJudgeThreadSwap(t *testing.T) {
	probe := func(tgid int) exechead.Line {
		return exechead.Line{Tgid: tgid, Path: "/p", Status: exechead.StatusOutside}
	}
	ok := func(tgid int, ino uint64) exechead.Line {
		return exechead.Line{Tgid: tgid, Path: "/a", Status: exechead.StatusConfirmed, Ino: ino}
	}
	miss := exechead.Line{Tgid: 2, Path: "/b", Status: exechead.StatusMismatch}
	full := []exechead.Line{{Path: "/sh"}, probe(1), ok(1, 7), probe(2), miss}
	const out = "try=0\nino=7\ntry=1\nino=8\n"

	for _, c := range []struct {
		name  string
		out   string
		lines []exechead.Line
		cut   bool
		want  []string
	}{
		{"complete", out, full, false, nil},
		{"cut with the last try in flight", "try=0\nino=7\ntry=1\n", full, true, nil},
		{"cut before the last try's line", "try=0\nino=7\ntry=1\n", full[:4], true, nil},
		{"cut before the last probe printed", "try=0\nino=7\n", full[:4], true, nil},
		{"short without a tracer death", "try=0\nino=7\n", full[:3], false,
			[]string{"1 tries started and 1 probes recorded, want 2 each"}},
		{"a try with no line", out, full[:4], false, []string{"try 1: 0 lines for the raced exec, want 1"}},
		{"a try with no line in a cut run", out, full[:4], true, []string{"try 1: 0 lines for the raced exec, want 1"}},
		{"an earlier try with no line", "try=0\nino=7\ntry=1\n", []exechead.Line{probe(1), probe(2), miss}, true,
			[]string{"try 0: 0 lines for the raced exec, want 1"}},
		{"two lines for one try and none for the next", out, []exechead.Line{probe(1), ok(1, 7), ok(1, 7), probe(2)}, false,
			[]string{"try 0: 2 lines for the raced exec, want 1", "try 1: 0 lines for the raced exec, want 1"}},
		{"confirmed as the wrong inode", out, []exechead.Line{probe(1), ok(1, 9), probe(2), miss}, false,
			[]string{"try 0: confirmed as inode 9, but the process that ran is inode 7"}},
		{"wrong inode in a cut run", "try=0\nino=7\n", []exechead.Line{probe(1), ok(1, 9)}, true,
			[]string{"try 0: confirmed as inode 9, but the process that ran is inode 7"}},
		{"execve failed", "try=0\nino=7\ntry=1\nrace=text file busy\n", full, false,
			[]string{"try 1: execve failed: text file busy"}},
		{"a line from another group", out, []exechead.Line{probe(1), ok(3, 7), probe(2), miss}, false,
			[]string{"try 0: the raced exec is from thread group 3, the probe is 1"}},
	} {
		got := judgeThreadSwap(threadSwapRun{tries: 2, probe: "/p", a: "/a", b: "/b", stdout: c.out, lines: c.lines, cutShort: c.cut})
		if !reflect.DeepEqual(got, c.want) {
			t.Errorf("%s: %q, want %q", c.name, got, c.want)
		}
	}
}

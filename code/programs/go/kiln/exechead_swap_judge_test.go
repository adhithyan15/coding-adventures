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

// What the supervisor heard
// -------------------------
// The line rules allow the try in flight in a cut run to have no line, which by
// itself would also hide a line the supervisor lost.  So every run, cut or not,
// must balance:
//
//	Notified == Lines + Dropped
//
// Dropped counts notifications that stopped being valid before they were
// answered, so their exec never ran.  With a killable listener (the sidecar
// header's wait_killable, Linux 5.19) a signal cannot interrupt an unanswered
// notification, so a complete run has none, and a cut run can have one, the
// call in flight when everything was killed: the script is sequential, so there
// is never more than one.  An older kernel can interrupt and restart a
// notification at any time, so there Dropped has no bound; the equation and the
// per-try line rules still hold.
//
// The equation is not true of every supervisor run: a notification held behind
// another thread's exec and still held at Finish is in neither count.  Nothing
// is held here, because only one thread of each process execs.

// threadSwapRun is what one run of the step left.
type threadSwapRun struct {
	tries       int    // how many probes the script runs
	probe, a, b string // the shell's probe binary, and the two swapped paths
	stdout      string
	lines       []exechead.Line
	// notified and dropped are the supervisor's Result.Notified and .Dropped.
	notified, dropped int
	// waitKillable is the sidecar header's: only then is dropped bounded.
	waitKillable bool
	// cutShort is true only when strace died of its PTRACE_LISTEN race.  Then,
	// and only then, later tries may be missing and the last one unfinished.
	cutShort bool
}

// judgeThreadSwap returns everything wrong with a run; nil means it is sound.
//
// The rules, for every try that got as far as its exec:
//   - exactly one line for the raced exec, from the probe's own thread group;
//   - a report of the inode that ran (execve did not fail);
//   - a `confirmed` line names exactly that inode;
//   - no `failed` line for an exec whose new image reported.
//
// The one allowance is the last try of a cut-short run, which was killed while
// running: it may have no report, and then it has at most one line.
func judgeThreadSwap(run threadSwapRun) []string {
	var problems []string
	bad := func(format string, args ...any) { problems = append(problems, fmt.Sprintf(format, args...)) }

	mayDrop := 0
	if run.cutShort {
		mayDrop = 1
	}
	if run.notified != len(run.lines)+run.dropped {
		bad("notified %d, but %d lines and %d dropped", run.notified, len(run.lines), run.dropped)
	}
	if run.waitKillable && run.dropped > mayDrop {
		bad("%d notifications dropped, at most %d allowed", run.dropped, mayDrop)
	}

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
			// `failed` says the thread came back from execve in the old image.  A
			// report from the new image contradicts it, so there is no legitimate
			// case: the supervisor reads the thread's state before the exe link so
			// that a successful exec is never called failed.
			if l.Status == exechead.StatusFailed && p.ino != "" {
				bad("try %d: recorded failed, but the exec ran (inode %s)", i, p.ino)
			}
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
		// lost is how many more notifications there were than lines.
		lost, dropped int
		// interruptible marks a listener without WAIT_KILLABLE_RECV.
		interruptible bool
	}{
		{"complete", out, full, false, nil, 0, 0, false},
		{"cut with the last try in flight", "try=0\nino=7\ntry=1\n", full, true, nil, 0, 0, false},
		{"cut before the last try's line", "try=0\nino=7\ntry=1\n", full[:4], true, nil, 0, 0, false},
		{"cut before the last probe printed", "try=0\nino=7\n", full[:4], true, nil, 0, 0, false},
		{"short without a tracer death", "try=0\nino=7\n", full[:3], false,
			[]string{"1 tries started and 1 probes recorded, want 2 each"}, 0, 0, false},
		{"a try with no line", out, full[:4], false, []string{"try 1: 0 lines for the raced exec, want 1"}, 0, 0, false},
		{"a try with no line in a cut run", out, full[:4], true, []string{"try 1: 0 lines for the raced exec, want 1"}, 0, 0, false},
		{"an earlier try with no line", "try=0\nino=7\ntry=1\n", []exechead.Line{probe(1), probe(2), miss}, true,
			[]string{"try 0: 0 lines for the raced exec, want 1"}, 0, 0, false},
		{"two lines for one try and none for the next", out, []exechead.Line{probe(1), ok(1, 7), ok(1, 7), probe(2)}, false,
			[]string{"try 0: 2 lines for the raced exec, want 1", "try 1: 0 lines for the raced exec, want 1"}, 0, 0, false},
		{"confirmed as the wrong inode", out, []exechead.Line{probe(1), ok(1, 9), probe(2), miss}, false,
			[]string{"try 0: confirmed as inode 9, but the process that ran is inode 7"}, 0, 0, false},
		{"wrong inode in a cut run", "try=0\nino=7\n", []exechead.Line{probe(1), ok(1, 9)}, true,
			[]string{"try 0: confirmed as inode 9, but the process that ran is inode 7"}, 0, 0, false},
		{"execve failed", "try=0\nino=7\ntry=1\nrace=text file busy\n", full, false,
			[]string{"try 1: execve failed: text file busy"}, 0, 0, false},
		{"a line from another group", out, []exechead.Line{probe(1), ok(3, 7), probe(2), miss}, false,
			[]string{"try 0: the raced exec is from thread group 3, the probe is 1"}, 0, 0, false},
		{"execve failed yet confirmed", "try=0\nino=7\ntry=1\nrace=no such file\n", []exechead.Line{probe(1), ok(1, 7), probe(2), ok(2, 8)}, false,
			[]string{"try 1: execve failed: no such file", "try 1: confirmed, but execve failed"}, 0, 0, false},
		{"recorded failed, but it ran", out, []exechead.Line{probe(1), ok(1, 7), probe(2), {Tgid: 2, Path: "/b", Status: exechead.StatusFailed}}, false,
			[]string{"try 1: recorded failed, but the exec ran (inode 8)"}, 0, 0, false},
		{"a raced exec before any probe", out, append([]exechead.Line{ok(9, 7)}, full...), false,
			[]string{"a raced exec before any probe started: /a"}, 0, 0, false},
		{"a line for neither file", out, []exechead.Line{probe(1), ok(1, 7), probe(2), miss, {Tgid: 2, Path: "/c", Status: exechead.StatusOutside}}, false,
			[]string{`try 1: a line for neither file: outside "/c"`}, 0, 0, false},
		{"no report outside a cut run", "try=0\nino=7\ntry=1\n", full, false,
			[]string{"try 1: no report from the process that ran"}, 0, 0, false},
		{"more than one unreported probe", "", full, true,
			[]string{"2 probes recorded but only 0 tries started", "try 0: no report from the process that ran"}, 0, 0, false},
		{"a lost line in a cut run", "try=0\nino=7\ntry=1\n", full[:4], true,
			[]string{"notified 5, but 4 lines and 0 dropped"}, 1, 0, false},
		{"the call in flight was dropped", "try=0\nino=7\ntry=1\n", full[:4], true, nil, 1, 1, false},
		{"two dropped in a cut run", "try=0\nino=7\ntry=1\n", full[:4], true,
			[]string{"2 notifications dropped, at most 1 allowed"}, 2, 2, false},
		{"a drop in a complete run", out, full, false,
			[]string{"1 notifications dropped, at most 0 allowed"}, 1, 1, false},
		{"a wrong try number", "try=1\nino=7\ntry=1\nino=8\n", full, false,
			[]string{"try 0 printed try=1"}, 0, 0, false},
		{"an unexpected output line", out + "boom\n", full, false,
			[]string{`unexpected output line "boom"`}, 0, 0, false},
		{"more tries started than probes recorded", out, full[:3], true,
			[]string{"2 tries started but 1 probes recorded (of 2)"}, 0, 0, false},
		{"drops on a kernel that can interrupt", out, full, false, nil, 2, 2, true},
		{"a lost line on a kernel that can interrupt", out, full, false,
			[]string{"notified 7, but 5 lines and 1 dropped"}, 2, 1, true},
	} {
		got := judgeThreadSwap(threadSwapRun{tries: 2, probe: "/p", a: "/a", b: "/b", stdout: c.out, lines: c.lines, cutShort: c.cut,
			notified: len(c.lines) + c.lost, dropped: c.dropped, waitKillable: !c.interruptible})
		if !reflect.DeepEqual(got, c.want) {
			t.Errorf("%s: %q, want %q", c.name, got, c.want)
		}
	}
}

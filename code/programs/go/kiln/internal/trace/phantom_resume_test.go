package trace

import (
	"errors"
	"reflect"
	"strconv"
	"strings"
	"testing"
)

// The resumed phantom execve (D33a): the D33 ghost, but strace handled the
// killed thread's exit stop while it still counted the thread as inside the
// call, so it closed the call there with "<... execve resumed>) = ?" before
// the exit line.  See "A resumed phantom execve" in line.go and KILN04 section
// 4.5.
//
// Every test goes through Parse or ParseOptions, which the init hook
// (crosscheck_init_test.go) cross-checks: the old scanner and the grammar
// reader must agree on every trace below, accepted or refused.  None of them
// needs load: the race is in the text, so the text is the test.

// unknownResume is pid's execve closed at its exit stop, padded to the result
// column as strace 6.8 pads it (tabto).
func unknownResume(pid int) string {
	return strconv.Itoa(pid) + "  <... execve resumed>)             = ?\n"
}

// dropGhostLines removes every execve line and every execve resume of the
// given pids, keeping their exits: the trace the ghosts stand in for.
func dropGhostLines(text string, pids ...int) string {
	var out []string
	for _, l := range strings.SplitAfter(text, "\n") {
		drop := false
		for _, p := range pids {
			pfx := strconv.Itoa(p) + "  "
			if strings.HasPrefix(l, pfx+"execve(") || strings.HasPrefix(l, pfx+"<... execve resumed>") {
				drop = true
			}
		}
		if !drop {
			out = append(out, l)
		}
	}
	return strings.Join(out, "")
}

// The captured trace (kernel 6.18, strace 6.8, kiln sandbox-exec -- true under
// load), in helper mode: 5204 is a plain D33 ghost and 5205 a D33a one.  The
// exec block is verbatim; the prologue is the minimal helper setup the other
// helper tests use, with the capture's pids.
func TestPhantomResumeFixture(t *testing.T) {
	text := fixture(t, "phantom-resume.strace")
	got := mustHelper(t, text)
	want := mustHelper(t, dropGhostLines(text, 5204, 5205))
	if g, w := noLines(got.Events), noLines(want.Events); !reflect.DeepEqual(g, w) {
		t.Fatalf("events differ from the trace without the ghosts:\n got %+v\nwant %+v", g, w)
	}
	if !reflect.DeepEqual(got.Exits, want.Exits) {
		t.Fatalf("exits differ:\n got %+v\nwant %+v", got.Exits, want.Exits)
	}
	// The init's exec is there, once.
	n := 0
	for _, e := range got.Events {
		if e.Syscall == "execve" && e.Path == "/usr/bin/true" {
			n++
		}
	}
	if n != 1 {
		t.Fatalf("%d execs of /usr/bin/true, want 1: %+v", n, got.Events)
	}
}

// Negative control for the fixture: without the rule the captured trace is
// refused exactly as it was, result at 5205's resume (line 19), for execve.
// Each mutation below breaks one D33a rule in the captured text itself.
func TestPhantomResumeFixtureMutations(t *testing.T) {
	text := fixture(t, "phantom-resume.strace")
	const resumeLine = "5205  <... execve resumed>)             = ?\n"
	if !strings.Contains(text, resumeLine) {
		t.Fatal("fixture changed")
	}
	cases := []struct {
		name, from, to, reason string
		line                   int
	}{
		{"ghost exits 1", "5205  +++ exited with 0 +++\n", "5205  +++ exited with 1 +++\n", reasonResult, 19},
		{"ghost killed", "5205  +++ exited with 0 +++\n", "5205  +++ killed by SIGKILL +++\n", reasonResult, 19},
		{"signal before its exit", "5209  +++ exited with 0 +++\n", "5205  --- SIGURG {si_signo=SIGURG} ---\n5209  +++ exited with 0 +++\n", reasonResult, 19},
		// Both ghosts miss; the plain D33 ghost's refusal (pass 1) came first.
		{"owner fails", "5188  <... execve resumed>)             = 0\n", "5188  <... execve resumed>)             = -1 ENOEXEC (Exec format error)\n", reasonUnresumed, 18},
		{"ghost's argv differs", "5205  execve(\"/usr/bin/true\", [\"true\"]", "5205  execve(\"/usr/bin/true\", [\"tru\"]", reasonResult, 19},
		{"result unavailable", resumeLine, "5205  <... execve resumed>)             = ? <unavailable>\n", reasonUnresumed, 17},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			m := strings.Replace(text, c.from, c.to, 1)
			if m == text {
				t.Fatal("mutation did not apply")
			}
			e := refusal(t, m, true)
			if e.Reason != c.reason || e.Line != c.line {
				t.Fatalf("refused %s at line %d, want %s at %d", e.Reason, e.Line, c.reason, c.line)
			}
			if c.reason == reasonResult && e.Call != "execve" {
				t.Fatalf("call %q, want execve", e.Call)
			}
		})
	}
}

func TestPhantomResumeAccepted(t *testing.T) {
	// Plain: pid 1 leads, threads 2 and 3.
	pl := func(body string) string { return clones(1, 2, 3) + body + exited(1) }
	one := func(pid int) string { return strconv.Itoa(pid) + "  <... execve resumed>) = ?\n" }
	cases := []struct {
		name   string
		text   string
		ghosts []int
	}{
		{"resume, then exit", pl(unf(1) + unf(2) + unknownResume(2) + exited(2) + exited(3) + resumed(1)), []int{2}},
		{"one space before the result", pl(unf(1) + unf(2) + one(2) + exited(2) + exited(3) + resumed(1)), []int{2}},
		{"other pids' lines between", pl(unf(1) + unf(2) + exited(3) + unknownResume(2) + "1  --- SIGURG {si_signo=SIGURG} ---\n" + exited(2) + resumed(1)), []int{2}},
		{"the captured pair: D33a, then D33", pl(unf(1) + unf(3) + unf(2) + unknownResume(3) + exited(3) + exited(2) + resumed(1)), []int{2, 3}},
		{"both resumed", pl(unf(1) + unf(2) + unf(3) + unknownResume(3) + unknownResume(2) + exited(2) + exited(3) + resumed(1)), []int{2, 3}},
		{"captured plain text", strings.Replace(capturedPlain, exited(4289), unknownResume(4289)+exited(4289), 1), []int{4289}},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			got := mustParse(t, c.text)
			want := mustParse(t, dropGhostLines(c.text, c.ghosts...))
			for _, e := range got.Events {
				for _, p := range c.ghosts {
					if e.Pid == p {
						t.Fatalf("event for the ghost pid: %+v", e)
					}
				}
			}
			if g, w := noLines(got.Events), noLines(want.Events); !reflect.DeepEqual(g, w) {
				t.Fatalf("events differ from the trace without the ghost:\n got %+v\nwant %+v", g, w)
			}
			for _, p := range c.ghosts {
				if pr := got.Procs[p]; pr == nil || pr.Exit == nil || pr.Exit.Code != 0 {
					t.Fatalf("ghost pid %d has no exit record", p)
				}
			}
		})
	}
}

// D33a accepts nothing D33 refuses: removing the resume line from every
// accepted shape gives a D33 trace that parses to the same events and exits.
func TestPhantomResumeIsD33WithoutTheResume(t *testing.T) {
	text := clones(1, 2, 3) + unf(1) + unf(3) + unf(2) + unknownResume(3) + exited(3) + exited(2) + resumed(1) + exited(1)
	got := mustParse(t, text)
	d33 := mustParse(t, strings.Replace(text, unknownResume(3), "", 1))
	if g, w := noLines(got.Events), noLines(d33.Events); !reflect.DeepEqual(g, w) {
		t.Fatalf("events differ from D33's:\n got %+v\nwant %+v", g, w)
	}
	if !reflect.DeepEqual(got.Exits, d33.Exits) {
		t.Fatalf("exits differ from D33's")
	}
}

func TestPhantomResumeRefused(t *testing.T) {
	// Plain layout: lines 1 and 2 are the clones of threads 2 and 3, line 3 is
	// the owner's unfinished execve, line 4 the ghost's, line 5 its resume
	// (unless a case puts something between).
	own := unf(1)
	mk := func(body string) string { return clones(1, 2, 3) + body + exited(1) }
	ghostWith := func(from, to string) string { return strings.Replace(unf(2), from, to, 1) }
	relative := func(s string) string { return strings.Replace(s, `execve("/usr/bin/sh"`, `execve("sh"`, 1) }
	res := unknownResume(2)
	resWith := func(tail string) string { return "2  <... execve resumed>" + tail + "\n" }
	cases := []struct {
		name, text, reason string
		line               int
	}{
		// D33 rule 4: the owner must resume = 0.
		{"owner resumes ENOENT", mk(own + unf(2) + res + exited(2) + "1  <... execve resumed>) = -1 ENOENT (No such file or directory)\n"), reasonResult, 5},
		{"owner resumes = ?", mk(own + unf(2) + res + exited(2) + "1  <... execve resumed>) = ?\n"), reasonResult, 5},
		{"owner fails, two D33a ghosts: the earliest resume", mk(own + unf(2) + unf(3) + unknownResume(3) + unknownResume(2) + exited(2) + exited(3) +
			"1  <... execve resumed>) = -1 ENOENT (No such file or directory)\n"), reasonResult, 6},
		{"owner never resumes", mk(own + unf(2) + res + exited(2)), reasonUnresumed, 3},
		{"owner exits first", mk(own + unf(2) + res + exited(1) + exited(2)), reasonUnresumed, 3},
		{"owner resumes before the ghost exits", mk(own + unf(2) + res + resumed(1) + exited(2)), reasonResult, 5},
		// D33 rules 2 and 3: a byte-identical, earlier, absolute execve.
		{"envp address differs", mk(own + ghostWith("0x24e1f3f4ab70", "0x24e1f3f4ab71") + res + exited(2) + resumed(1)), reasonResult, 5},
		{"argv differs", mk(own + ghostWith("started", "stopped") + res + exited(2) + resumed(1)), reasonResult, 5},
		{"relative path", mk(relative(own) + relative(unf(2)) + res + exited(2) + resumed(1)), reasonResult, 5},
		{"ghost line precedes the owner's", mk(unf(2) + own + res + exited(2) + resumed(1)), reasonResult, 5},
		{"ghost with no owner at all", mk(unf(2) + res + exited(2)), reasonResult, 4},
		{"execveat", mk("1  execveat(AT_FDCWD, \"/usr/bin/sh\", [\"sh\"], 0x1, 0 <unfinished ...>\n" +
			"2  execveat(AT_FDCWD, \"/usr/bin/sh\", [\"sh\"], 0x1, 0 <unfinished ...>\n" +
			"2  <... execveat resumed>) = ?\n" + exited(2) + "1  <... execveat resumed>) = 0\n"), reasonResult, 5},
		// D33 rule 1: the exit, directly, code 0.
		{"ghost exits non-zero", mk(own + unf(2) + res + "2  +++ exited with 1 +++\n" + resumed(1)), reasonResult, 5},
		{"ghost killed by a signal", mk(own + unf(2) + res + "2  +++ killed by SIGKILL +++\n" + resumed(1)), reasonResult, 5},
		{"signal line after the resume", mk(own + unf(2) + res + "2  --- SIGURG {si_signo=SIGURG} ---\n" + exited(2) + resumed(1)), reasonResult, 5},
		{"call after the resume", mk(own + unf(2) + res + "2  stat(\"/x\", 0x1) = 0\n" + exited(2) + resumed(1)), reasonResult, 5},
		{"unfinished call after the resume", mk(own + unf(2) + res + "2  stat(\"/x\",  <unfinished ...>\n" + exited(2) + resumed(1)), reasonResult, 5},
		{"??? after the resume", mk(own + unf(2) + res + "2  ???( <unfinished ...>\n" + exited(2) + resumed(1)), reasonResult, 5},
		{"second resume", mk(own + unf(2) + res + res + exited(2) + resumed(1)), reasonUnmatched, 6},
		{"??? resume after the resume", mk(own + unf(2) + res + "2  <... ??? resumed>) = ?\n" + exited(2) + resumed(1)), reasonUnmatched, 6},
		// D33a rule 1: no signal before the resume; the resume's exact text.
		{"signal line before the resume", mk(own + unf(2) + "2  --- SIGURG {si_signo=SIGURG} ---\n" + res + exited(2) + resumed(1)), reasonResult, 6},
		{"no space before the result", mk(own + unf(2) + resWith(")= ?") + exited(2) + resumed(1)), reasonResult, 5},
		{"ERESTARTNOINTR", mk(own + unf(2) + resWith(") = ? ERESTARTNOINTR (To be restarted)") + exited(2) + resumed(1)), reasonResult, 5},
		{"result unavailable", mk(own + unf(2) + resWith(") = ? <unavailable>") + exited(2) + resumed(1)), reasonUnresumed, 4},
		{"inner unfinished marker", mk(own + unf(2) + resWith(" <unfinished ...>) = ?") + exited(2) + resumed(1)), reasonUnresumed, 4},
		{"arguments in the resume", mk(own + unf(2) + resWith(", 0) = ?") + exited(2) + resumed(1)), reasonArity, 5},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			e := refusal(t, c.text, false)
			if e.Reason != c.reason || e.Line != c.line {
				t.Fatalf("refused %s at line %d, want %s at %d\n%s", e.Reason, e.Line, c.reason, c.line, c.text)
			}
			if c.reason == reasonResult && e.Call != "execve" && e.Call != "execveat" {
				t.Fatalf("call %q, want execve", e.Call)
			}
		})
	}
}

// The ghost's thread is in another process (forked from 1): refused in pass 2
// as the trace was refused without the rule, result at the ghost's resume.
func TestPhantomResumeOtherThreadGroup(t *testing.T) {
	text := "1  clone(child_stack=NULL, flags=SIGCHLD) = 2\n" +
		unf(1) + unf(2) + unknownResume(2) + exited(2) + resumed(1) + exited(1)
	e := refusal(t, text, false)
	if e.Reason != reasonResult || e.Line != 4 || e.Call != "execve" {
		t.Fatalf("refused %s at line %d (call %q), want result at 4", e.Reason, e.Line, e.Call)
	}
}

// The trace ends after the resume, with the owner gone: the old refusal,
// result at the resume (no exit line was ever printed for the ghost).
func TestPhantomResumeTraceEnds(t *testing.T) {
	text := clones(1, 2) + unf(1) + unf(2) + unknownResume(2) + resumed(1) + exited(1)
	_, err := parseText(t, text)
	var e *Error
	if !errors.As(err, &e) || e.Reason != reasonResult || e.Line != 4 || e.Call != "execve" {
		t.Fatalf("got %v, want result at line 4", err)
	}
}

// A pending execve that has taken a D33a resume is never an owner.  Thread 3
// prints the same text after 2's resume and after the real owner (1) resumed;
// it must find no owner (unresumed at its own line, 7), not attach to 2.
func TestPhantomResumeIsNoOwner(t *testing.T) {
	text := clones(1, 2, 3) + unf(1) + unf(2) + unknownResume(2) + resumed(1) + unf(3) + exited(3) + exited(2) + exited(1)
	e := refusal(t, text, false)
	if e.Reason != reasonUnresumed || e.Line != 7 {
		t.Fatalf("refused %s at line %d, want unresumed-call at 7", e.Reason, e.Line)
	}
}

// In helper mode the ghost may not be a thread of the helper ROOT (10): the
// refusal is result at its resume, as it was.
func TestPhantomResumeRefusedInHelperMode(t *testing.T) {
	ghost := "12  execve(\"/bin/sh\", [\"sh\", \"-c\", \"make\"], 0x0 /* 1 vars */ <unfinished ...>\n" +
		"12  <... execve resumed>) = ?\n12  +++ exited with 0 +++\n"
	root := strings.Replace(capturedHelper(ghost),
		"10  unshare(CLONE_NEWUSER) = 0\n",
		"10  unshare(CLONE_NEWUSER) = 0\n10  clone(child_stack=0x7f0000001000, flags="+threadFlags+", parent_tid=[12], tls=0x1) = 12\n", 1)
	e := refusal(t, root, true)
	if e.Reason != reasonResult {
		t.Fatalf("%v at %d", e, e.Line)
	}
	if got := strings.Split(root, "\n")[e.Line-1]; got != "12  <... execve resumed>) = ?" {
		t.Fatalf("refused line %d is %q, want the ghost's resume", e.Line, got)
	}
	// The same ghost as a thread of the init (13) is accepted.
	mustHelper(t, capturedHelper(strings.ReplaceAll(ghost, "12  ", "13  ")))
}

// wholeGhost is pid's whole-line copy of the captured execve, closed "= ?": the
// D33a resume when strace printed nothing between the entry and the exit stop.
func wholeGhost(pid int) string { return strconv.Itoa(pid) + "  " + phantomExec + ") = ?\n" }

// The whole-line spelling, captured on this repository's own loop (kernel
// 6.18, strace 6.8, 40,464 runs of sandbox-exec -- true under load, once):
// 31227's phantom entry and its exit stop were printed with nothing between,
// so strace wrote one line.  The exec block is verbatim; the prologue is the
// minimal helper setup with the capture's pids.
func TestPhantomWholeFixture(t *testing.T) {
	text := fixture(t, "phantom-whole.strace")
	got := mustHelper(t, text)
	want := mustHelper(t, dropGhostLines(text, 31227))
	if g, w := noLines(got.Events), noLines(want.Events); !reflect.DeepEqual(g, w) {
		t.Fatalf("events differ from the trace without the ghost:\n got %+v\nwant %+v", g, w)
	}
	if !reflect.DeepEqual(got.Exits, want.Exits) {
		t.Fatalf("exits differ")
	}
	// Negative control: the ghost exiting 1 is refused as it was, result at
	// its line (17), for execve.
	e := refusal(t, strings.Replace(text, "31227  +++ exited with 0 +++", "31227  +++ exited with 1 +++", 1), true)
	if e.Reason != reasonResult || e.Line != 17 || e.Call != "execve" {
		t.Fatalf("refused %s at %d (call %q), want result at 17", e.Reason, e.Line, e.Call)
	}
}

func TestPhantomWholeAccepted(t *testing.T) {
	pl := func(body string) string { return clones(1, 2, 3) + body + exited(1) }
	padded := func(pid int) string { return strconv.Itoa(pid) + "  " + phantomExec + ")     = ?\n" }
	cases := []struct {
		name   string
		text   string
		ghosts []int
	}{
		{"whole line, then exit", pl(unf(1) + wholeGhost(2) + exited(2) + exited(3) + resumed(1)), []int{2}},
		{"padded", pl(unf(1) + padded(2) + exited(2) + exited(3) + resumed(1)), []int{2}},
		{"next to a split resume and a plain ghost", pl(unf(1) + wholeGhost(3) + unf(2) + unknownResume(2) + exited(3) + exited(2) + resumed(1)), []int{2, 3}},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			got := mustParse(t, c.text)
			want := mustParse(t, dropGhostLines(c.text, c.ghosts...))
			if g, w := noLines(got.Events), noLines(want.Events); !reflect.DeepEqual(g, w) {
				t.Fatalf("events differ from the trace without the ghost:\n got %+v\nwant %+v", g, w)
			}
			// The whole line is the split D33a with nothing between: same events.
			split := strings.ReplaceAll(c.text, wholeGhost(3), unf(3)+unknownResume(3))
			split = strings.ReplaceAll(split, wholeGhost(2), unf(2)+unknownResume(2))
			if c.name != "padded" {
				if g, w := noLines(got.Events), noLines(mustParse(t, split).Events); !reflect.DeepEqual(g, w) {
					t.Fatalf("events differ from the split spelling")
				}
			}
		})
	}
}

func TestPhantomWholeRefused(t *testing.T) {
	// Line 3 is the owner's unfinished execve, line 4 the whole-line ghost.
	own := unf(1)
	mk := func(body string) string { return clones(1, 2, 3) + body + exited(1) }
	whole := wholeGhost(2)
	with := func(from, to string) string { return strings.Replace(whole, from, to, 1) }
	cases := []struct {
		name, text, reason string
		line               int
	}{
		{"owner resumes ENOENT", mk(own + whole + exited(2) + "1  <... execve resumed>) = -1 ENOENT (No such file or directory)\n"), reasonResult, 4},
		{"owner never resumes", mk(own + whole + exited(2)), reasonUnresumed, 3},
		{"no owner", mk(whole + exited(2)), reasonResult, 3},
		{"ghost before the owner", mk(whole + own + exited(2) + resumed(1)), reasonResult, 3},
		{"argv differs", mk(own + with("started", "stopped") + exited(2) + resumed(1)), reasonResult, 4},
		{"relative path", mk(strings.Replace(own, `execve("/usr/bin/sh"`, `execve("sh"`, 1) + strings.Replace(whole, `execve("/usr/bin/sh"`, `execve("sh"`, 1) + exited(2) + resumed(1)), reasonResult, 4},
		{"exit non-zero", mk(own + whole + "2  +++ exited with 1 +++\n" + resumed(1)), reasonResult, 4},
		{"killed", mk(own + whole + "2  +++ killed by SIGKILL +++\n" + resumed(1)), reasonResult, 4},
		{"signal after it", mk(own + whole + "2  --- SIGURG {si_signo=SIGURG} ---\n" + exited(2) + resumed(1)), reasonResult, 4},
		{"call after it", mk(own + whole + "2  stat(\"/x\", 0x1) = 0\n" + exited(2) + resumed(1)), reasonResult, 4},
		{"resume after it", mk(own + whole + unknownResume(2) + exited(2) + resumed(1)), reasonUnmatched, 5},
		{"no space", mk(own + with(") = ?", ")= ?") + exited(2) + resumed(1)), reasonResult, 4},
		{"ERESTARTNOINTR", mk(own + with(") = ?", ") = ? ERESTARTNOINTR (To be restarted)") + exited(2) + resumed(1)), reasonResult, 4},
		{"unavailable", mk(own + with(") = ?", ") = ? <unavailable>") + exited(2) + resumed(1)), reasonUnresumed, 4},
		{"other thread group", "1  clone(child_stack=NULL, flags=SIGCHLD) = 2\n" + own + whole + exited(2) + resumed(1) + exited(1), reasonResult, 3},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			e := refusal(t, c.text, false)
			if e.Reason != c.reason || e.Line != c.line {
				t.Fatalf("refused %s at line %d, want %s at %d\n%s", e.Reason, e.Line, c.reason, c.line, c.text)
			}
			if c.reason == reasonResult && e.Call != "execve" {
				t.Fatalf("call %q, want execve", e.Call)
			}
		})
	}
}

// phantomResumeSeeds feeds FuzzParseDiff.
var phantomResumeSeeds = []string{
	clones(1, 2, 3) + unf(1) + unf(3) + unf(2) + unknownResume(3) + exited(3) + exited(2) + resumed(1) + exited(1),
	clones(1, 2) + unf(1) + unf(2) + unknownResume(2) + "2  --- SIGURG {si_signo=SIGURG} ---\n" + exited(2) + resumed(1) + exited(1),
	clones(1, 2) + unf(1) + unf(2) + unknownResume(2) + unknownResume(2) + exited(2) + resumed(1) + exited(1),
	clones(1, 2) + unf(1) + unf(2) + unknownResume(2) + resumed(1) + exited(1),
	clones(1, 2) + unf(1) + wholeGhost(2) + exited(2) + resumed(1) + exited(1),
	clones(1, 2) + unf(1) + wholeGhost(2) + "2  --- SIGURG {si_signo=SIGURG} ---\n" + exited(2) + resumed(1) + exited(1),
}

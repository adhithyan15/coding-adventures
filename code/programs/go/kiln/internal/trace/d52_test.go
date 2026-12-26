package trace

import (
	"errors"
	"strings"
	"testing"
)

// KILN04 D52: an exec the kernel restarted.
//
// The sandbox's exec listener (D48) holds every execve at syscall entry until
// the supervisor answers.  Before the supervisor has RECEIVED the notification
// the kernel's wait is interruptible, whatever WAIT_KILLABLE_RECV says, so a
// signal (the Go runtime's preemption SIGURG at the init's exec of the step)
// ends it: strace prints the attempt as `= ? ERESTARTSYS`, the signal, and then
// the same execve again.  The attempt makes no event; the pid's next call must
// be its byte-identical restart, which is judged with its interval widened to
// the first attempt's start.  Anything else is refused `result` at the attempt.
//
// No load is needed: these are the lines strace printed, written down.  Every
// Parse here also runs both readers under the cross-check hook.

const (
	d52Sh       = `execve("/bin/sh", ["sh", "-c", "make"], 0x7ffc0000 /* 6 vars */`
	d52Restart  = " = ? ERESTARTSYS (To be restarted if SA_RESTART is set)"
	d52Sig      = " --- SIGURG {si_signo=SIGURG, si_code=SI_TKILL, si_pid=1, si_uid=1000} ---\n"
	d52Openat   = `openat(AT_FDCWD, "/repo/a", O_RDONLY)`
	d52ExitLine = " +++ exited with 0 +++\n"
)

// d52Err parses text at /repo and returns the refusal (nil when accepted).
func d52Err(t *testing.T, text string, opts Options) (*Trace, *Error) {
	t.Helper()
	tr, err := parseAt(t, "/repo", text, opts)
	if err == nil {
		return tr, nil
	}
	var e *Error
	if !errors.As(err, &e) {
		t.Fatalf("not a trace error: %v", err)
	}
	return nil, e
}

func d52Execs(tr *Trace) []Event {
	var out []Event
	for _, e := range tr.Events {
		if isExecName(e.Syscall) {
			out = append(out, e)
		}
	}
	return out
}

func TestRestartedExecAccepted(t *testing.T) {
	cases := map[string]struct {
		text       string
		restarted  int
		line, from int // the restart's completion and (widened) start line
		ok         bool
	}{
		"whole attempt, whole restart": {
			"1  " + d52Sh + ")" + d52Restart + "\n1 " + d52Sig + "1  " + d52Sh + ") = 0\n1 " + d52ExitLine,
			1, 3, 1, true,
		},
		// The observed shape: another thread's line inside the attempt, and both
		// the attempt and the restart split.
		"split attempt, split restart, interleaved": {
			"1  " + d52Sh + " <unfinished ...>\n" +
				"2  tgkill(1, 1, SIGURG) = 0\n" +
				"1  <... execve resumed>)" + d52Restart + "\n" +
				"1 " + d52Sig +
				"1  " + d52Sh + " <unfinished ...>\n" +
				"2  +++ exited with 0 +++\n" +
				"1  <... execve resumed>) = 0\n" +
				"1 " + d52ExitLine,
			1, 7, 1, true,
		},
		"two interruptions": {
			"1  " + d52Sh + ")" + d52Restart + "\n1 " + d52Sig +
				"1  " + d52Sh + " <unfinished ...>\n1  <... execve resumed>)" + d52Restart + "\n1 " + d52Sig +
				"1  " + d52Sh + ") = 0\n1 " + d52ExitLine,
			2, 6, 1, true,
		},
		"the restart fails": {
			"1  " + d52Sh + ")" + d52Restart + "\n1  " + d52Sh + ") = -1 ENOENT (No such file or directory)\n1 " + d52ExitLine,
			1, 2, 1, false,
		},
		"execveat": {
			"1  execveat(AT_FDCWD, \"/bin/sh\", [\"sh\"], 0x7ffc0000 /* 6 vars */, 0)" + d52Restart + "\n" +
				"1  execveat(AT_FDCWD, \"/bin/sh\", [\"sh\"], 0x7ffc0000 /* 6 vars */, 0) = 0\n1 " + d52ExitLine,
			1, 2, 1, true,
		},
	}
	for name, c := range cases {
		t.Run(name, func(t *testing.T) {
			// The interleaved case needs pid 2 to be a thread of pid 1.
			text := c.text
			if strings.Contains(text, "2  ") {
				text = "1  clone(child_stack=NULL, flags=" + threadFlags + ") = 2\n" + text
			}
			tr, e := d52Err(t, text, Options{})
			if e != nil {
				t.Fatalf("refused: %v", e)
			}
			shift := 0
			if text != c.text {
				shift = 1
			}
			ex := d52Execs(tr)
			if len(ex) != 1 {
				t.Fatalf("%d exec events %+v, want exactly the restart", len(ex), ex)
			}
			if ex[0].Line != c.line+shift || ex[0].StartLine != c.from+shift || ex[0].Result.OK != c.ok {
				t.Fatalf("restart event line %d start %d ok %v, want %d %d %v",
					ex[0].Line, ex[0].StartLine, ex[0].Result.OK, c.line+shift, c.from+shift, c.ok)
			}
			if tr.RestartedExecs != c.restarted {
				t.Fatalf("RestartedExecs = %d, want %d", tr.RestartedExecs, c.restarted)
			}
		})
	}
}

// The sandbox helper's init window: an interrupted exec of the step is not the
// step (windowFilter sees no event); its restart is, and is judged there.
func TestRestartedExecOfTheStepInTheInitWindow(t *testing.T) {
	attempt := "11  execve(\"/bin/sh\", [\"sh\", \"-c\", \"make\"], 0x0 /* 1 vars */)" + d52Restart + "\n" +
		"11 " + d52Sig
	text := helperRootSetup + helperInitSetup + helperReExec + attempt + helperExec + helperEnd
	tr, err := parseAt(t, "/start", text, helperOpts)
	if err != nil {
		t.Fatal(err)
	}
	ex := d52Execs(tr)
	if len(ex) != 1 || ex[0].Path != "/bin/sh" || !ex[0].Result.OK || tr.RestartedExecs != 1 {
		t.Fatalf("events %+v, restarted %d", tr.Events, tr.RestartedExecs)
	}
	if se := tr.StepEvent(); se == nil || se.Line != ex[0].Line {
		t.Fatalf("the step event is %+v, want the restart", se)
	}
	// The attempt's own line (the 11th: 3 root lines, 6 setup, the re-exec)
	// starts the restart's interval.
	if want := strings.Count(helperRootSetup+helperInitSetup+helperReExec, "\n") + 1; ex[0].StartLine != want {
		t.Fatalf("StartLine %d, want %d", ex[0].StartLine, want)
	}
	// Negative control: the same window with no restart.  The init's next call
	// is its exit, which is refused at the attempt.
	bad := helperRootSetup + helperInitSetup + helperReExec + attempt + helperEnd
	if _, err := parseAt(t, "/start", bad, helperOpts); err == nil {
		t.Fatal("an exec of the step that was never restarted was accepted")
	}
}

// Every refusal is reported at the ATTEMPT's line, as `result`.
func TestRestartedExecNeighboursRefused(t *testing.T) {
	attempt := "1  " + d52Sh + ")" + d52Restart + "\n" // line 1
	cases := map[string]struct {
		text, reason string
		line         int
	}{
		"another path":             {attempt + "1  execve(\"/bin/bash\", [\"sh\", \"-c\", \"make\"], 0x7ffc0000 /* 6 vars */) = 0\n1 " + d52ExitLine, reasonResult, 1},
		"another argv byte":        {attempt + "1  execve(\"/bin/sh\", [\"sh\", \"-c\", \"makf\"], 0x7ffc0000 /* 6 vars */) = 0\n1 " + d52ExitLine, reasonResult, 1},
		"another envp":             {attempt + "1  execve(\"/bin/sh\", [\"sh\", \"-c\", \"make\"], 0x7ffc0008 /* 6 vars */) = 0\n1 " + d52ExitLine, reasonResult, 1},
		"execveat after execve":    {attempt + "1  execveat(AT_FDCWD, \"/bin/sh\", [\"sh\", \"-c\", \"make\"], 0x7ffc0000 /* 6 vars */, 0) = 0\n1 " + d52ExitLine, reasonResult, 1},
		"a call in between":        {attempt + "1  " + d52Openat + " = 3</repo/a>\n1  " + d52Sh + ") = 0\n1 " + d52ExitLine, reasonResult, 1},
		"a chdir in between":       {attempt + "1  chdir(\"/other\") = 0\n1  " + d52Sh + ") = 0\n1 " + d52ExitLine, reasonResult, 1},
		"exit without a restart":   {attempt + "1 " + d52Sig + "1 " + d52ExitLine, reasonResult, 1},
		"killed without a restart": {attempt + "1  +++ killed by SIGKILL +++\n", reasonResult, 1},
		"exit_group instead":       {attempt + "1  exit_group(0) = ?\n1 " + d52ExitLine, reasonResult, 1},
		"the trace ends":           {attempt, reasonMissingExit, 0},
		"ERESTARTNOINTR on exec":   {"1  " + d52Sh + ") = ? ERESTARTNOINTR (To be restarted)\n1  " + d52Sh + ") = 0\n1 " + d52ExitLine, reasonResult, 1},
		"ERESTARTNOHAND on exec":   {"1  " + d52Sh + ") = ? ERESTARTNOHAND (To be restarted if no handler)\n1  " + d52Sh + ") = 0\n1 " + d52ExitLine, reasonResult, 1},
		"errno name suffix":        {"1  " + d52Sh + ") = ? ERESTARTSYSX (To be restarted)\n1  " + d52Sh + ") = 0\n1 " + d52ExitLine, reasonResult, 1},
		"ERESTARTSYS on openat":    {"1  " + d52Openat + d52Restart + "\n1  " + d52Openat + " = 3</repo/a>\n1 " + d52ExitLine, reasonResult, 1},
		"ERESTARTSYS on clone":     {"1  clone(child_stack=NULL, flags=SIGCHLD)" + d52Restart + "\n1  clone(child_stack=NULL, flags=SIGCHLD) = 2\n2 " + d52ExitLine + "1 " + d52ExitLine, reasonResult, 1},
	}
	for name, c := range cases {
		t.Run(name, func(t *testing.T) {
			_, e := d52Err(t, c.text, Options{})
			if e == nil {
				t.Fatal("accepted")
			}
			if e.Reason != c.reason || e.Line != c.line {
				t.Fatalf("refused %s at line %d, want %s at %d", e.Reason, e.Line, c.reason, c.line)
			}
		})
	}
	// Two shapes pass 1 refuses before the model sees them; only refusal matters.
	for name, text := range map[string]string{
		"bare ? on exec, then the restart": "1  " + d52Sh + ") = ?\n1  " + d52Sh + ") = 0\n1 " + d52ExitLine,
		"<unavailable> on exec":            "1  " + d52Sh + ") = ? <unavailable>\n1  " + d52Sh + ") = 0\n1 " + d52ExitLine,
	} {
		if _, e := d52Err(t, text, Options{}); e == nil {
			t.Errorf("%s: accepted", name)
		}
	}
}

// The restart and the attempts are one call for D46: a sharer's chdir that
// completes between the first attempt's start and the restart is a cwd-race,
// even though it overlaps neither line on its own.  The control puts the same
// chdir before the attempt.
func TestRestartedExecIntervalCoversTheAttempts(t *testing.T) {
	clone := "1  clone(child_stack=NULL, flags=" + threadFlags + "|CLONE_FS) = 2\n"
	chdir := "2  chdir(\"/other\") = 0\n2" + d52ExitLine
	attempt := "1  " + `execve("sh", ["sh"], 0x7ffc0000 /* 6 vars */)` + d52Restart + "\n"
	restart := "1  " + `execve("sh", ["sh"], 0x7ffc0000 /* 6 vars */)` + " = 0\n"

	_, e := d52Err(t, clone+attempt+chdir+restart+"1 "+d52ExitLine, Options{})
	if e == nil || e.Reason != reasonCwdRace {
		t.Fatalf("a chdir between the attempt and the restart: %v, want %s", e, reasonCwdRace)
	}
	tr, e := d52Err(t, clone+chdir+attempt+restart+"1 "+d52ExitLine, Options{})
	if e != nil {
		t.Fatalf("control (chdir first) refused: %v", e)
	}
	if ex := d52Execs(tr); len(ex) != 1 || ex[0].Cwd != "/other" {
		t.Fatalf("control events %+v", tr.Events)
	}
}

// The D48 pairing counts exec EVENTS per pid against sidecar lines: the
// attempt is not one, so a pid with a restart has exactly as many exec events
// as completed execs (the supervisor, with a killable listener, never saw the
// attempt).  internal/traced's TestExecHeadCountsMustBeEqual pins that an
// extra line, which is what an attempt the supervisor DID see would leave,
// refuses the pid.
func TestRestartedExecIsNotAnExecEventForThePairing(t *testing.T) {
	fork := "11  clone(child_stack=NULL, flags=SIGCHLD) = 3 /* 12 in strace's PID NS */\n"
	exec := `12  execve("/tmp/x/t.test", ["t"], 0x0 /* 1 vars */)`
	end := "11  +++ exited with 0 +++\n10  +++ exited with 0 +++\n"
	text := helperRootSetup + helperInitSetup + helperReExec + helperExec + fork +
		exec + d52Restart + "\n12 " + d52Sig + exec + " = 0\n12" + d52ExitLine + end
	tr, err := parseAt(t, "/start", text, helperOpts)
	if err != nil {
		t.Fatal(err)
	}
	n := 0
	for _, e := range tr.Events {
		if e.Pid == 12 && isExecName(e.Syscall) {
			n++
			if !e.Result.OK || e.Result.Errno != "" {
				t.Fatalf("the paired event is not the completed exec: %+v", e)
			}
		}
	}
	if n != 1 {
		t.Fatalf("%d exec events for pid 12, want 1", n)
	}
}

// The trace TestSandboxExecNotifyRealStrace recorded when it failed (kernel
// 6.18, strace 6.8, four CPUs busy), verbatim.  The init (3844) hands over a
// killable listener (the "K" byte), then its exec of the step is interrupted
// by its own runtime's SIGURG: the attempt starts at line 279 and ends at 281,
// the restart starts at 283 and completes at 290.
const (
	d52FixtureDir = "/tmp/TestSandboxExecNotifyRealStrace485959998"
	d52FixturePkg = d52FixtureDir + "/001/repo/pkg"
)

var d52FixtureOpts = Options{HelperRoot: true, HelperExe: d52FixtureDir + "/002/kiln"}

func TestRestartedExecRecordedFixture(t *testing.T) {
	text := fixture(t, "exec-restart-sigurg.strace")
	if !strings.Contains(text, `iov_base="K"`) {
		t.Fatal("the fixture is not the killable-listener run")
	}
	tr, err := parseAt(t, d52FixturePkg, text, d52FixtureOpts)
	if err != nil {
		t.Fatal(err)
	}
	se := tr.StepEvent()
	if se == nil || se.Path != "/usr/bin/sh" || se.Line != 290 || se.StartLine != 279 || tr.RestartedExecs != 1 {
		t.Fatalf("step event %+v, restarted %d", se, tr.RestartedExecs)
	}
	if ex := tr.StepExit(); ex == nil || ex.Killed || ex.Code != 0 {
		t.Fatalf("step exit %+v", ex)
	}
	// Both readers, with no stricter-only divergence.
	tr2, perr, mismatch, allowed := ParseCrossChecked(strings.NewReader(text), d52FixturePkg, d52FixtureOpts)
	if perr != nil || tr2 == nil || mismatch != nil || allowed != 0 {
		t.Fatalf("cross-check: err %v, mismatch %v, allowed %d", perr, mismatch, allowed)
	}

	// Negative controls on the same bytes: the restart changed (one argv byte),
	// and the restart removed (the init's next call is then not its exec).
	restart := "3844  execve(\"/usr/bin/sh\", [\"sh\", \"-c\", \"cat " + d52FixturePkg + "/data.txt\"], 0x3ac89c025300 /* 6 vars */ <unfinished ...>\n"
	if strings.Count(text, restart) != 2 {
		t.Fatalf("the fixture does not hold the attempt and its restart as expected")
	}
	k := strings.LastIndex(text, restart)
	for name, bad := range map[string]string{
		"argv differs": text[:k] + strings.Replace(restart, "data.txt", "data.txu", 1) + text[k+len(restart):],
		"no restart":   text[:k] + text[k+len(restart):],
		"envp differs": text[:k] + strings.Replace(restart, "0x3ac89c025300", "0x3ac89c025308", 1) + text[k+len(restart):],
	} {
		_, e := d52Err(t, bad, d52FixtureOpts)
		if name == "no restart" {
			// The resumed half has no start then: pass 1 refuses the trace
			// before the model; any refusal is the point.
			if e == nil {
				t.Errorf("%s: accepted", name)
			}
			continue
		}
		if e == nil || e.Reason != reasonResult || e.Line != 281 {
			t.Errorf("%s: %v, want %s at line 281", name, e, reasonResult)
		}
	}
}

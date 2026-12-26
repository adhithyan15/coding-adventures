package trace

// D51 (KILN04 section 4.5, #22697): the sandbox helper is a Go program, and its
// scheduler may start an OS thread AFTER it has spawned the init child, however
// many threads it warmed beforehand.  That clone used to refuse the whole trace
// as helper-activity, at random, on a loaded machine.
//
// These tests need no load: the positive one replays a trace captured from a
// real loaded run (testdata/root-thread-after-spawn.strace), and the rest are
// the negative controls that show the exception is exactly as wide as the spec
// says and no wider.

import (
	"os"
	"strings"
	"testing"
)

// TestD51CapturedRootThreadAfterSpawn replays the captured trace.  It was
// recorded with strace 6.8 from `kiln sandbox-exec -- true`; paths are
// shortened, and signal lines, setup mounts and repeated stats are removed.
// The line that used to be refused is the thread 19098 creating 19104 just
// after the root's clone of the init child (19103).
func TestD51CapturedRootThreadAfterSpawn(t *testing.T) {
	data, err := os.ReadFile("testdata/root-thread-after-spawn.strace")
	if err != nil {
		t.Fatal(err)
	}
	text := string(data)
	// The fixture must still have the shape it exists for, or the test would
	// pass without exercising anything.
	spawn := strings.Index(text, "CLONE_NEWNET|SIGCHLD) = 19103")
	late := strings.Index(text, "19098 clone(")
	if spawn < 0 || late < spawn {
		t.Fatalf("the fixture lost its late thread creation: spawn at %d, thread at %d", spawn, late)
	}
	tr, err := parseAt(t, "/w/repo/pkg", text, Options{HelperRoot: true, HelperExe: "/opt/kiln/kiln"})
	if err != nil {
		t.Fatal(err)
	}
	if tr.InitPid != 19103 || tr.Procs[19104] == nil || tr.Procs[19104].Parent != 19098 {
		t.Fatalf("init %d, late thread %+v", tr.InitPid, tr.Procs[19104])
	}
	// Nothing of the root group, the late thread included, became an event.
	for _, ev := range tr.Events {
		if ev.Pid != 19103 {
			t.Fatalf("an event from outside the step: %+v", ev)
		}
	}
}

// d51Trace is a helper-mode trace in which the root does `after` (lines of pid
// 10) once the init child exists.
func d51Trace(after string) string {
	return helperRootSetup + after + helperInitSetup + helperExec + helperEnd
}

func TestD51RootThreadAfterSpawnAccepted(t *testing.T) {
	const thread = "CLONE_VM|CLONE_FS|CLONE_FILES|CLONE_SIGHAND|CLONE_THREAD|CLONE_SYSVSEM|CLONE_SETTLS"
	gone := "12  +++ exited with 0 +++\n"
	for name, after := range map[string]string{
		"clone": "10  clone(child_stack=0x1, flags=" + thread + ", tls=0x1) = 12\n" + gone,
		"split": "10  clone(child_stack=0x1, flags=" + thread + " <unfinished ...>\n" +
			"10  <... clone resumed>, tls=0x1) = 12\n" + gone,
		// The new thread may itself start one, and may make ignored calls.
		"chain": "10  clone(child_stack=0x1, flags=" + thread + ", tls=0x1) = 12\n" +
			"12  clone(child_stack=0x1, flags=" + thread + ", tls=0x1) = 14\n" +
			"14  close(3) = 0\n14  +++ exited with 0 +++\n" + gone,
	} {
		t.Run(name, func(t *testing.T) { mustHelper(t, d51Trace(after)) })
	}
}

func TestD51RootAfterSpawnStillRefused(t *testing.T) {
	const thread = "CLONE_VM|CLONE_SIGHAND|CLONE_THREAD"
	clone := func(flags, result string) string {
		return "10  clone(child_stack=0x1, flags=" + flags + ", tls=0x1) = " + result + "\n"
	}
	gone := "12  +++ exited with 0 +++\n"
	for name, c := range map[string]struct{ after, reason string }{
		// strace -f cannot follow an untraced thread: it could do anything.
		"untraced": {clone(thread+"|CLONE_UNTRACED", "12") + gone, reasonHelperActivity},
		"newns":    {clone(thread+"|CLONE_NEWNS", "12") + gone, reasonHelperActivity},
		"unknown":  {clone(thread+"|CLONE_BOGUS", "12") + gone, reasonHelperActivity},
		"numeric":  {clone(thread+"|0x400", "12") + gone, reasonHelperActivity},
		"failed":   {clone(thread, "-1 EAGAIN (Resource temporarily unavailable)"), reasonHelperActivity},
		// A second process.  These are refused before the root rule is reached
		// (helper-spawn), whatever isRuntimeThread says; TestD51IsRuntimeThread
		// pins the rule itself.
		"no THREAD": {clone("CLONE_VM|CLONE_SIGHAND", "12") + gone, reasonHelperSpawn},
		"fork":      {"10  fork() = 12\n" + gone, reasonHelperSpawn},
		"vfork":     {"10  vfork() = 12\n" + gone, reasonHelperSpawn},
		// The Go runtime makes threads with clone only, so the same good flags
		// through clone3 are refused.
		"clone3": {"10  clone3({flags=" + thread + ", child_tid=0x1, stack=0x1, stack_size=0x1}, 88) = 12\n" + gone, reasonHelperActivity},
		// The new thread is in the root group and judged like it.
		"thread stats":  {clone(thread, "12") + "12  stat(\"/y\", 0x1) = 0\n" + gone, reasonHelperActivity},
		"thread execs":  {clone(thread, "12") + "12  execve(\"/bin/sh\", [\"sh\"], 0x0) = 0\n" + gone, reasonHelperActivity},
		"thread mounts": {clone(thread, "12") + "12  mount(\"a\", \"b\", NULL, 0, NULL) = 0\n" + gone, reasonHelperActivity},
		// And it needs its exit line like every other task.
		"no exit": {clone(thread, "12"), reasonMissingExit},
	} {
		t.Run(name, func(t *testing.T) {
			wantReasonOpts(t, d51Trace(c.after), helperOpts, c.reason)
		})
	}
}

// The rule itself, one condition at a time.  The whole-trace tests above cannot
// do this: several wrong clones are refused by an earlier stage too.
func TestD51IsRuntimeThread(t *testing.T) {
	ok := result{hasVal: true, value: 12}
	// The flags of a thread the Go runtime makes, as strace prints them.
	runtimeSet := []string{"CLONE_VM", "CLONE_FS", "CLONE_FILES", "CLONE_SIGHAND", "CLONE_THREAD", "CLONE_SYSVSEM", "CLONE_SETTLS"}
	full := strings.Join(runtimeSet, "|")
	clone := func(flags string, ret result) *rawCall {
		return &rawCall{name: "clone", args: []string{"child_stack=0x1", "flags=" + flags}, ret: ret}
	}
	check := func(name string, c *rawCall, want bool) {
		if got := isRuntimeThread(c); got != want {
			t.Errorf("%s: %v, want %v", name, got, want)
		}
	}
	check("clone", clone(full, ok), true)
	check("the three required", clone("CLONE_VM|CLONE_SIGHAND|CLONE_THREAD", ok), true)

	// Success.
	check("failed", clone(full, result{hasVal: true, value: -1, errno: "EAGAIN"}), false)
	check("result unknown", clone(full, result{unknown: true}), false)
	// The name, with otherwise perfect arguments.  clone3 gets them in its own
	// spelling: the exact good flags are refused because of the call alone.
	check("clone3", &rawCall{name: "clone3", args: []string{"{flags=" + full + ", stack=0x1}", "88"}, ret: ok}, false)
	for _, n := range []string{"clone3", "fork", "vfork", "unshare"} {
		c := clone(full, ok)
		c.name = n
		check(n, c, false)
	}
	// Each required flag.
	for _, drop := range []string{"CLONE_VM", "CLONE_SIGHAND", "CLONE_THREAD"} {
		var rest []string
		for _, f := range runtimeSet {
			if f != drop {
				rest = append(rest, f)
			}
		}
		check("without "+drop, clone(strings.Join(rest, "|"), ok), false)
	}
	// The allowlist.
	for _, extra := range []string{
		"CLONE_VFORK", "CLONE_PTRACE", "CLONE_PARENT", "CLONE_INTO_CGROUP", "CLONE_PIDFD", "CLONE_CLEAR_SIGHAND",
		"CLONE_PARENT_SETTID", "CLONE_CHILD_SETTID", "CLONE_CHILD_CLEARTID", "CLONE_DETACHED", "CLONE_IO",
		"CLONE_UNTRACED", "CLONE_NEWNS", "CLONE_NEWUSER", "CLONE_NEWPID", "SIGCHLD", "CLONE_BOGUS", "0x400", "",
	} {
		check("with "+extra, clone(full+"|"+extra, ok), false)
	}
	// analyzeClone's own refusal stands even over acceptable flags.
	if runtimeThreadFlags(full, reasonCloneFlags) || !runtimeThreadFlags(full, "") {
		t.Error("the reason from analyzeClone is not what decides")
	}
}

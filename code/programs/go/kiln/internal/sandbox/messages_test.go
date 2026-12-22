package sandbox

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"math"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// The corpus every builder is checked with.  The strings are the hostile
// ones: quotes, backslashes, newlines, NUL and other control bytes, stray
// fmt verbs, the parentheses and semicolons of a sandbox profile language,
// mount-option separators, invalid UTF-8, CJK, emoji, the line and
// paragraph separators, a byte-order mark, and lengths around clip's 64
// and far past it.
var (
	msgTexts = []string{
		"", "plain", "/usr/lib", "a/b/c", `quo"te`, `back\slash`, `\"`, "two\nlines", "cr\rlf\r\n",
		"tab\there", "\x00", "nul\x00inside", "\x01\x1f\x7f", "\x1b[31mred", "ünïcødé", "日本語", "\xff\xfe",
		"\xc0\x80", "\xed\xa0\x80", "a\xffb", "\u2028\u2029", "\ufeff", "\U0001f600", "\ufffd",
		"50%d %w %v %q %s %x %#x %!", "%!w(<nil>)", "<nil>", "(allow default)", "(deny file-write*);",
		"; rm -rf /", ")(", "mode=0755,uid=0,gid=0", ",uid=0", "0755\n0 0 4294967295", "--", "-o",
		strings.Repeat("x", 63), strings.Repeat("x", 64), strings.Repeat("x", 65),
		strings.Repeat("x", 61) + "...", strings.Repeat("é", 40), strings.Repeat("ab\"\\\n\x00", 20000),
	}
	msgInts = []int{
		0, 1, -1, 2, 3, 4, 7, 255, 256, maxOutputFD, maxOutputFD + 1, InsideID, 1 << 16,
		math.MaxInt32, math.MinInt32, math.MaxInt, math.MinInt,
	}
	msgUint32s  = []uint32{0, 1, 9, 10, 15, 16, 0x7f, 0xff, 0x100, InsideID, 0xffff, 1 << 31, math.MaxUint32 - 1, math.MaxUint32}
	msgUintptrs = []uintptr{0, 1, 9, 40, 41, 63, 64, 1 << 31, ^uintptr(0) >> 1, ^uintptr(0)}
)

// msgCauses are the errors the %v and %w builders are checked with,
// including the nil error fmt writes as "<nil>" for %v.
func msgCauses() []error {
	return []error{
		errors.New(""), errors.New(`cause "with" quotes`), errors.New("two\nlines \xff"),
		errors.New("50%d %w"), fmt.Errorf("deep: %w", fs.ErrNotExist), io.ErrUnexpectedEOF,
		&os.PathError{Op: "lstat", Path: "/no\nwhere", Err: fs.ErrNotExist},
		errors.Join(errors.New("a"), errors.New("b")), nil,
	}
}

// TestMessagesMatchTheFmtOutput: every builder and constant writes byte for
// byte what the fmt call it replaced wrote.  The expected values come from
// those very calls, copied from the code before the change (fmt is fine in
// tests: the ratchet counts only non-test files).
func TestMessagesMatchTheFmtOutput(t *testing.T) {
	n := 0
	check := func(got, want string) {
		t.Helper()
		n++
		if got != want {
			t.Errorf("got  %q\nwant %q", got, want)
		}
	}
	causes := msgCauses()

	// sandbox_other.go's one constant error.
	check(errors.New(msgNativeNeedsLinux).Error(), fmt.Errorf("native sandbox execution requires linux/amd64").Error())

	for _, s := range msgTexts {
		u := s + "/v"
		w := "w" + s

		// config.go.
		check(errConfigUnknownKey(s).Error(), fmt.Errorf("config: unknown key %q", s).Error())
		check(errConfigMissingKey(s).Error(), fmt.Errorf("config: missing key %q", s).Error())
		check(errConfigDuplicateKey(s).Error(), fmt.Errorf("config: duplicate key %q", s).Error())
		check(errPathEmpty(s).Error(), fmt.Errorf("config: %s is empty", s).Error())
		check(errPathTooLong(s).Error(), fmt.Errorf("config: %s is too long", s).Error())
		check(errPathNotUTF8(s).Error(), fmt.Errorf("config: %s is not valid UTF-8", s).Error())
		check(errPathNotAbsolute(s, u).Error(), fmt.Errorf("config: %s %q is not absolute", s, u).Error())
		check(errPathNotClean(s, u).Error(), fmt.Errorf("config: %s %q is not clean", s, u).Error())
		check(errPathIsRoot(s).Error(), fmt.Errorf("config: %s must not be the filesystem root", s).Error())
		check(errPathBadChar(s, u).Error(), fmt.Errorf("config: %s %q holds a list separator or control character", s, u).Error())
		check(errKilnExeInside(s).Error(), fmt.Errorf("config: kiln_exe lies inside %q, where the build could rewrite the sandbox", s).Error())
		check(errFieldReplaced(s, u, w).Error(), fmt.Errorf("config: %s %q lies inside %s, which the sandbox replaces", s, u, w).Error())
		check(errStateRootReplaced(s, w).Error(), fmt.Errorf("config: state root %q lies inside %s, which the sandbox replaces", s, w).Error())
		check(errDuplicateStateRoot(s).Error(), fmt.Errorf("config: duplicate state root %q", s).Error())
		check(errStateRootOverlapsRepo(s).Error(), fmt.Errorf("config: state root %q overlaps repo_root", s).Error())
		check(errStateRootOverlapsTmpdir(s).Error(), fmt.Errorf("config: state root %q overlaps tmpdir", s).Error())
		check(errStateRootCoversHome(s).Error(), fmt.Errorf("config: state root %q covers home", s).Error())
		check(errDuplicateRORoot(s).Error(), fmt.Errorf("config: duplicate ro root %q", s).Error())
		check(errRORootOverlaps(s, u).Error(), fmt.Errorf("config: ro root %q overlaps %q", s, u).Error())
		check(errRORootHomeInside(s, u, w).Error(), fmt.Errorf("config: ro root %q lies beneath home %q, which lies inside %q, a place the step can write: a step could rename home's ancestors; put home elsewhere", s, u, w).Error())
		check(errRORootUnderAnchor(s, u, w).Error(), fmt.Errorf("config: ro root %q lies under %q, which also holds %q", s, u, w).Error())
		check(errRORootNested(s, u).Error(), fmt.Errorf("config: ro root %q lies inside ro root %q beneath home; list them side by side", s, u).Error())
		check(errRORootInsideBuilt(s, w).Error(), fmt.Errorf("config: ro root %q lies inside %s, which the sandbox builds itself", s, w).Error())
		check(errRORootContainsBuilt(s, w).Error(), fmt.Errorf("config: ro root %q contains %s, which the sandbox builds itself; list specific subdirectories instead", s, w).Error())
		check(errRORootServiceSockets(s).Error(), fmt.Errorf("config: ro root %q holds service sockets; list specific subdirectories instead", s).Error())
		check(errDuplicateMask(s).Error(), fmt.Errorf("config: duplicate mask %q", s).Error())
		check(errMaskNotChild(s).Error(), fmt.Errorf("config: mask %q is not a direct child of repo_root; the sandbox root holds only the checkout, ro_roots and state_roots, so a path outside them is already absent", s).Error())
		check(errMaskCovers(s, u).Error(), fmt.Errorf("config: mask %q covers %q", s, u).Error())
		check(errActionSays(s, msgNotCleanRelative).Error(), fmt.Errorf("config: action %q is not a clean relative path", s).Error())
		check(errActionSays(s, msgHoldsControl).Error(), fmt.Errorf("config: action %q holds a control character", s).Error())
		check(errActionSays(s, msgTooManyEnv).Error(), fmt.Errorf("config: action %q has too many environment entries", s).Error())
		check(errActionSays(s, msgEnvNoName).Error(), fmt.Errorf("config: action %q has an environment entry without a NAME=", s).Error())
		check(errActionSays(s, msgEnvNotText).Error(), fmt.Errorf("config: action %q has an environment entry that is not UTF-8 text", s).Error())
		check(errActionKilnVar(s, u).Error(), fmt.Errorf("config: action %q passes the Kiln variable %q to the step", s, u).Error())
		check(errActionRepeats(s, u).Error(), fmt.Errorf("config: action %q repeats the variable %q", s, u).Error())
		check(errActionNotConfigured(s).Error(), fmt.Errorf("sandbox-exec: KILN_ACTION %q is not in the configuration", s).Error())

		// entry.go.
		check(errConfigSHA(s).Error(), fmt.Errorf("sandbox-exec: --config-sha256 needs 64 lowercase hex digits, got %q", s).Error())
		check(errNeedsDescriptor(s, u).Error(), fmt.Errorf("sandbox-exec: %s needs a descriptor number, got %q", s, u).Error())
		check(errOutputKind(s, w).Error(), fmt.Errorf("sandbox-exec: %s is %s; the step's output must be a pipe", s, w).Error())
		check(errExecSays(s, msgNotWriteOnly).Error(), fmt.Errorf("sandbox-exec: %s is not open write-only", s).Error())
		check(errExecSays(s, msgNotSocket).Error(), fmt.Errorf("sandbox-exec: %s is not a socket; the exec listener goes over a connected AF_UNIX stream socket", s).Error())
		check(errExecSays(s, msgNotConnected).Error(), fmt.Errorf("sandbox-exec: %s is not a connected socket", s).Error())

		// host.go.
		check(errRunningBinary(s, u).Error(), fmt.Errorf("sandbox-exec: the running binary is %q, but the configuration names %q", s, u).Error())
		check(errWorkingDir(s, u).Error(), fmt.Errorf("sandbox-exec: the working directory %q is not the package directory %q of KILN_ACTION", s, u).Error())
		check(errConfigExposed(s).Error(), fmt.Errorf("sandbox-exec: the configuration lies inside or over %q, where a step could reach or rewrite it", s).Error())
		check(errBinaryInside(s).Error(), fmt.Errorf("sandbox-exec: the kiln binary is inside %q", s).Error())
		check(errNotCanonical(msgBinaryPath, s, u).Error(), fmt.Errorf("sandbox-exec: the kiln binary path %q is not canonical (it resolves to %q)", s, u).Error())
		check(errNotCanonical(msgConfigPath, s, u).Error(), fmt.Errorf("sandbox-exec: the configuration path %q is not canonical (it resolves to %q)", s, u).Error())
		check(errNotCanonical(w+msgSpace, s, u).Error(), fmt.Errorf("sandbox-exec: %s %q is not canonical (it resolves to %q)", w, s, u).Error())
		check(errHostPath(w, s, msgNotRealDir).Error(), fmt.Errorf("sandbox-exec: %s %q is not a real directory", w, s).Error())
		check(errHostPath(msgMaskSp, s, msgDoesNotExist).Error(), fmt.Errorf("sandbox-exec: mask %q does not exist", s).Error())
		check(errHostPath(msgMaskSp, s, msgIsSymlink).Error(), fmt.Errorf("sandbox-exec: mask %q is a symlink", s).Error())
		check(errHostPath(msgRORootWord, s, msgBeneathHomeLink).Error(), fmt.Errorf("sandbox-exec: ro root %q beneath home is a symlink; a recreated symlink is not a mount point and the step could replace it (list its target directory instead)", s).Error())

		// sandbox_linux_amd64.go, the errors with a string.
		check(errExecSays(s, msgNotOpenFD).Error(), fmt.Errorf("sandbox-exec: %s is not an open descriptor", s).Error())
		check(errors.New(s+msgNotADirectory).Error(), fmt.Errorf("%s is not a directory", s).Error())
		check(errors.New(s+msgExistsInSandbox).Error(), fmt.Errorf("%s exists in the sandbox", s).Error())

		// bpf.go.
		check(errUnknownLabel(s).Error(), fmt.Errorf("seccomp: unknown label %q", s).Error())

		for _, c := range causes {
			check(errConfigCause(c).Error(), fmt.Errorf("config: %v", c).Error())
			check(errExecCause(c).Error(), fmt.Errorf("sandbox-exec: %v", c).Error())
			check(errHostPathCause(s, u, c).Error(), fmt.Errorf("sandbox-exec: %s %q: %v", s, u, c).Error())
			check(errHostPathCause(msgMaskSp, s, c).Error(), fmt.Errorf("sandbox-exec: mask %q: %v", s, c).Error())
			check(errHostPathCause(msgRORootWord, s, c).Error(), fmt.Errorf("sandbox-exec: ro root %q: %v", s, c).Error())
			check(withCause(msgExecP+s, c).Error(), fmt.Errorf("sandbox-exec: %s: %v", s, c).Error())
			check(withCause(msgExecP+s+msgSODomain, c).Error(), fmt.Errorf("sandbox-exec: %s: SO_DOMAIN: %v", s, c).Error())
			check(withCause(msgExecP+s+msgSOType, c).Error(), fmt.Errorf("sandbox-exec: %s: SO_TYPE: %v", s, c).Error())
			check(withCause(msgExecP+s+msgFGetfl, c).Error(), fmt.Errorf("sandbox-exec: %s: F_GETFL: %v", s, c).Error())
			check(errChdir(s, c).Error(), fmt.Errorf("chdir %q: %v", s, c).Error())
			check(withCause(msgOpenSp+s, c).Error(), fmt.Errorf("open %s: %v", s, c).Error())
			check(withCause(msgWriteSp+s, c).Error(), fmt.Errorf("write %s: %v", s, c).Error())
			check(errMount(MountKind(s), u, c).Error(), fmt.Errorf("%s %q: %v", MountKind(s), u, c).Error())
			check(withCause(msgBindDev+s, c).Error(), fmt.Errorf("bind /dev/%s: %v", s, c).Error())
			check(withCause(s, c).Error(), fmt.Errorf("%s: %v", s, c).Error())
			if c != nil {
				// Every %w site has checked its error is not nil; the nil
				// case is TestWrappedUnwrapsLikeFmt's.
				check(errExec(s, c).Error(), fmt.Errorf("exec %q: %w", s, c).Error())
				check(wrap(s, c).Error(), fmt.Errorf("%s: %w", s, c).Error())
			}
		}

		for _, v := range msgInts {
			check(errFDOutOfRange(s, v, maxOutputFD).Error(), fmt.Errorf("sandbox-exec: %s %d is out of range (3 to %d; 0, 1 and 2 are the root's own streams)", s, v, maxOutputFD).Error())
			check(errFDOutOfRange(s, v, v^1).Error(), fmt.Errorf("sandbox-exec: %s %d is out of range (3 to %d; 0, 1 and 2 are the root's own streams)", s, v, v^1).Error())
			check(errNotAFUnix(s, v).Error(), fmt.Errorf("sandbox-exec: %s is not an AF_UNIX socket (domain %d)", s, v).Error())
			check(errNotSockStream(s, v).Error(), fmt.Errorf("sandbox-exec: %s is not a SOCK_STREAM socket (type %d)", s, v).Error())
			check(descriptorLabel(s, v), fmt.Sprintf("%s %d", s, v))
		}
	}

	for _, c := range causes {
		check(withCause(msgResolveBinary, c).Error(), fmt.Errorf("sandbox-exec: cannot resolve the kiln binary: %v", c).Error())
		check(withCause(msgResolveConfig, c).Error(), fmt.Errorf("sandbox-exec: cannot resolve the configuration: %v", c).Error())
		check(withCause(msgStrace, c).Error(), fmt.Errorf("strace: %v", c).Error())

		// nativeexec_linux_amd64.go.
		check(withCause(msgCallerCloexec, c).Error(), fmt.Errorf("cannot mark caller descriptors close-on-exec before native supervisor: %v", c).Error())
		check(withCause(msgSupervisorClox, c).Error(), fmt.Errorf("cannot mark supervisor descriptors close-on-exec: %v", c).Error())

		// sandbox_linux_amd64.go.
		check(withCause(msgRootCloexec, c).Error(), fmt.Errorf("cannot mark the root's descriptors close-on-exec: %v", c).Error())
		check(withCause(msgCannotStart, c).Error(), fmt.Errorf("cannot start the sandbox (are unprivileged user namespaces enabled?): %v", c).Error())
		check(withCause(msgPdeathsig, c).Error(), fmt.Errorf("PR_SET_PDEATHSIG: %v", c).Error())
		check(withCause(msgRlimitCore, c).Error(), fmt.Errorf("RLIMIT_CORE: %v", c).Error())
		check(withCause(msgUnshareFS, c).Error(), fmt.Errorf("unshare(CLONE_FS): %v", c).Error())
		check(errExecNotifyRefused(c).Error(), fmt.Errorf("%s %v", ExecNotifyRefused, c).Error())
		check(withCause(msgClosingListener, c).Error(), fmt.Errorf("closing the listener and the socket: %v", c).Error())
		check(withCause(msgNewListener, c).Error(), fmt.Errorf("seccomp(NEW_LISTENER): %v", c).Error())
		check(withCause(msgSendingListener, c).Error(), fmt.Errorf("sending the listener: %v", c).Error())
		check(withCause(msgLoopbackSocket, c).Error(), fmt.Errorf("loopback socket: %v", c).Error())
		check(withCause(msgGetIfFlags, c).Error(), fmt.Errorf("SIOCGIFFLAGS lo: %v", c).Error())
		check(withCause(msgSetIfFlags, c).Error(), fmt.Errorf("SIOCSIFFLAGS lo: %v", c).Error())
		check(withCause(msgLivenessPipe, c).Error(), fmt.Errorf("liveness pipe: %v", c).Error())
		check(withCause(msgNoNewPrivs, c).Error(), fmt.Errorf("PR_SET_NO_NEW_PRIVS: %v", c).Error())
		check(withCause(msgAmbientClear, c).Error(), fmt.Errorf("PR_CAP_AMBIENT_CLEAR_ALL: %v", c).Error())
		check(withCause(msgCapset, c).Error(), fmt.Errorf("capset: %v", c).Error())
		check(withCause(msgCapget, c).Error(), fmt.Errorf("capget: %v", c).Error())
		check(withCause(msgSeccomp, c).Error(), fmt.Errorf("seccomp: %v", c).Error())
		check(withCause(msgOpenDevNull, c).Error(), fmt.Errorf("open /dev/null: %v", c).Error())
		check(withCause(msgDup3, c).Error(), fmt.Errorf("dup3: %v", c).Error())
		check(withCause(msgCloseRange, c).Error(), fmt.Errorf("close_range: %v", c).Error())
		check(withCause(msgListingFDs, c).Error(), fmt.Errorf("listing /proc/self/fd: %v", c).Error())
		for _, v := range msgInts {
			check(errLivenessState(v, c).Error(), fmt.Errorf("liveness pipe: unexpected state (n=%d, err=%v)", v, c).Error())
			check(errFcntl(v, c).Error(), fmt.Errorf("fcntl %d: %v", v, c).Error())
		}
		for _, v := range msgUintptrs {
			check(errCapbsetDrop(v, c).Error(), fmt.Errorf("PR_CAPBSET_DROP %d: %v", v, c).Error())
		}
		if c == nil {
			continue
		}
		// The %w sites of nativeexec_linux_amd64.go, all guarded non-nil.
		check(wrap(msgStartSupervisor, c).Error(), fmt.Errorf("start native supervisor: %w", c).Error())
		check(wrap(msgWaitSupervisor, c).Error(), fmt.Errorf("wait for native supervisor: %w", c).Error())
		check(wrap(msgControlInput, c).Error(), fmt.Errorf("open supervisor control input: %w", c).Error())
		check(wrap(msgControlOutput, c).Error(), fmt.Errorf("open supervisor control output: %w", c).Error())
		check(wrap(msgTruncatedFrame, c).Error(), fmt.Errorf("truncated terminal frame: %w", c).Error())
		check(wrap(msgPidfdFailed, c).Error(), fmt.Errorf("atomic pidfd validation failed: %w", c).Error())
		check(wrap(msgInitNoReady, c).Error(), fmt.Errorf("native init could not report ready: %w", c).Error())
		check(wrap(msgCloseReady, c).Error(), fmt.Errorf("close native init ready descriptor: %w", c).Error())
		check(wrap(msgCloseGate, c).Error(), fmt.Errorf("close native init gate descriptor: %w", c).Error())
	}

	for _, v := range msgInts {
		check(errNotifyIsOutput(v).Error(), fmt.Errorf("sandbox-exec: --exec-notify-fd %d is also an output descriptor", v).Error())
		check(errStepExited(v).Error(), fmt.Errorf("native sandbox step exited with status %d", v).Error())
		check(errDataBytesSent(v).Error(), fmt.Errorf("sending the listener: %d data bytes sent, want 1", v).Error())
		for _, w := range msgInts {
			check(errWait4PID(v, w).Error(), fmt.Errorf("Wait4 returned PID %d for init %d", v, w).Error())
		}
		for _, st := range msgUint32s {
			check(errWait4Nonterminal(v, st).Error(), fmt.Errorf("Wait4 returned a nonterminal status for init %d: %#x", v, st).Error())
		}
	}
	for b := 0; b < 256; b++ {
		check(errUnknownFrame(byte(b)).Error(), fmt.Errorf("unknown supervisor frame type %d", byte(b)).Error())
	}
	for _, v := range msgUintptrs {
		check(errCapabilityRemains(v).Error(), fmt.Errorf("capability %d is still in the bounding set", v).Error())
	}
	t.Logf("%d byte checks", n)
}

// TestEnforcedTextsMatchFmt: the builders whose output the sandbox ENFORCES
// or a reader parses, rather than an error a person reads.  For these, byte
// identity is a security property, so each is checked against its old fmt
// call with hostile input, and also against a hand-written literal so that a
// change to fmt itself would not hide a change here:
//
//   - tmpfsData, devMountData: the data argument of mount(2) (plan.go);
//   - idMapLine: the line written to /proc/self/uid_map and gid_map;
//   - execFailLine, initFailLine, initListenerGoneLine, unsupportedLine:
//     the helpers' standard-error lines, which internal/record classifies.
func TestEnforcedTextsMatchFmt(t *testing.T) {
	n := 0
	check := func(what, got, want string) {
		t.Helper()
		n++
		if got != want {
			t.Errorf("%s:\ngot  %q\nwant %q", what, got, want)
		}
	}

	// The mount data, as Plan uses it.
	check("devData", devData, fmt.Sprintf("mode=0755,size=64k,nr_inodes=64,uid=%d,gid=%d", InsideID, InsideID))
	check("devData literal", devData, "mode=0755,size=64k,nr_inodes=64,uid=1000,gid=1000")
	check("devMountData", devMountData(), devData)
	for _, mode := range []string{"0755", "0700", "1777"} {
		check("tmpfsData "+mode, tmpfsData(mode), "mode="+mode+",uid=1000,gid=1000")
	}
	for _, mode := range msgTexts {
		check("tmpfsData", tmpfsData(mode), fmt.Sprintf("mode=%s,uid=%d,gid=%d", mode, InsideID, InsideID))
	}
	// Every Data string of a real plan is one the old fmt calls would have
	// built: Plan's own output, end to end.
	plan, err := Plan(testConfigForMessages())
	if err != nil {
		t.Fatalf("Plan: %v", err)
	}
	seen := 0
	for _, m := range plan {
		if m.FSType != "tmpfs" {
			continue
		}
		seen++
		if m.Kind == KindDev {
			check("plan dev data", m.Data, fmt.Sprintf("mode=0755,size=64k,nr_inodes=64,uid=%d,gid=%d", InsideID, InsideID))
			continue
		}
		if m.Kind == KindMask {
			continue // maskData, a constant fmt never built
		}
		mode, _, ok := strings.Cut(strings.TrimPrefix(m.Data, "mode="), ",")
		if !ok {
			t.Errorf("plan step %s %s: data %q has no mode", m.Kind, m.Target, m.Data)
			continue
		}
		check("plan tmpfs data", m.Data, fmt.Sprintf("mode=%s,uid=%d,gid=%d", mode, InsideID, InsideID))
	}
	if seen == 0 {
		t.Fatal("the plan mounted no tmpfs: the end-to-end check saw nothing")
	}

	// The id map: InsideID was an untyped constant, so fmt saw an int; the
	// caller's id is a uint32.
	for _, id := range msgUint32s {
		check("idMapLine", idMapLine(InsideID, id), fmt.Sprintf("%d %d 1\n", InsideID, id))
		for _, inside := range msgInts {
			check("idMapLine any inside", idMapLine(inside, id), fmt.Sprintf("%d %d 1\n", inside, id))
		}
	}
	check("idMapLine literal", idMapLine(InsideID, 4294967295), "1000 4294967295 1\n")
	check("idMapLine zero", idMapLine(InsideID, 0), "1000 0 1\n")

	// The standard-error lines, through a real io.Writer, one Write each.
	write := func(f func(w io.Writer)) (string, int) {
		var cw countingWriter
		f(&cw)
		return cw.b.String(), cw.writes
	}
	for _, c := range msgCauses() {
		got, writes := write(func(w io.Writer) { writeText(w, execFailLine(c)) })
		want, wantWrites := write(func(w io.Writer) { fmt.Fprintf(w, "kiln sandbox-exec: %v\n", c) })
		check("execFailLine", got, want)
		if writes != wantWrites {
			t.Errorf("execFailLine: %d writes, fmt made %d", writes, wantWrites)
		}
		got, writes = write(func(w io.Writer) { writeText(w, initFailLine(c)) })
		want, wantWrites = write(func(w io.Writer) { fmt.Fprintf(w, "kiln sandbox-init: %v\n", c) })
		check("initFailLine", got, want)
		if writes != wantWrites {
			t.Errorf("initFailLine: %d writes, fmt made %d", writes, wantWrites)
		}
		// The refusal the recorder classifies as the listener's own.
		got, _ = write(func(w io.Writer) { writeText(w, initFailLine(errExecNotifyRefused(c))) })
		want, _ = write(func(w io.Writer) {
			fmt.Fprintf(w, "kiln sandbox-init: %v\n", fmt.Errorf("%s %v", ExecNotifyRefused, c))
		})
		check("exec-notify refusal line", got, want)
		if !strings.HasPrefix(got, "kiln sandbox-init: exec-notify:") {
			t.Errorf("exec-notify refusal line %q lost the prefix internal/record classifies", got)
		}
	}
	got, _ := write(func(w io.Writer) { writeText(w, initListenerGoneLine()) })
	want, _ := write(func(w io.Writer) {
		fmt.Fprintf(w, "kiln sandbox-init: %s %s\n", ExecNotifyRefused, ExecNotifyListenerGone)
	})
	check("initListenerGoneLine", got, want)
	check("initListenerGoneLine literal", got, "kiln sandbox-init: exec-notify: the listener is gone (execve returned ENOSYS); the step did not run\n")
	for _, s := range msgTexts {
		for _, pair := range [][2]string{{"linux", "arm64"}, {"darwin", "amd64"}, {"windows", s}, {s, s + "x"}} {
			got, _ := write(func(w io.Writer) { writeText(w, unsupportedLine(s, pair[0], pair[1])) })
			want, _ := write(func(w io.Writer) {
				fmt.Fprintf(w, "kiln %s: the sandbox needs linux/amd64 (this is %s/%s); traced recording is Linux x64 only\n", s, pair[0], pair[1])
			})
			check("unsupportedLine", got, want)
		}
	}
	t.Logf("%d byte checks", n)
}

// countingWriter records what was written and in how many Write calls.
type countingWriter struct {
	b      strings.Builder
	writes int
}

func (w *countingWriter) Write(p []byte) (int, error) {
	w.writes++
	return w.b.Write(p)
}

// testConfigForMessages is a valid configuration whose plan mounts every
// kind of tmpfs: the scratch dirs, home and tmpdir, a root beneath home (its
// anchor), the /dev and a mask.
func testConfigForMessages() *Config {
	return &Config{
		RepoRoot:    "/work/repo",
		Home:        "/home/k",
		Tmpdir:      "/kiln-tmp",
		RoRoots:     []string{"/usr", "/home/k/.cargo/bin"},
		StateRoots:  []string{"/state/cache"},
		Masks:       []string{"/work/repo/.git"},
		EnvByAction: map[string][]string{".": {"PATH=/usr/bin"}},
		KilnExe:     "/opt/kiln/kiln",
	}
}

// TestWrappedUnwrapsLikeFmt: each %w builder unwraps to exactly the error
// fmt's %w named, so errors.Unwrap, errors.Is and errors.As agree with the
// fmt error; each %v builder, like fmt's, unwraps to nothing.
func TestWrappedUnwrapsLikeFmt(t *testing.T) {
	var syntax *json.SyntaxError
	if err := json.Unmarshal([]byte("{"), new(any)); !errors.As(err, &syntax) {
		t.Fatalf("no *json.SyntaxError to wrap: %v", err)
	}
	inner := fmt.Errorf("deep: %w", fs.ErrNotExist)
	pathErr := &os.PathError{Op: "open", Path: "/x", Err: fs.ErrPermission}
	for _, cause := range []error{inner, syntax, io.ErrUnexpectedEOF, pathErr} {
		for _, c := range []struct {
			got, old error
		}{
			{wrap("name", cause), fmt.Errorf("%s: %w", "name", cause)},
			{wrap(msgStartSupervisor, cause), fmt.Errorf("start native supervisor: %w", cause)},
			{wrap(msgWaitSupervisor, cause), fmt.Errorf("wait for native supervisor: %w", cause)},
			{wrap(msgTruncatedFrame, cause), fmt.Errorf("truncated terminal frame: %w", cause)},
			{wrap(msgCloseGate, cause), fmt.Errorf("close native init gate descriptor: %w", cause)},
			{errExec("cc", cause), fmt.Errorf("exec %q: %w", "cc", cause)},
			// Nested, as a wrap of a wrap.
			{wrap(msgWaitSupervisor, errExec("cc", cause)),
				fmt.Errorf("wait for native supervisor: %w", fmt.Errorf("exec %q: %w", "cc", cause))},
			{withCause("what", cause), fmt.Errorf("%s: %v", "what", cause)},
			{errConfigCause(cause), fmt.Errorf("config: %v", cause)},
			{errExecCause(cause), fmt.Errorf("sandbox-exec: %v", cause)},
			{errHostPathCause("mask", "/m", cause), fmt.Errorf("sandbox-exec: %s %q: %v", "mask", "/m", cause)},
			{errChdir("/c", cause), fmt.Errorf("chdir %q: %v", "/c", cause)},
			{errExecNotifyRefused(cause), fmt.Errorf("%s %v", ExecNotifyRefused, cause)},
			{errLivenessState(0, cause), fmt.Errorf("liveness pipe: unexpected state (n=%d, err=%v)", 0, cause)},
		} {
			if c.got.Error() != c.old.Error() {
				t.Errorf("text %q, fmt's %q", c.got, c.old)
			}
			gu, ou := errors.Unwrap(c.got), errors.Unwrap(c.old)
			if (gu == nil) != (ou == nil) || gu != nil && gu.Error() != ou.Error() {
				t.Errorf("%q unwraps to %v, fmt's to %v", c.got, gu, ou)
			}
			if _, many := c.old.(interface{ Unwrap() []error }); many {
				t.Errorf("%q: fmt built a multi-%%w error, which this package never mirrors", c.old)
			}
			for _, target := range []error{fs.ErrNotExist, fs.ErrPermission, io.ErrUnexpectedEOF, cause, inner} {
				if errors.Is(c.got, target) != errors.Is(c.old, target) {
					t.Errorf("%q: errors.Is(%v) = %v, fmt's %v", c.got, target, errors.Is(c.got, target), errors.Is(c.old, target))
				}
			}
			var g, o *json.SyntaxError
			if errors.As(c.got, &g) != errors.As(c.old, &o) || g != o {
				t.Errorf("%q: errors.As(*json.SyntaxError) differs from fmt's", c.got)
			}
			var gp, op *os.PathError
			if errors.As(c.got, &gp) != errors.As(c.old, &op) || gp != op {
				t.Errorf("%q: errors.As(*os.PathError) differs from fmt's", c.got)
			}
		}
	}
	// A wrap unwraps to the very error it was given, not a copy.
	if errors.Unwrap(wrap("x", inner)) != inner {
		t.Error("wrap does not unwrap to its cause")
	}
	// withCause is %v: nothing to unwrap, so the cause is unreachable.
	if errors.Unwrap(withCause("x", inner)) != nil || errors.Is(withCause("x", inner), fs.ErrNotExist) {
		t.Error("withCause must not unwrap, as fmt's percent-v did not")
	}
	// A nil %w (no call site passes one) is fmt's text and unwraps to nil,
	// rather than a panic.
	var none error
	got, old := wrap("x", none), fmt.Errorf("x: %w", none)
	if got.Error() != old.Error() || errors.Unwrap(got) != nil || errors.Unwrap(old) != nil {
		t.Errorf("nil %%w: %q unwraps to %v; fmt's %q to %v", got, errors.Unwrap(got), old, errors.Unwrap(old))
	}
}

// TestCausesStayUnreachable: the %v sites still do not wrap, end to end.
// ReadConfig's open error names a missing file, and a caller still cannot
// reach fs.ErrNotExist through it, as with fmt's %v.  The %w sites, all on
// linux/amd64, are checked end to end in messages_linux_amd64_test.go.
func TestCausesStayUnreachable(t *testing.T) {
	missing := filepath.Join(t.TempDir(), "absent.json")
	_, _, err := ReadConfig(missing)
	if err == nil || !strings.HasPrefix(err.Error(), "sandbox-exec: ") {
		t.Fatalf("ReadConfig: %v", err)
	}
	_, statErr := os.Open(missing)
	if err.Error() != fmt.Errorf("sandbox-exec: %v", statErr).Error() {
		t.Errorf("ReadConfig: %q, fmt would say %q", err, fmt.Errorf("sandbox-exec: %v", statErr))
	}
	if errors.Unwrap(err) != nil || errors.Is(err, fs.ErrNotExist) {
		t.Errorf("ReadConfig's %%v error %q became reachable", err)
	}
	_, err = ParseConfig([]byte("{"))
	if err == nil || errors.Unwrap(err) != nil {
		t.Errorf("ParseConfig: %v must not unwrap", err)
	}
}

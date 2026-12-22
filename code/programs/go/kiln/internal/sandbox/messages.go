package sandbox

// messages.go -- every sentence the sandbox package writes, in one place.
//
// KILN18 §3.5.1 keeps kiln off the fmt package (issue #21842): its verbs
// read values through reflection, which is more authority than a message
// needs.  The words live here as constants, and small builders join them
// to the values with strconv and +.  Each builder takes exactly the types
// its call site passed to fmt, so the compiler checks that a number is
// written the way its old verb wrote it:
//
//	verb       value            replacement
//	----       -----            -----------
//	%d         int              strconv.Itoa                    (itoa)
//	%d         uint32, uint8,   strconv.FormatUint(v, 10)       (utoa)
//	           uintptr
//	%#x        uint32           "0x" + strconv.FormatUint(v,16) (hexAlt)
//	%q         string           strconv.Quote                   (quote)
//	%s         string, and      the string
//	           MountKind (a string type with no methods)
//	%v         error            err.Error(), "<nil>" for nil    (causeText)
//	%w         error            wrapped (below)                 (wrap)
//
// Three of those deserve a word.
//
//   - %q of a string is strconv.Quote exactly: fmt's %q calls it when
//     neither the # nor the + flag is set, and this package never set
//     either.  Most quoted values went through clip() first; the builders
//     do not rely on that, they quote whatever they are given.
//   - %v of an error is NOT %w.  fmt.Errorf("x: %v", err) returns a plain
//     error holding err's text, and errors.Unwrap of it is nil.  withCause
//     keeps that: it returns errors.New, so nothing that used to be
//     unreachable through errors.Is becomes reachable now.  fmt writes a
//     nil error as "<nil>", and so does causeText: one site
//     (checkPipeAlive's "unexpected state") can pass a nil error.
//   - %#x of an unsigned number is "0x" and its lowercase hex digits, with
//     no padding, "0x0" for zero.  Only waitNativeInit's status uses it.
//
// # The texts that are not errors
//
// Most of what is built here is an error's text.  Seven builders are not,
// and for them byte identity is a property of the sandbox, not of a
// message (TestEnforcedTextsMatchFmt compares them with hostile input):
//
//   - tmpfsData and devMountData are the data argument of mount(2) for the
//     sandbox's scratch tmpfs mounts and its /dev: the mode and the owning
//     uid and gid the kernel applies (plan.go).
//   - idMapLine is the line written to /proc/self/uid_map and gid_map: the
//     mapping of the caller's id to InsideID (sandbox_linux_amd64.go).
//   - execFailLine, initFailLine, initListenerGoneLine and unsupportedLine
//     are the lines the helpers write to standard error.  The recorder
//     classifies strace's stderr by these prefixes
//     (internal/record/strace_stderr.go: "kiln sandbox-init: exec-notify:"
//     is a listener refusal, any other "kiln sandbox-" line is the
//     helper's), so the prefixes are a protocol.
//
// The two former fmt.Sprintf("%s %d", flag, fd) calls (descriptorLabel)
// only name a descriptor in an error.
//
// TestMessagesMatchTheFmtOutput keeps every old fmt call and checks it
// against its builder.  Keeping the sentences here is also where a
// translation would start.

import (
	"errors"
	"io"
	"strconv"
)

// wrapped is what fmt.Errorf builds for a format with exactly one %w: the
// whole text, fixed when the error is made, and the one error it unwraps
// to, so errors.Is and errors.As still reach the cause.  No message in this
// package wraps two errors (fmt's Unwrap() []error shape), so there is no
// type for that.
type wrapped struct {
	msg string
	err error
}

func (e *wrapped) Error() string { return e.msg }
func (e *wrapped) Unwrap() error { return e.err }

// wrap is fmt.Errorf(prefix + ": %w", err).  Every caller has checked that
// err is not nil; if one had not, the text is fmt's "%!w(<nil>)" and the
// error unwraps to nil, as fmt's does, rather than a panic.
func wrap(prefix string, err error) error {
	text := msgBadWrapNil
	if err != nil {
		text = err.Error()
	}
	return &wrapped{msg: prefix + msgSep + text, err: err}
}

// withCause is fmt.Errorf(prefix + ": %v", err): the same text as wrap, but
// a plain error that does not unwrap (see the note on %v at the top).
func withCause(prefix string, err error) error {
	return errors.New(prefix + msgSep + causeText(err))
}

// causeText is %v of an error: its text, or "<nil>" for a nil one.
func causeText(err error) string {
	if err == nil {
		return msgNil
	}
	return err.Error()
}

func itoa(v int) string          { return strconv.Itoa(v) }
func utoa(v uint64) string       { return strconv.FormatUint(v, 10) }
func hexAlt(v uint32) string     { return msgHexPrefix + strconv.FormatUint(uint64(v), 16) }
func quote(s string) string      { return strconv.Quote(s) }
func configQ(head string) string { return msgConfigP + head }

// writeText writes s in one Write, as the fmt.Fprintf it replaces did, and
// like it ignores the write's error: the line is the helper's last word,
// with nowhere else to go.
func writeText(w io.Writer, s string) { _, _ = io.WriteString(w, s) }

// The words.
const (
	msgSep        = ": "
	msgSpace      = " "
	msgNewline    = "\n"
	msgNil        = "<nil>"
	msgBadWrapNil = "%!w(<nil>)"
	msgHexPrefix  = "0x"
	msgSlash      = "/"

	msgConfigP = "config: "
	msgExecP   = "sandbox-exec: "

	// config.go
	msgConfig             = "config"
	msgUnknownKey         = "unknown key "
	msgMissingKey         = "missing key "
	msgDuplicateKey       = "duplicate key "
	msgIsEmpty            = " is empty"
	msgIsTooLong          = " is too long"
	msgNotUTF8            = " is not valid UTF-8"
	msgNotAbsolute        = " is not absolute"
	msgNotClean           = " is not clean"
	msgNotFSRoot          = " must not be the filesystem root"
	msgListSepOrCtl       = " holds a list separator or control character"
	msgKilnExeInside      = "kiln_exe lies inside "
	msgCouldRewrite       = ", where the build could rewrite the sandbox"
	msgLiesInside         = " lies inside "
	msgSandboxReplaces    = ", which the sandbox replaces"
	msgStateRoot          = "state root "
	msgDuplicateStateRoot = "duplicate state root "
	msgOverlapsRepoRoot   = " overlaps repo_root"
	msgOverlapsTmpdir     = " overlaps tmpdir"
	msgCoversHome         = " covers home"
	msgDuplicateRORoot    = "duplicate ro root "
	msgRORoot             = "ro root "
	msgOverlaps           = " overlaps "
	msgBeneathHome        = " lies beneath home "
	msgWhichLiesInside    = ", which lies inside "
	msgRenameAncestors    = ", a place the step can write: a step could rename home's ancestors; put home elsewhere"
	msgLiesUnder          = " lies under "
	msgWhichAlsoHolds     = ", which also holds "
	msgInsideRORoot       = " lies inside ro root "
	msgSideBySide         = " beneath home; list them side by side"
	msgSandboxBuilds      = ", which the sandbox builds itself"
	msgContains           = " contains "
	msgListSubdirs        = ", which the sandbox builds itself; list specific subdirectories instead"
	msgServiceSockets     = " holds service sockets; list specific subdirectories instead"
	msgDuplicateMask      = "duplicate mask "
	msgMask               = "mask "
	msgNotDirectChild     = " is not a direct child of repo_root; the sandbox root holds only the checkout, ro_roots and state_roots, so a path outside them is already absent"
	msgCovers             = " covers "
	msgAction             = "action "
	msgNotCleanRelative   = " is not a clean relative path"
	msgHoldsControl       = " holds a control character"
	msgTooManyEnv         = " has too many environment entries"
	msgEnvNoName          = " has an environment entry without a NAME="
	msgEnvNotText         = " has an environment entry that is not UTF-8 text"
	msgPassesKilnVar      = " passes the Kiln variable "
	msgToTheStep          = " to the step"
	msgRepeatsVar         = " repeats the variable "
	msgKilnActionQ        = "KILN_ACTION "
	msgNotInConfig        = " is not in the configuration"

	// entry.go
	msgConfigSHANeeds  = "--config-sha256 needs 64 lowercase hex digits, got "
	msgExecNotifyFDSp  = "--exec-notify-fd "
	msgAlsoOutput      = " is also an output descriptor"
	msgNeedsDescriptor = " needs a descriptor number, got "
	msgOutOfRange3To   = " is out of range (3 to "
	msgRootsOwnStreams = "; 0, 1 and 2 are the root's own streams)"
	msgIs              = " is "
	msgMustBePipe      = "; the step's output must be a pipe"
	msgNotWriteOnly    = " is not open write-only"
	msgNotSocket       = " is not a socket; the exec listener goes over a connected AF_UNIX stream socket"
	msgNotAFUnix       = " is not an AF_UNIX socket (domain "
	msgNotSockStream   = " is not a SOCK_STREAM socket (type "
	msgCloseParen      = ")"
	msgNotConnected    = " is not a connected socket"
	msgSandboxExec     = "sandbox-exec"

	// host.go
	msgRunningBinary    = "the running binary is "
	msgConfigNames      = ", but the configuration names "
	msgWorkingDir       = "the working directory "
	msgNotPackageDir    = " is not the package directory "
	msgOfKilnAction     = " of KILN_ACTION"
	msgConfigInsideOver = "the configuration lies inside or over "
	msgStepCouldReach   = ", where a step could reach or rewrite it"
	msgResolveBinary    = msgExecP + "cannot resolve the kiln binary"
	msgBinaryInside     = "the kiln binary is inside "
	msgBinaryPath       = "the kiln binary path "
	msgNotCanonical     = " is not canonical (it resolves to "
	msgResolveConfig    = msgExecP + "cannot resolve the configuration"
	msgConfigPath       = "the configuration path "
	msgNotRealDir       = " is not a real directory"
	msgMaskSp           = "mask"
	msgDoesNotExist     = " does not exist"
	msgIsSymlink        = " is a symlink"
	msgRORootWord       = "ro root"
	msgBeneathHomeLink  = " beneath home is a symlink; a recreated symlink is not a mount point and the step could replace it (list its target directory instead)"

	// nativeexec_linux_amd64.go and sandbox_other.go
	msgCallerCloexec    = "cannot mark caller descriptors close-on-exec before native supervisor"
	msgStartSupervisor  = "start native supervisor"
	msgWaitSupervisor   = "wait for native supervisor"
	msgStepExited       = "native sandbox step exited with status "
	msgControlInput     = "open supervisor control input"
	msgControlOutput    = "open supervisor control output"
	msgTruncatedFrame   = "truncated terminal frame"
	msgUnknownFrame     = "unknown supervisor frame type "
	msgSupervisorClox   = "cannot mark supervisor descriptors close-on-exec"
	msgPidfdFailed      = "atomic pidfd validation failed"
	msgWait4PID         = "Wait4 returned PID "
	msgForInit          = " for init "
	msgWait4Nonterm     = "Wait4 returned a nonterminal status for init "
	msgInitNoReady      = "native init could not report ready"
	msgCloseReady       = "close native init ready descriptor"
	msgCloseGate        = "close native init gate descriptor"
	msgNativeNeedsLinux = "native sandbox execution requires linux/amd64"

	// plan.go: the data of mount(2), not messages.
	msgTmpfsMode = "mode="
	msgUIDOpt    = ",uid="
	msgGIDOpt    = ",gid="
	msgDevOpts   = "mode=0755,size=64k,nr_inodes=64,uid="

	// sandbox_linux_amd64.go: the lines on standard error.
	msgExecLine        = "kiln sandbox-exec: "
	msgInitLine        = "kiln sandbox-init: "
	msgKiln            = "kiln "
	msgNeedsLinuxAMD64 = ": the sandbox needs linux/amd64 (this is "
	msgLinuxX64Only    = "); traced recording is Linux x64 only\n"

	// sandbox_linux_amd64.go: the id map line, not a message.
	msgIDMapTail = " 1\n"

	// sandbox_linux_amd64.go: the errors.
	msgRootCloexec     = "cannot mark the root's descriptors close-on-exec"
	msgCannotStart     = "cannot start the sandbox (are unprivileged user namespaces enabled?)"
	msgNotOpenFD       = " is not an open descriptor"
	msgSODomain        = ": SO_DOMAIN"
	msgSOType          = ": SO_TYPE"
	msgFGetfl          = ": F_GETFL"
	msgPdeathsig       = "PR_SET_PDEATHSIG"
	msgRlimitCore      = "RLIMIT_CORE"
	msgUnshareFS       = "unshare(CLONE_FS)"
	msgChdirSp         = "chdir "
	msgClosingListener = "closing the listener and the socket"
	msgNewListener     = "seccomp(NEW_LISTENER)"
	msgSendingListener = "sending the listener"
	msgDataBytesSent   = "sending the listener: "
	msgWant1           = " data bytes sent, want 1"
	msgOpenSp          = "open "
	msgWriteSp         = "write "
	msgNotADirectory   = " is not a directory"
	msgBindDev         = "bind /dev/"
	msgExistsInSandbox = " exists in the sandbox"
	msgLoopbackSocket  = "loopback socket"
	msgGetIfFlags      = "SIOCGIFFLAGS lo"
	msgSetIfFlags      = "SIOCSIFFLAGS lo"
	msgLivenessPipe    = "liveness pipe"
	msgUnexpectedN     = "liveness pipe: unexpected state (n="
	msgCommaErr        = ", err="
	msgNoNewPrivs      = "PR_SET_NO_NEW_PRIVS"
	msgCapbsetDrop     = "PR_CAPBSET_DROP "
	msgAmbientClear    = "PR_CAP_AMBIENT_CLEAR_ALL"
	msgCapset          = "capset"
	msgCapabilitySp    = "capability "
	msgStillBounding   = " is still in the bounding set"
	msgCapget          = "capget"
	msgSeccomp         = "seccomp"
	msgOpenDevNull     = "open /dev/null"
	msgDup3            = "dup3"
	msgCloseRange      = "close_range"
	msgListingFDs      = "listing /proc/self/fd"
	msgFcntlSp         = "fcntl "
	msgExecSp          = "exec "

	// strace.go and bpf.go
	msgStrace       = "strace"
	msgUnknownLabel = "seccomp: unknown label "
)

// --- config.go -------------------------------------------------------------

func errConfigUnknownKey(k string) error { return errors.New(configQ(msgUnknownKey + quote(k))) }
func errConfigMissingKey(k string) error { return errors.New(configQ(msgMissingKey + quote(k))) }
func errConfigDuplicateKey(k string) error {
	return errors.New(configQ(msgDuplicateKey + quote(k)))
}

// errConfigCause is fmt.Errorf("config: %v", err): the decoder's error, as
// text, not wrapped.
func errConfigCause(err error) error { return withCause(msgConfig, err) }

// checkPath's sentences: what is a field name ("repo_root", "ro root").
func errPathEmpty(what string) error   { return errors.New(configQ(what + msgIsEmpty)) }
func errPathTooLong(what string) error { return errors.New(configQ(what + msgIsTooLong)) }
func errPathNotUTF8(what string) error { return errors.New(configQ(what + msgNotUTF8)) }
func errPathNotAbsolute(what, p string) error {
	return errors.New(configQ(what + msgSpace + quote(p) + msgNotAbsolute))
}
func errPathNotClean(what, p string) error {
	return errors.New(configQ(what + msgSpace + quote(p) + msgNotClean))
}
func errPathIsRoot(what string) error { return errors.New(configQ(what + msgNotFSRoot)) }
func errPathBadChar(what, p string) error {
	return errors.New(configQ(what + msgSpace + quote(p) + msgListSepOrCtl))
}

// Validate's sentences.
func errKilnExeInside(w string) error {
	return errors.New(configQ(msgKilnExeInside + quote(w) + msgCouldRewrite))
}
func errFieldReplaced(what, p, r string) error {
	return errors.New(configQ(what + msgSpace + quote(p) + msgLiesInside + r + msgSandboxReplaces))
}
func errStateRootReplaced(s, r string) error {
	return errors.New(configQ(msgStateRoot + quote(s) + msgLiesInside + r + msgSandboxReplaces))
}
func errDuplicateStateRoot(s string) error {
	return errors.New(configQ(msgDuplicateStateRoot + quote(s)))
}
func errStateRootOverlapsRepo(s string) error {
	return errors.New(configQ(msgStateRoot + quote(s) + msgOverlapsRepoRoot))
}
func errStateRootOverlapsTmpdir(s string) error {
	return errors.New(configQ(msgStateRoot + quote(s) + msgOverlapsTmpdir))
}
func errStateRootCoversHome(s string) error {
	return errors.New(configQ(msgStateRoot + quote(s) + msgCoversHome))
}
func errDuplicateRORoot(r string) error { return errors.New(configQ(msgDuplicateRORoot + quote(r))) }
func errRORootOverlaps(r, o string) error {
	return errors.New(configQ(msgRORoot + quote(r) + msgOverlaps + quote(o)))
}
func errRORootHomeInside(r, home, o string) error {
	return errors.New(configQ(msgRORoot + quote(r) + msgBeneathHome + quote(home) + msgWhichLiesInside + quote(o) + msgRenameAncestors))
}
func errRORootUnderAnchor(r, anchor, o string) error {
	return errors.New(configQ(msgRORoot + quote(r) + msgLiesUnder + quote(anchor) + msgWhichAlsoHolds + quote(o)))
}
func errRORootNested(r, o string) error {
	return errors.New(configQ(msgRORoot + quote(r) + msgInsideRORoot + quote(o) + msgSideBySide))
}
func errRORootInsideBuilt(r, o string) error {
	return errors.New(configQ(msgRORoot + quote(r) + msgLiesInside + o + msgSandboxBuilds))
}
func errRORootContainsBuilt(r, o string) error {
	return errors.New(configQ(msgRORoot + quote(r) + msgContains + o + msgListSubdirs))
}
func errRORootServiceSockets(r string) error {
	return errors.New(configQ(msgRORoot + quote(r) + msgServiceSockets))
}
func errDuplicateMask(m string) error { return errors.New(configQ(msgDuplicateMask + quote(m))) }
func errMaskNotChild(m string) error {
	return errors.New(configQ(msgMask + quote(m) + msgNotDirectChild))
}
func errMaskCovers(m, keep string) error {
	return errors.New(configQ(msgMask + quote(m) + msgCovers + quote(keep)))
}

// checkAction's and checkEnv's sentences.
func errActionSays(a, text string) error { return errors.New(configQ(msgAction + quote(a) + text)) }
func errActionKilnVar(a, name string) error {
	return errActionSays(a, msgPassesKilnVar+quote(name)+msgToTheStep)
}
func errActionRepeats(a, name string) error { return errActionSays(a, msgRepeatsVar+quote(name)) }

func errActionNotConfigured(a string) error {
	return errors.New(msgExecP + msgKilnActionQ + quote(a) + msgNotInConfig)
}

// --- entry.go --------------------------------------------------------------

func errConfigSHA(s string) error { return errors.New(msgExecP + msgConfigSHANeeds + quote(s)) }

func errNotifyIsOutput(fd int) error {
	return errors.New(msgExecP + msgExecNotifyFDSp + itoa(fd) + msgAlsoOutput)
}

func errNeedsDescriptor(flag, s string) error {
	return errors.New(msgExecP + flag + msgNeedsDescriptor + quote(s))
}

func errFDOutOfRange(flag string, n, limit int) error {
	return errors.New(msgExecP + flag + msgSpace + itoa(n) + msgOutOfRange3To + itoa(limit) + msgRootsOwnStreams)
}

func errOutputKind(what, kind string) error {
	return errors.New(msgExecP + what + msgIs + kind + msgMustBePipe)
}

// errExecSays is "sandbox-exec: <what><text>" for a sentence about one
// descriptor with no other value.
func errExecSays(what, text string) error { return errors.New(msgExecP + what + text) }

func errNotAFUnix(what string, domain int) error {
	return errors.New(msgExecP + what + msgNotAFUnix + itoa(domain) + msgCloseParen)
}

func errNotSockStream(what string, sockType int) error {
	return errors.New(msgExecP + what + msgNotSockStream + itoa(sockType) + msgCloseParen)
}

// errExecCause is fmt.Errorf("sandbox-exec: %v", err).
func errExecCause(err error) error { return withCause(msgSandboxExec, err) }

// --- host.go ---------------------------------------------------------------

func errRunningBinary(exe, want string) error {
	return errors.New(msgExecP + msgRunningBinary + quote(exe) + msgConfigNames + quote(want))
}

func errWorkingDir(cwd, want string) error {
	return errors.New(msgExecP + msgWorkingDir + quote(cwd) + msgNotPackageDir + quote(want) + msgOfKilnAction)
}

func errConfigExposed(w string) error {
	return errors.New(msgExecP + msgConfigInsideOver + quote(w) + msgStepCouldReach)
}

func errBinaryInside(w string) error { return errors.New(msgExecP + msgBinaryInside + quote(w)) }

// errNotCanonical is "sandbox-exec: <head>%q is not canonical (it resolves
// to %q)": head is "the kiln binary path ", "the configuration path " or
// "<what> ".
func errNotCanonical(head, p, real string) error {
	return errors.New(msgExecP + head + quote(p) + msgNotCanonical + quote(real) + msgCloseParen)
}

// errHostPath is "sandbox-exec: <what> %q<text>".
func errHostPath(what, p, text string) error {
	return errors.New(msgExecP + what + msgSpace + quote(p) + text)
}

// errHostPathCause is fmt.Errorf("sandbox-exec: %s %q: %v", what, p, err).
func errHostPathCause(what, p string, err error) error {
	return withCause(msgExecP+what+msgSpace+quote(p), err)
}

// --- nativeexec_linux_amd64.go ---------------------------------------------

func errStepExited(code int) error { return errors.New(msgStepExited + itoa(code)) }

func errUnknownFrame(b byte) error { return errors.New(msgUnknownFrame + utoa(uint64(b))) }

func errWait4PID(got, pid int) error {
	return errors.New(msgWait4PID + itoa(got) + msgForInit + itoa(pid))
}

// errWait4Nonterminal writes the status as %#x did: "0x" and lowercase hex.
func errWait4Nonterminal(pid int, status uint32) error {
	return errors.New(msgWait4Nonterm + itoa(pid) + msgSep + hexAlt(status))
}

// --- plan.go: mount data ---------------------------------------------------

// tmpfsData is the option string of one of our scratch tmpfs mounts.  The
// owner is the mapped id so the step can write; the mode keeps others out of
// $HOME and lets TMPDIR be shared like a normal /tmp.  It is the data
// argument of mount(2), byte for byte what
// fmt.Sprintf("mode=%s,uid=%d,gid=%d", mode, InsideID, InsideID) wrote.
func tmpfsData(mode string) string {
	return msgTmpfsMode + mode + msgUIDOpt + itoa(InsideID) + msgGIDOpt + itoa(InsideID)
}

// devMountData bounds the minimal /dev and makes it the step's: what
// fmt.Sprintf("mode=0755,size=64k,nr_inodes=64,uid=%d,gid=%d", InsideID,
// InsideID) wrote.
func devMountData() string { return msgDevOpts + itoa(InsideID) + msgGIDOpt + itoa(InsideID) }

// --- sandbox_linux_amd64.go and sandbox_other.go: standard error -----------

// execFailLine is fmt.Fprintf(stderr, "kiln sandbox-exec: %v\n", err)'s text.
func execFailLine(err error) string { return msgExecLine + causeText(err) + msgNewline }

// initFailLine is fmt.Fprintf(stderr, "kiln sandbox-init: %v\n", err)'s text.
func initFailLine(err error) string { return msgInitLine + causeText(err) + msgNewline }

// initListenerGoneLine is fmt.Fprintf(stderr, "kiln sandbox-init: %s %s\n",
// ExecNotifyRefused, ExecNotifyListenerGone)'s text.
func initListenerGoneLine() string {
	return msgInitLine + ExecNotifyRefused + msgSpace + ExecNotifyListenerGone + msgNewline
}

// unsupportedLine is the refusal sandbox_other.go writes on every platform
// but linux/amd64.
func unsupportedLine(cmd, goos, goarch string) string {
	return msgKiln + cmd + msgNeedsLinuxAMD64 + goos + msgSlash + goarch + msgLinuxX64Only
}

// --- sandbox_linux_amd64.go: the id map ------------------------------------

// idMapLine is the one line written to /proc/self/uid_map or gid_map:
// "<inside> <outside> 1\n", what fmt.Sprintf("%d %d 1\n", InsideID, id)
// wrote.  InsideID is an untyped constant, so fmt saw an int.
func idMapLine(inside int, outside uint32) string {
	return itoa(inside) + msgSpace + utoa(uint64(outside)) + msgIDMapTail
}

// --- sandbox_linux_amd64.go: errors ----------------------------------------

// descriptorLabel is the former fmt.Sprintf("%s %d", flag, fd): the name of
// a descriptor in an error ("--stdout-fd 5"), nothing more.
func descriptorLabel(flag string, fd int) string { return flag + msgSpace + itoa(fd) }

func errExecNotifyRefused(err error) error {
	return errors.New(ExecNotifyRefused + msgSpace + causeText(err))
}

func errChdir(cwd string, err error) error { return withCause(msgChdirSp+quote(cwd), err) }

func errDataBytesSent(n int) error { return errors.New(msgDataBytesSent + itoa(n) + msgWant1) }

func errMount(kind MountKind, target string, err error) error {
	return withCause(string(kind)+msgSpace+quote(target), err)
}

func errLivenessState(n int, err error) error {
	return errors.New(msgUnexpectedN + itoa(n) + msgCommaErr + causeText(err) + msgCloseParen)
}

func errCapbsetDrop(c uintptr, err error) error {
	return withCause(msgCapbsetDrop+utoa(uint64(c)), err)
}

func errCapabilityRemains(c uintptr) error {
	return errors.New(msgCapabilitySp + utoa(uint64(c)) + msgStillBounding)
}

func errFcntl(n int, err error) error { return withCause(msgFcntlSp+itoa(n), err) }

// errExec is fmt.Errorf("exec %q: %w", argv0, last): it wraps.
func errExec(argv0 string, err error) error { return wrap(msgExecSp+quote(argv0), err) }

// --- bpf.go ----------------------------------------------------------------

func errUnknownLabel(label string) error { return errors.New(msgUnknownLabel + quote(label)) }

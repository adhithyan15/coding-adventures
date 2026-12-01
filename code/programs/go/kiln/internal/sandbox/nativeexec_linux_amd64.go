//go:build linux && amd64

package sandbox

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"runtime"
	"runtime/debug"
	"strconv"
	"syscall"
)

const (
	nativeMaxSupervisorBytes = 5
	nativeMaxParentCommands  = 2
	nativeGateRelease        = byte('G')
	nativeInitReady          = byte('R')
	nativeCancelByte         = byte('C')
	nativeAuthorizeByte      = byte('A')
	sysPidfdSendSignal       = 424
)

type nativeFrameByte byte

const (
	nativeFrameSupervisorReady nativeFrameByte = iota + 1
	nativeFrameInitParked
	nativeFrameRefused
	nativeFrameTerminal
)

type nativeSupervisorFrame struct {
	kind      nativeFrameByte
	exitCode  uint8
	cancelled bool
	err       error
}

type nativeControlEvent struct {
	command byte
	err     error
}

// RunNativeStep starts a new-session supervisor and is the parent-side
// ownership boundary for one tool step. It deliberately does not use
// CommandContext or a process-group signal: cancellation travels over one
// serialized private control pipe, and cmd.Wait reaps the supervisor.
func RunNativeStep(ctx context.Context, req NativeStepRequest) (NativeStepResult, error) {
	result := NativeStepResult{Quiescent: true}
	if ctx == nil {
		return result, errors.New("native step context is required")
	}
	if err := validateNativeStepRequest(req); err != nil {
		return result, err
	}
	if err := ctx.Err(); err != nil {
		result.Cancelled = true
		return result, errors.Join(ErrNativeStepCancelled, err)
	}
	// Mark, but do not close, caller descriptors before os/exec creates its
	// stdio pipes. P remains usable; Go remaps only the intended child stdio.
	// Between this barrier and Start, supported code creates CLOEXEC FDs only.
	if _, _, errno := syscall.RawSyscall(sysCloseRange, 3, 0xffffffff, closeRangeCloexec); errno != 0 {
		return result, fmt.Errorf("cannot mark caller descriptors close-on-exec before native supervisor: %v", errno)
	}
	args := []string{NativeSupervisorCommand, "--config", req.ConfigPath,
		"--sha256", req.ConfigSHA256, "--action", req.Action, "--"}
	args = append(args, req.Argv...)
	cmd := exec.Command(req.RunnerPath, args...)
	cmd.Dir = req.Workspace
	cmd.Env = []string{}
	cmd.Stderr = io.Discard
	cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	fromParent, toParent, err := openNativeSupervisorPipes(cmd)
	if err != nil {
		return result, err
	}
	if err := cmd.Start(); err != nil {
		_ = fromParent.Close()
		return result, fmt.Errorf("start native supervisor: %w", err)
	}
	result.Quiescent = false
	frames := make(chan nativeSupervisorFrame, nativeMaxSupervisorBytes+1)
	readerDone := make(chan struct{})
	go readNativeSupervisorFrames(toParent, frames, readerDone)

	var protocolErr error
	readySeen, parkedSeen, authorized, cancelSent := false, false, false, false
	cancelSignal := ctx.Done()
	terminal := false
	for !terminal {
		select {
		case <-cancelSignal:
			result.Cancelled = true
			cancelSignal = nil
			if !cancelSent {
				sendNativeCancellation(fromParent)
				cancelSent = true
			}
		case frame, ok := <-frames:
			if !ok {
				retainNativeProtocolError(&protocolErr, errors.New("native supervisor frame stream ended without a terminal frame"))
				if !cancelSent {
					if err := requestNativeCancellation(fromParent); err != nil {
						retainNativeProtocolError(&protocolErr, err)
					}
					cancelSent = true
				}
				terminal = true
				continue
			}
			if frame.err != nil {
				retainNativeProtocolError(&protocolErr, frame.err)
				if !cancelSent {
					if err := requestNativeCancellation(fromParent); err != nil {
						retainNativeProtocolError(&protocolErr, err)
					}
					cancelSent = true
				}
				terminal = true
				continue
			}
			switch frame.kind {
			case nativeFrameSupervisorReady:
				if readySeen || parkedSeen || authorized {
					retainNativeProtocolError(&protocolErr, errors.New("duplicate or late supervisor-ready frame"))
					if !cancelSent {
						if err := requestNativeCancellation(fromParent); err != nil {
							retainNativeProtocolError(&protocolErr, err)
						}
						cancelSent = true
					}
					terminal = true
					continue
				}
				readySeen = true
				if ctx.Err() != nil && !cancelSent {
					result.Cancelled = true
					sendNativeCancellation(fromParent)
					cancelSent = true
				}
			case nativeFrameInitParked:
				if !readySeen || parkedSeen || authorized {
					retainNativeProtocolError(&protocolErr, errors.New("init parked frame is out of sequence"))
					if !cancelSent {
						if err := requestNativeCancellation(fromParent); err != nil {
							retainNativeProtocolError(&protocolErr, err)
						}
						cancelSent = true
					}
					terminal = true
					continue
				}
				parkedSeen = true
				result.Spawned = true
				if ctx.Err() != nil || cancelSent {
					result.Cancelled = true
					if !cancelSent {
						sendNativeCancellation(fromParent)
						cancelSent = true
					}
					continue
				}
				// This nonblocking check and the following one-byte write are the
				// authorization decision in P's sole serialized writer loop.
				select {
				case <-ctx.Done():
					result.Cancelled = true
					cancelSignal = nil
					sendNativeCancellation(fromParent)
					cancelSent = true
				default:
					if err := writeNativeControl(fromParent, nativeAuthorizeByte); err != nil {
						retainNativeProtocolError(&protocolErr, err)
						_ = fromParent.Close()
					} else {
						authorized = true
					}
				}
			case nativeFrameRefused:
				if !readySeen || parkedSeen || authorized {
					retainNativeProtocolError(&protocolErr, errors.New("pre-spawn refusal was out of sequence or followed init creation"))
					if !cancelSent {
						if err := requestNativeCancellation(fromParent); err != nil {
							retainNativeProtocolError(&protocolErr, err)
						}
						cancelSent = true
					}
					terminal = true
					continue
				}
				result.Refused = true
				result.Quiescent = true // S certifies that no init was created.
				terminal = true
			case nativeFrameTerminal:
				if err := validateNativeTerminalFrame(readySeen, parkedSeen, authorized, frame); err != nil {
					retainNativeProtocolError(&protocolErr, err)
					if !cancelSent {
						if err := requestNativeCancellation(fromParent); err != nil {
							retainNativeProtocolError(&protocolErr, err)
						}
						cancelSent = true
					}
					terminal = true
					continue
				}
				result.Spawned = true
				result.Quiescent = true // exact PID-namespace init terminal Wait4.
				result.ExitCode = int(frame.exitCode)
				result.Cancelled = result.Cancelled || frame.cancelled || ctx.Err() != nil
				terminal = true
			default:
				retainNativeProtocolError(&protocolErr, errors.New("unknown native supervisor frame"))
				if !cancelSent {
					if err := requestNativeCancellation(fromParent); err != nil {
						retainNativeProtocolError(&protocolErr, err)
					}
					cancelSent = true
				}
				terminal = true
			}
		}
	}
	_ = fromParent.Close()
	if protocolErr != nil || !result.Quiescent {
		_ = toParent.Close() // stop a malformed or failed S writer before cmd.Wait.
	}
	waitErr := cmd.Wait() // P reaps S on every live-parent path.
	<-readerDone
	if waitErr != nil {
		retainNativeProtocolError(&protocolErr, fmt.Errorf("wait for native supervisor: %w", waitErr))
	}
	if protocolErr != nil || !result.Quiescent {
		result.Quiescent = false
		return result, errors.Join(ErrNativeQuiescenceUnknown, protocolErr)
	}
	if result.Cancelled || ctx.Err() != nil {
		result.Cancelled = true
		return result, ErrNativeStepCancelled
	}
	if result.Refused {
		return result, ErrNativeStepRefused
	}
	if result.ExitCode != 0 {
		return result, fmt.Errorf("native sandbox step exited with status %d", result.ExitCode)
	}
	return result, nil
}

func validateNativeStepRequest(req NativeStepRequest) error {
	for label, p := range map[string]string{"runner": req.RunnerPath, "config": req.ConfigPath, "workspace": req.Workspace} {
		if err := checkPath(label, p); err != nil {
			return err
		}
	}
	if len(req.ConfigSHA256) != 64 || !isLowerHex(req.ConfigSHA256) || req.Action == "" {
		return errors.New("native step has an invalid sealed config identity")
	}
	return checkArgv(req.Argv)
}

func openNativeSupervisorPipes(cmd *exec.Cmd) (io.WriteCloser, io.ReadCloser, error) {
	fromParent, err := cmd.StdinPipe()
	if err != nil {
		return nil, nil, fmt.Errorf("open supervisor control input: %w", err)
	}
	toParent, err := cmd.StdoutPipe()
	if err != nil {
		closeNativeSupervisorInput(cmd, fromParent)
		return nil, nil, fmt.Errorf("open supervisor control output: %w", err)
	}
	return fromParent, toParent, nil
}

func closeNativeSupervisorInput(cmd *exec.Cmd, fromParent io.Closer) {
	_ = fromParent.Close()
	// StdinPipe also installed its child-side reader in Cmd.Stdin and
	// childIOFiles. Cmd will never start on this path, so release that end
	// explicitly instead of leaving it for the garbage collector.
	if childRead, ok := cmd.Stdin.(io.Closer); ok {
		_ = childRead.Close()
	}
	cmd.Stdin = nil
}

func readNativeSupervisorFrames(r io.Reader, out chan<- nativeSupervisorFrame, done chan<- struct{}) {
	defer close(done)
	defer close(out)
	wireBytes := 0
	for {
		var b [1]byte
		if _, err := io.ReadFull(r, b[:]); err != nil {
			out <- nativeSupervisorFrame{err: err}
			return
		}
		wireBytes++
		if wireBytes > nativeMaxSupervisorBytes {
			out <- nativeSupervisorFrame{err: errors.New("native supervisor exceeded its five-byte response bound")}
			return
		}
		frame := nativeSupervisorFrame{kind: nativeFrameByte(b[0])}
		switch frame.kind {
		case nativeFrameSupervisorReady, nativeFrameInitParked:
		case nativeFrameRefused:
			var extra [1]byte
			if _, err := io.ReadFull(r, extra[:]); err != io.EOF {
				if err == nil {
					err = errors.New("bytes followed the pre-spawn refusal frame")
				}
				out <- nativeSupervisorFrame{err: err}
				return
			}
			out <- frame
			return
		case nativeFrameTerminal:
			var payload [2]byte
			if _, err := io.ReadFull(r, payload[:]); err != nil {
				out <- nativeSupervisorFrame{err: fmt.Errorf("truncated terminal frame: %w", err)}
				return
			}
			wireBytes += len(payload)
			if wireBytes > nativeMaxSupervisorBytes {
				out <- nativeSupervisorFrame{err: errors.New("native supervisor exceeded its five-byte response bound")}
				return
			}
			frame.exitCode = payload[0]
			frame.cancelled = payload[1] == 1
			if payload[1] > 1 {
				out <- nativeSupervisorFrame{err: errors.New("invalid terminal cancel flag")}
				return
			}
			var extra [1]byte
			if _, err := io.ReadFull(r, extra[:]); err != io.EOF {
				if err == nil {
					err = errors.New("bytes followed the terminal supervisor frame")
				}
				out <- nativeSupervisorFrame{err: err}
				return
			}
			out <- frame
			return
		default:
			out <- nativeSupervisorFrame{err: fmt.Errorf("unknown supervisor frame type %d", b[0])}
			return
		}
		out <- frame
	}
}

func writeNativeControl(w io.Writer, command byte) error {
	if command != nativeCancelByte && command != nativeAuthorizeByte {
		return errors.New("invalid native control command")
	}
	return writeNativeBytes(w, []byte{command})
}

func requestNativeCancellation(w io.WriteCloser) error {
	if err := writeNativeControl(w, nativeCancelByte); err != nil {
		closeErr := w.Close() // EOF is cancellation if the control write failed.
		return errors.Join(err, closeErr)
	}
	return nil
}

// A failed CANCEL write can simply mean S closed its control reader after
// authorization. Keep the cancellation latched and let the sequenced ack plus
// Wait establish quiescence; a real ack or wait failure remains unknown.
func sendNativeCancellation(w io.WriteCloser) {
	if err := writeNativeControl(w, nativeCancelByte); err != nil {
		_ = w.Close()
	}
}

func retainNativeProtocolError(dst *error, err error) {
	if *dst == nil && err != nil {
		*dst = err
	}
}

func validateNativeTerminalFrame(readySeen, parkedSeen, authorized bool, frame nativeSupervisorFrame) error {
	if !readySeen {
		return errors.New("terminal frame preceded supervisor-ready")
	}
	if authorized && !parkedSeen {
		return errors.New("terminal frame followed authorization without a parked init")
	}
	if !authorized && !frame.cancelled && frame.exitCode == 0 {
		return errors.New("successful terminal frame preceded authorization")
	}
	return nil
}

func writeNativeFrame(w io.Writer, frame nativeSupervisorFrame) error {
	b := []byte{byte(frame.kind)}
	if frame.kind == nativeFrameTerminal {
		flag := byte(0)
		if frame.cancelled {
			flag = 1
		}
		b = append(b, frame.exitCode, flag)
	}
	return writeNativeBytes(w, b)
}

func writeNativeBytes(w io.Writer, b []byte) error {
	for len(b) > 0 {
		n, err := w.Write(b)
		if n < 0 || n > len(b) {
			return errors.New("native protocol writer returned an invalid count")
		}
		b = b[n:]
		if err != nil {
			return err
		}
		if n == 0 {
			return io.ErrShortWrite
		}
	}
	return nil
}

type nativeSupervisorArgs struct {
	config, sha256, action string
	argv                   []string
}

type nativeSpawnError struct {
	forkAttempted bool
	err           error
}

func (e *nativeSpawnError) Error() string { return e.err.Error() }
func (e *nativeSpawnError) Unwrap() error { return e.err }

func nativeSpawnFailureIsTrustedPreSpawn(err error) bool {
	var spawnErr *nativeSpawnError
	return errors.As(err, &spawnErr) && !spawnErr.forkAttempted
}

func parseNativeSupervisorArgs(args []string) (*nativeSupervisorArgs, error) {
	if len(args) < 8 || args[0] != "--config" || args[2] != "--sha256" || args[4] != "--action" || args[6] != "--" {
		return nil, errors.New("usage: kiln sandbox-native-supervisor --config P --sha256 H --action A -- <argv...>")
	}
	if err := checkPath("config path", args[1]); err != nil {
		return nil, err
	}
	if len(args[3]) != 64 || !isLowerHex(args[3]) || args[5] == "" {
		return nil, errors.New("native supervisor requires a sealed digest and action")
	}
	argv := append([]string(nil), args[7:]...)
	if err := checkArgv(argv); err != nil {
		return nil, err
	}
	return &nativeSupervisorArgs{config: args[1], sha256: args[3], action: args[5], argv: argv}, nil
}

func RunNativeSupervisor(args []string, stderr io.Writer) int {
	runtime.LockOSThread()
	debug.SetGCPercent(-1)
	ack, err := duplicateNativeAckWriterFrom(1)
	if err != nil {
		return ExitFailure
	}
	defer ack.Close()
	events, readerReady := readNativeControl(os.Stdin)
	<-readerReady
	if err := writeNativeFrame(ack, nativeSupervisorFrame{kind: nativeFrameSupervisorReady}); err != nil {
		return ExitFailure
	}
	refuse := func() int {
		_ = writeNativeFrame(ack, nativeSupervisorFrame{kind: nativeFrameRefused})
		return 0
	}
	parsed, err := parseNativeSupervisorArgs(args)
	if err != nil {
		return refuse()
	}
	data, sum, err := ReadConfig(parsed.config)
	if err != nil || sum != parsed.sha256 {
		return refuse()
	}
	cfg, err := ParseConfig(data)
	if err != nil {
		return refuse()
	}
	if _, err := cfg.EnvFor(parsed.action); err != nil {
		return refuse()
	}
	exe, err := os.Readlink("/proc/self/exe")
	if err != nil {
		return refuse()
	}
	cwd, err := syscall.Getwd()
	if err != nil || cfg.CheckHost(parsed.action, HostFacts{Exe: exe, Cwd: cwd, ConfigPath: parsed.config}) != nil {
		return refuse()
	}
	if _, err := Plan(cfg); err != nil {
		return refuse()
	}
	if nativePreSpawnCancelled(events) {
		return refuse()
	}
	child, err := spawnNativeInit(parsed, sum)
	if err != nil {
		if nativeSpawnFailureIsTrustedPreSpawn(err) {
			return refuse()
		}
		// Once ForkExec begins, its internal error path does not supply our
		// positive terminal Wait4 acknowledgement. Preserve residue.
		return ExitFailure
	}
	defer child.close()
	if err := verifyNativePidfd(child.pidfd); err != nil {
		// A child exists but no stable handle was verified. Let parent-death
		// protection stop it, publish no acknowledgement, and force residue.
		return ExitFailure
	}

	initReady, terminalStatus, cancelled, readyErr := waitNativeInitReady(child, events)
	if readyErr != nil {
		return ExitFailure
	}
	if !initReady {
		if cancelled {
			return terminalNativeAck(ack, terminalStatus, true)
		}
		return terminalNativeAck(ack, uint8(ExitFailure), false)
	}
	if _, _, err := announceNativeInitParked(ack, child); err != nil {
		return ExitFailure // lost acknowledgement; P must preserve residue
	}

	authorized := false
	for !authorized {
		event, ok := <-events
		if !ok || event.err != nil || event.command == nativeCancelByte {
			status, err := killAndWaitNativeInit(child)
			if err != nil {
				return ExitFailure
			}
			cancelled := !ok || errors.Is(event.err, io.EOF) || event.command == nativeCancelByte
			if cancelled {
				return terminalNativeAck(ack, status, true)
			}
			return terminalNativeAck(ack, uint8(ExitFailure), false)
		}
		if event.command != nativeAuthorizeByte {
			status, err := killAndWaitNativeInit(child)
			if err != nil {
				return ExitFailure
			}
			_ = status
			return terminalNativeAck(ack, uint8(ExitFailure), false)
		}
		// The single ordered command reader has committed AUTHORIZE. A cancel
		// after this point is handled by the same reader while Wait4 runs.
		authorized = true
	}
	released, failureStatus, err := releaseNativeInitGate(child)
	if err != nil {
		return ExitFailure
	}
	if !released {
		return terminalNativeAck(ack, failureStatus, false)
	}

	status, cancelled, err := waitAuthorizedNativeInit(child, events)
	if err != nil {
		return ExitFailure
	}
	return terminalNativeAck(ack, status, cancelled)
}

func duplicateNativeAckWriterFrom(fd int) (*os.File, error) {
	dup, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd), syscall.F_DUPFD_CLOEXEC, 6)
	if errno != 0 {
		return nil, errno
	}
	return os.NewFile(dup, "kiln-native-ack"), nil
}

func waitNativeInitReady(child *nativeInitChild, events <-chan nativeControlEvent) (bool, uint8, bool, error) {
	readyFD := child.readyRead
	ready := make(chan error, 1)
	go func(fd int) {
		var b [1]byte
		_, err := readNativeFD(fd, b[:])
		if err == nil && b[0] != nativeInitReady {
			err = errors.New("invalid init ready byte")
		}
		ready <- err
	}(readyFD)
	readyConsumed := false
	for {
		select {
		case event, ok := <-events:
			cancelled := !ok || errors.Is(event.err, io.EOF) || event.command == nativeCancelByte
			status, err := killAndWaitNativeInit(child)
			if err != nil {
				return false, 0, cancelled, err
			}
			if !readyConsumed {
				<-ready // child exit closes READY; join before child.close can reuse the fd.
			}
			return false, status, cancelled, nil
		case err := <-ready:
			readyConsumed = true
			if err == nil {
				return true, 0, false, nil
			}
			_, waitErr := killAndWaitNativeInit(child)
			return false, uint8(ExitFailure), false, waitErr
		}
	}
}

func announceNativeInitParked(ack io.Writer, child *nativeInitChild) (uint8, bool, error) {
	if err := writeNativeFrame(ack, nativeSupervisorFrame{kind: nativeFrameInitParked}); err != nil {
		status, waitErr := killAndWaitNativeInit(child)
		return status, waitErr == nil, errors.Join(err, waitErr)
	}
	return 0, false, nil
}

func releaseNativeInitGate(child *nativeInitChild) (bool, uint8, error) {
	return releaseNativeInitGateWithCloser(child, syscall.Close)
}

func releaseNativeInitGateWithCloser(child *nativeInitChild, closeFD func(int) error) (bool, uint8, error) {
	if err := writeNativeFD(child.gateWrite, []byte{nativeGateRelease}); err != nil {
		_, waitErr := killAndWaitNativeInit(child)
		if waitErr != nil {
			return false, 0, errors.Join(err, waitErr)
		}
		return false, uint8(ExitFailure), nil
	}
	gateFD := child.gateWrite
	child.gateWrite = -1 // close errors have ambiguous fd state; never retry close.
	if err := closeFD(gateFD); err != nil {
		_, waitErr := killAndWaitNativeInit(child)
		if waitErr != nil {
			return false, 0, errors.Join(err, waitErr)
		}
		// Exact Wait4 proves teardown despite the local close failure. The
		// caller can publish a failed terminal frame, not an unknown result.
		return false, uint8(ExitFailure), nil
	}
	return true, 0, nil
}

// waitAuthorizedNativeInit owns the one Wait4 after authorization. Any control
// event after that commit kills the exact init through pidfd. Only CANCEL or
// EOF is reported as user cancellation; duplicate authorization and malformed
// input fail the step without mislabeling it as a user request.
func waitAuthorizedNativeInit(child *nativeInitChild, events <-chan nativeControlEvent) (uint8, bool, error) {
	type waitResult struct {
		status uint8
		err    error
	}
	waited := make(chan waitResult, 1)
	go func() {
		status, err := waitNativeInit(child.pid)
		waited <- waitResult{status: status, err: err}
	}()
	cancelled, protocolFailure, killed := false, false, false
	classifyEvent := func(event nativeControlEvent, ok bool) {
		switch {
		case !ok, errors.Is(event.err, io.EOF), event.command == nativeCancelByte:
			cancelled = true
		case event.err != nil || event.command != 0:
			protocolFailure = true
		default:
			protocolFailure = true
		}
	}
	kill := func() error {
		if killed {
			return nil
		}
		if err := signalNativePidfd(child.pidfd, syscall.SIGKILL); err != nil && err != syscall.ESRCH {
			return err
		}
		killed = true
		return nil
	}
	for {
		select {
		case event, ok := <-events:
			classifyEvent(event, ok)
			if !ok {
				events = nil
			}
			if err := kill(); err != nil {
				return 0, cancelled, err
			}
		case result := <-waited:
			if result.err != nil {
				return 0, cancelled, result.err
			}
			// Settle already-read control before the terminal acknowledgement.
			for {
				select {
				case event, ok := <-events:
					classifyEvent(event, ok)
					if !ok {
						events = nil
					}
					if err := kill(); err != nil {
						return 0, cancelled, err
					}
				default:
					if protocolFailure {
						return uint8(ExitFailure), false, nil
					}
					return result.status, cancelled, nil
				}
			}
		}
	}
}

func readNativeControl(r io.Reader) (<-chan nativeControlEvent, <-chan struct{}) {
	events := make(chan nativeControlEvent, nativeMaxParentCommands+1)
	ready := make(chan struct{})
	go func() {
		defer close(events)
		commands := 0
		close(ready)
		for {
			var b [1]byte
			_, err := io.ReadFull(r, b[:])
			if err != nil {
				events <- nativeControlEvent{err: err}
				return
			}
			commands++
			if commands > nativeMaxParentCommands {
				events <- nativeControlEvent{err: errors.New("native parent exceeded its two-command control bound")}
				return
			}
			if b[0] != nativeCancelByte && b[0] != nativeAuthorizeByte {
				events <- nativeControlEvent{err: errors.New("invalid private control command")}
				return
			}
			events <- nativeControlEvent{command: b[0]}
		}
	}()
	return events, ready
}

func nativePreSpawnCancelled(events <-chan nativeControlEvent) bool {
	select {
	case <-events:
		return true
	default:
		return false
	}
}

type nativeInitChild struct {
	pid, pidfd, aliveWrite, gateWrite, readyRead int
}

func (c *nativeInitChild) close() {
	for _, fd := range []*int{&c.pidfd, &c.aliveWrite, &c.gateWrite, &c.readyRead} {
		if *fd >= 0 {
			_ = syscall.Close(*fd)
			*fd = -1
		}
	}
}

func spawnNativeInit(args *nativeSupervisorArgs, digest string) (*nativeInitChild, error) {
	preForkError := func(err error) (*nativeInitChild, error) {
		return nil, &nativeSpawnError{err: err}
	}
	devnull, err := syscall.Open("/dev/null", syscall.O_RDONLY|syscall.O_CLOEXEC, 0)
	if err != nil {
		return preForkError(err)
	}
	defer syscall.Close(devnull)
	discard, err := syscall.Open("/dev/null", syscall.O_WRONLY|syscall.O_CLOEXEC, 0)
	if err != nil {
		return preForkError(err)
	}
	defer syscall.Close(discard)
	alive, gate, ready := [2]int{-1, -1}, [2]int{-1, -1}, [2]int{-1, -1}
	for _, p := range []*[2]int{&alive, &gate, &ready} {
		if err := syscall.Pipe2(p[:], syscall.O_CLOEXEC); err != nil {
			closeNativePipe(&alive)
			closeNativePipe(&gate)
			closeNativePipe(&ready)
			return preForkError(err)
		}
	}
	defer func() {
		closeNativePipe(&alive)
		closeNativePipe(&gate)
		closeNativePipe(&ready)
	}()
	warmThreads()
	if _, _, e := syscall.RawSyscall(sysCloseRange, 3, 0xffffffff, closeRangeCloexec); e != 0 {
		return preForkError(fmt.Errorf("cannot mark supervisor descriptors close-on-exec: %v", e))
	}
	argv := []string{"kiln", NativeInitCommand,
		"--config", args.config, "--sha256", digest, "--action", args.action,
		"--uid", strconv.Itoa(os.Getuid()), "--gid", strconv.Itoa(os.Getgid()),
		"--native-gate-fd", strconv.Itoa(nativeGateInitFD),
		"--native-ready-fd", strconv.Itoa(nativeReadyInitFD), "--"}
	argv = append(argv, args.argv...)
	pidfd := -1
	pid, err := syscall.ForkExec("/proc/self/exe", argv, &syscall.ProcAttr{
		Env:   []string{},
		Files: []uintptr{uintptr(devnull), uintptr(discard), uintptr(discard), uintptr(alive[0]), uintptr(gate[0]), uintptr(ready[1])},
		Sys: &syscall.SysProcAttr{
			Cloneflags: syscall.CLONE_NEWUSER | syscall.CLONE_NEWNS | syscall.CLONE_NEWPID |
				syscall.CLONE_NEWIPC | syscall.CLONE_NEWUTS | syscall.CLONE_NEWNET,
			Setsid:      true,
			AmbientCaps: StartCaps(),
			PidFD:       &pidfd,
		},
	})
	if err != nil {
		// ForkExec has entered the fork/exec handshake. Its error path may
		// have spawned and internally waited for a child, but that is not the
		// native protocol's positive Wait4 acknowledgement.
		return nil, &nativeSpawnError{forkAttempted: true, err: err}
	}
	// The child received only 0..5 through the explicit mapping. Keep the
	// supervisor-side liveness writer, gate writer, ready reader and pidfd.
	_ = syscall.Close(alive[0])
	alive[0] = -1
	_ = syscall.Close(gate[0])
	gate[0] = -1
	_ = syscall.Close(ready[1])
	ready[1] = -1
	child := &nativeInitChild{pid: pid, pidfd: pidfd, aliveWrite: alive[1], gateWrite: gate[1], readyRead: ready[0]}
	alive[1], gate[1], ready[0] = -1, -1, -1
	return child, nil
}

func closeNativePipe(p *[2]int) {
	for i := range p {
		if p[i] >= 0 {
			_ = syscall.Close(p[i])
			p[i] = -1
		}
	}
}

func verifyNativePidfd(fd int) error {
	if fd < 0 {
		return errors.New("atomic pidfd was not returned")
	}
	flags, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd), syscall.F_GETFD, 0)
	if errno != 0 {
		return errno
	}
	if flags&syscall.FD_CLOEXEC == 0 {
		return errors.New("atomic pidfd is not close-on-exec")
	}
	if err := signalNativePidfd(fd, 0); err != nil && err != syscall.ESRCH {
		return fmt.Errorf("atomic pidfd validation failed: %w", err)
	}
	return nil
}

func signalNativePidfd(fd int, signal syscall.Signal) error {
	_, _, errno := syscall.Syscall6(sysPidfdSendSignal, uintptr(fd), uintptr(signal), 0, 0, 0, 0)
	if errno != 0 {
		return errno
	}
	return nil
}

func killAndWaitNativeInit(child *nativeInitChild) (uint8, error) {
	if err := signalNativePidfd(child.pidfd, syscall.SIGKILL); err != nil && err != syscall.ESRCH {
		return 0, err
	}
	return waitNativeInit(child.pid)
}

func waitNativeInit(pid int) (uint8, error) {
	var status syscall.WaitStatus
	for {
		got, err := syscall.Wait4(pid, &status, 0, nil)
		if err == syscall.EINTR {
			continue
		}
		if err != nil {
			return 0, err
		}
		if got != pid {
			return 0, fmt.Errorf("Wait4 returned PID %d for init %d", got, pid)
		}
		if status.Signaled() {
			return uint8(128 + int(status.Signal())), nil
		}
		if status.Exited() {
			return uint8(status.ExitStatus()), nil
		}
		return 0, fmt.Errorf("Wait4 returned a nonterminal status for init %d: %#x", pid, uint32(status))
	}
}

func terminalNativeAck(w io.Writer, status uint8, cancelled bool) int {
	if writeNativeFrame(w, nativeSupervisorFrame{kind: nativeFrameTerminal, exitCode: status, cancelled: cancelled}) != nil {
		return ExitFailure
	}
	return 0
}

func waitNativeInitGate(gateFD, readyFD int) error {
	if gateFD != nativeGateInitFD || readyFD != nativeReadyInitFD {
		return errors.New("native init gate descriptors are invalid")
	}
	return waitNativeInitGateFDs(gateFD, readyFD)
}

func waitNativeInitGateFDs(gateFD, readyFD int) error {
	ready := []byte{nativeInitReady}
	if err := writeNativeFD(readyFD, ready); err != nil {
		return fmt.Errorf("native init could not report ready: %w", err)
	}
	if err := syscall.Close(readyFD); err != nil {
		return fmt.Errorf("close native init ready descriptor: %w", err)
	}
	var gate [1]byte
	for {
		n, err := syscall.Read(gateFD, gate[:])
		if err == syscall.EINTR {
			continue
		}
		if err != nil {
			_ = syscall.Close(gateFD)
			return err
		}
		if n != 1 || gate[0] != nativeGateRelease {
			_ = syscall.Close(gateFD)
			return errors.New("native init gate closed or received an invalid byte")
		}
		break
	}
	if err := syscall.Close(gateFD); err != nil {
		return fmt.Errorf("close native init gate descriptor: %w", err)
	}
	return nil
}

func writeNativeFD(fd int, b []byte) error {
	for len(b) > 0 {
		n, err := syscall.Write(fd, b)
		if err == syscall.EINTR {
			continue
		}
		if err != nil {
			return err
		}
		if n == 0 {
			return io.ErrShortWrite
		}
		b = b[n:]
	}
	return nil
}

func readNativeFD(fd int, b []byte) (int, error) {
	read := 0
	for len(b) > 0 {
		n, err := syscall.Read(fd, b)
		if err == syscall.EINTR {
			continue
		}
		if err != nil {
			return read, err
		}
		if n < 0 || n > len(b) {
			return read, errors.New("native descriptor read returned an invalid count")
		}
		if n == 0 {
			return read, io.ErrUnexpectedEOF
		}
		read += n
		b = b[n:]
	}
	return read, nil
}

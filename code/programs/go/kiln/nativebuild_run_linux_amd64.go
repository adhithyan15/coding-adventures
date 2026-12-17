//go:build linux && amd64

package main

import (
	"bytes"
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"os/signal"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"syscall"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativeaction"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
)

const nativeInvocationLimit = 5 * time.Minute

func nativeBuildHostSupported(goos, goarch string) bool { return goos == "linux" && goarch == "amd64" }

// The production value always uses real runtime facts. Like recordPlatformOK,
// this private test seam is not a flag/environment or user-configurable host.
var nativeBuildPlatformOK = func() bool { return nativeBuildHostSupported(runtime.GOOS, runtime.GOARCH) }

type nativeBuildFailure struct {
	Code  string
	Phase string
	Step  int
	RunID string
	Cause error
}

func (e *nativeBuildFailure) Error() string { return e.Cause.Error() }
func (e *nativeBuildFailure) Unwrap() error { return e.Cause }

func nativeBuildFail(code, phase string, step int, runID string, err error) error {
	return &nativeBuildFailure{Code: code, Phase: phase, Step: step, RunID: runID, Cause: err}
}

type nativeBuildControl struct {
	mu        sync.Mutex
	ctx       context.Context
	cancel    context.CancelFunc
	deadline  time.Time
	signal    os.Signal
	timedOut  bool
	committed bool
	finished  bool
	stop      chan struct{}
	once      sync.Once
	stopFn    func()
}

func newNativeBuildControl() *nativeBuildControl {
	deadline := time.Now().Add(nativeInvocationLimit)
	ctx, cancel := context.WithCancel(context.Background())
	c := &nativeBuildControl{ctx: ctx, cancel: cancel, deadline: deadline, stop: make(chan struct{})}
	signals := make(chan os.Signal, 2)
	signal.Notify(signals, os.Interrupt, syscall.SIGTERM)
	timer := time.AfterFunc(time.Until(deadline), func() { c.acceptTimeout() })
	go func() {
		select {
		case s := <-signals:
			c.acceptSignal(s)
		case <-c.stop:
		}
	}()
	c.stopFn = func() {
		timer.Stop()
		signal.Stop(signals)
	}
	return c
}

// stopFn is kept separately so the signal watcher and timer are stopped once
// the command has reached a terminal result.
func (c *nativeBuildControl) stopControl() {
	c.once.Do(func() {
		close(c.stop)
		c.stopFn()
		c.cancel()
	})
}

func (c *nativeBuildControl) acceptSignal(s os.Signal) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if !c.committed && !c.finished && c.signal == nil {
		c.signal = s
		c.cancel()
	}
}

func (c *nativeBuildControl) acceptTimeout() {
	c.mu.Lock()
	defer c.mu.Unlock()
	if !c.committed && !c.finished {
		c.timedOut = true
		c.cancel()
	}
}

func (c *nativeBuildControl) cancellation() (os.Signal, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if !c.committed && !c.timedOut && time.Now().After(c.deadline) {
		c.timedOut = true
		c.cancel()
	}
	return c.signal, c.timedOut
}

func (c *nativeBuildControl) commitPublication() bool {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.committed || c.finished {
		return false
	}
	if !c.timedOut && time.Now().After(c.deadline) {
		c.timedOut = true
		c.cancel()
	}
	if c.signal != nil || c.timedOut || c.ctx.Err() != nil {
		return false
	}
	c.committed = true
	return true
}

// finishFailure serializes the final prepublication status with handled
// cancellation. It is called after cleanup or residue preservation is set.
func (c *nativeBuildControl) finishFailure(f *nativeBuildFailure) int {
	c.mu.Lock()
	defer c.mu.Unlock()
	if !c.committed && !c.finished && !c.timedOut && time.Now().After(c.deadline) {
		c.timedOut = true
		c.cancel()
	}
	if !c.committed {
		c.finished = true
	}
	if c.committed {
		return 1
	}
	if c.signal != nil {
		if f.Code != "RESIDUE" && f.Code != "CLEANUP" {
			f.Code = "CANCELLED"
		}
		if c.signal == syscall.SIGTERM {
			return 143
		}
		return 130
	}
	if c.timedOut {
		if f.Code != "RESIDUE" && f.Code != "CLEANUP" {
			f.Code = "TIMEOUT"
		}
		return 1
	}
	if f.Code == "CANCELLED" {
		return 130
	}
	return 1
}

func runNativeBuild(args []string, stdout, stderr io.Writer) int {
	if !nativeBuildPlatformOK() {
		fmt.Fprintln(stderr, "kiln: SANDBOX")
		return 1
	}
	flags := flag.NewFlagSet("build", flag.ContinueOnError)
	flags.SetOutput(io.Discard)
	check := flags.Bool("check", false, "run a disposable build and test check")
	root := flags.String("root", "", "source root directory")
	pkg := flags.String("package", "", "package path relative to root")
	receiptVersion, versionSelected := 1, false
	flags.Func("receipt-version", "native receipt version: 1 or opt-in 2", func(value string) error {
		if versionSelected || (value != "1" && value != "2") {
			return errors.New("unsupported or repeated native receipt version")
		}
		versionSelected = true
		if value == "2" {
			receiptVersion = 2
		}
		return nil
	})
	var exportDir string
	flags.Func("export-dir", "caller-created empty absolute output transport directory", func(value string) error {
		if value == "" {
			return errors.New("export directory is empty")
		}
		exportDir = value
		return nil
	})
	var pins []string
	flags.Func("tool", "NAME=SHA256@ABSFILE caller tool pin (repeatable)", func(value string) error {
		pins = append(pins, value)
		return nil
	})
	if err := flags.Parse(args); err != nil || flags.NArg() != 0 || !*check || *root == "" || *pkg == "" {
		fmt.Fprintln(stderr, "kiln: USAGE")
		return 2
	}
	control := newNativeBuildControl()
	defer control.stopControl()
	if err := executeNativeBuildVersion(control, *root, *pkg, pins, stdout, exportDir, receiptVersion); err != nil {
		var failure *nativeBuildFailure
		if !errors.As(err, &failure) {
			failure = &nativeBuildFailure{Code: "INTERNAL", Cause: err}
		}
		status := control.finishFailure(failure)
		writeNativeBuildDiagnostic(stderr, failure)
		return status
	}
	return 0
}

func executeNativeBuild(control *nativeBuildControl, root, pkg string, pins []string, stdout io.Writer) error {
	return executeNativeBuildWithExport(control, root, pkg, pins, stdout, "")
}

// The command boundary explicitly selects the native directory provider. The
// coordinator below receives only its data-only sink interface; no path or
// native descriptor enters that interface and no default provider is selected.
func executeNativeBuildWithExport(control *nativeBuildControl, root, pkg string, pins []string, stdout io.Writer, exportDir string) error {
	return executeNativeBuildVersion(control, root, pkg, pins, stdout, exportDir, 1)
}

func executeNativeBuildVersion(control *nativeBuildControl, root, pkg string, pins []string, stdout io.Writer, exportDir string, receiptVersion int) error {
	prepared, err := prepareNativeRunVersion(root, pkg, "", pins, receiptVersion)
	if err != nil {
		var f *nativeBuildFailure
		if errors.As(err, &f) {
			return err
		}
		return nativeBuildFail("ADMISSION", "", 0, "", err)
	}
	var sink nativeOutputSink
	if exportDir != "" {
		checkout, pathErr := filepath.Abs(root)
		var directory *nativeExportDirectory
		if pathErr == nil {
			// All action-visible, runner, tool and control roots are beneath
			// RunsPath. Refuse overlap in either direction before tool entry.
			directory, pathErr = openNativeExportDirectory(exportDir, []string{checkout, prepared.Layout.RunsPath})
		}
		if pathErr != nil {
			runID := prepared.LayoutRunID()
			retireNativeRequestAssertion(prepared)
			if cleanupErr := cleanupPreparedNativeRun(prepared); cleanupErr != nil {
				return nativeBuildFail("CLEANUP", "", 0, runID, cleanupErr)
			}
			return nativeBuildFail("ADMISSION", "", 0, "", pathErr)
		}
		defer directory.Close()
		sink = directory
	}
	return executePreparedNativeBuild(control, prepared, stdout, sink)
}

func executePreparedNativeBuild(control *nativeBuildControl, prepared *nativePreparedRun, stdout io.Writer, sink nativeOutputSink) error {
	if (prepared.ReceiptVersion == 2 && prepared.Capture == nil) || (prepared.Capture != nil && prepared.ReceiptVersion != 2) {
		runID := prepared.LayoutRunID()
		retireNativeRequestAssertion(prepared)
		if err := cleanupPreparedNativeRun(prepared); err != nil {
			return nativeBuildFail("CLEANUP", "", 0, runID, err)
		}
		return nativeBuildFail("ADMISSION", "", 0, "", errors.New("native snapshot preparation is missing"))
	}
	// KILN15 selection is deliberately checked only after the frozen legacy
	// capture predicate above has retained its exact precedence.
	if failure := validateNativeRequestAuditSelection(prepared); failure != nil {
		return rejectNativeRequestAuditSelection(prepared, failure)
	}
	cleanupAllowed := true // no child has been attempted yet
	keepResidue := false
	var failure error
	var collected []nativeCollectedOutput
	var err error
	toolRows := make([]nativeReceiptTool, 0, len(prepared.Executables.Tools))
	for _, tool := range prepared.Executables.Tools {
		toolRows = append(toolRows, nativeReceiptTool{Name: tool.Name, SHA256: tool.SHA256})
	}

	for phaseIndex, phase := range prepared.Plan.Phases {
		if prepared.Capture != nil {
			if err := prepared.Capture.enterPhase(phaseIndex, phase.Name); err != nil {
				failure = nativeBuildFail("ADMISSION", phase.Name, 0, prepared.Layout.RunID, err)
				break
			}
		}
		workspace := prepared.Build
		if phase.Name == "test" {
			workspace = prepared.Test
		}
		phaseErr := runNativePlanPhaseSteps(phase.Steps, func(index int, step NativePlanStep) error {
			if err := control.ctx.Err(); err != nil {
				return nativeBuildCancellation(control, phase.Name, index+1, prepared.Layout.RunID)
			}
			var argv []string
			var cfg nativeSealedConfig
			if prepared.Capture != nil {
				argv = append([]string{step.Name}, step.Argv...)
				var config *nativeSealedConfig
				if step.Kind == "tool" {
					cfg = prepared.Configs[nativeCaptureStepID(phase.Name, index)]
					config = &cfg
				}
				if err := prepared.Capture.checkInvocation(phase.Name, index, step, argv, workspace.Path, config); err != nil {
					return nativeBuildFail("ADMISSION", phase.Name, index+1, prepared.Layout.RunID, err)
				}
			}
			if step.Kind == "builtin" {
				if err := workspace.ApplyBuiltin(step); err != nil {
					return nativeBuildFail("STEP", phase.Name, index+1, prepared.Layout.RunID, err)
				}
				return nil
			}
			cfg, ok := prepared.Configs[fmt.Sprintf("%s:%d", phase.Name, index)]
			if !ok {
				return nativeBuildFail("INTERNAL", phase.Name, index+1, prepared.Layout.RunID, errors.New("sealed step configuration is missing"))
			}
			if err := prepared.Layout.VerifyPathIdentities(); err != nil {
				return nativeBuildFail("SANDBOX", phase.Name, index+1, prepared.Layout.RunID, err)
			}
			if err := prepared.Executables.Verify(prepared.Layout); err != nil {
				return nativeBuildFail("SANDBOX", phase.Name, index+1, prepared.Layout.RunID, err)
			}
			cleanupAllowed = false
			if argv == nil {
				argv = append([]string{step.Name}, step.Argv...)
			}
			result, runErr := sandbox.RunNativeStep(control.ctx, sandbox.NativeStepRequest{
				RunnerPath: prepared.Executables.RunnerPath, ConfigPath: cfg.Path,
				ConfigSHA256: cfg.SHA256, Action: ".", Workspace: workspace.Path,
				Argv: argv,
			})
			cleanupAllowed = result.Quiescent
			if !result.Quiescent {
				keepResidue = true
				return nativeBuildFail("RESIDUE", phase.Name, index+1, prepared.Layout.RunID, runErrOrDefault(runErr, "sandbox quiescence is unknown"))
			}
			if result.Cancelled || errors.Is(runErr, sandbox.ErrNativeStepCancelled) || control.ctx.Err() != nil {
				return nativeBuildCancellation(control, phase.Name, index+1, prepared.Layout.RunID)
			}
			if runErr != nil {
				code := nativeStepFailureCode(result, runErr)
				return nativeBuildFail(code, phase.Name, index+1, prepared.Layout.RunID, runErr)
			}
			return nil
		})
		if phaseErr != nil {
			failure = phaseErr
			break
		}
		if phase.Name == "build" {
			if err := control.ctx.Err(); err != nil {
				failure = nativeBuildCancellation(control, "build", 0, prepared.Layout.RunID)
				break
			}
			collected, err = transferNativeOutputs(prepared.Build, prepared.Test, prepared.Plan.Outputs)
			if err != nil {
				failure = nativeBuildFail("OUTPUT", "build", 0, prepared.Layout.RunID, err)
				break
			}
			if prepared.Capture != nil {
				if err := prepared.Capture.takeProducts(collected, prepared.Test); err != nil {
					failure = nativeBuildFail("OUTPUT", "build", 0, prepared.Layout.RunID, err)
					break
				}
			}
			if prepared.RequestAudit {
				if err := prepared.requestAssertion.sealProducts(collected, prepared.Test); err != nil {
					failure = nativeBuildFail("OUTPUT", "build", 0, prepared.Layout.RunID, err)
					break
				}
			}
		}
	}

	if failure == nil && prepared.Capture != nil {
		if err := prepared.Capture.finishExecution(); err != nil {
			failure = nativeBuildFail("ADMISSION", "", 0, prepared.Layout.RunID, err)
		}
	}
	if failure != nil {
		retireNativeRequestAssertion(prepared)
		if keepResidue || !cleanupAllowed {
			retireNativeRequestAssertion(prepared)
			_ = prepared.Close()
			return failure
		}
		runID := prepared.LayoutRunID()
		if cleanupErr := cleanupPreparedNativeRun(prepared); cleanupErr != nil {
			retireNativeRequestAssertion(prepared)
			var f *nativeBuildFailure
			if errors.As(failure, &f) {
				return nativeBuildFail("CLEANUP", f.Phase, f.Step, runID, cleanupErr)
			}
			return nativeBuildFail("CLEANUP", "", 0, runID, cleanupErr)
		}
		retireNativeRequestAssertion(prepared)
		return failure
	}

	if !cleanupAllowed {
		retireNativeRequestAssertion(prepared)
		_ = prepared.Close()
		return nativeBuildFail("RESIDUE", "", 0, prepared.Layout.RunID, errors.New("run did not reach a cleanup-safe terminal state"))
	}
	runID := prepared.Layout.RunID
	if err := cleanupPreparedNativeRun(prepared); err != nil {
		retireNativeRequestAssertion(prepared)
		return nativeBuildFail("CLEANUP", "", 0, runID, err)
	}
	var receipt []byte
	if prepared.RequestAudit {
		expected, takeErr := prepared.requestAssertion.takeExpectedForAudit()
		prepared.requestAssertion = nil
		if takeErr != nil {
			return nativeBuildFail("INTERNAL", "", 0, "", takeErr)
		}
		receipt, err = nativeaction.MakeNativeRequestReceipt(prepared.Capture.core, prepared.Capture.products, expected)
	} else if prepared.Capture != nil {
		_, _, receipt, err = prepared.Capture.core.Complete(prepared.Capture.products)
	} else {
		receipt, err = encodeNativeReceipt(nativeReceiptFromPlan(prepared.Plan, toolRows, nativeOutputReceiptRows(collected)))
	}
	if err != nil || len(receipt) > maxNativeReceiptBytes {
		if err == nil {
			err = errors.New("receipt exceeded its admitted size")
		}
		retireNativeRequestAssertion(prepared)
		return nativeBuildFail("INTERNAL", "", 0, "", err)
	}
	if !control.commitPublication() {
		return nativeBuildCancellation(control, "", 0, "")
	}
	if sink != nil {
		// The collection is sorted exactly like the receipt. Borrow bounded
		// readers over original build bytes after cleanup; never reopen the
		// writable test copies or expose a workspace handle to the sink.
		products := make([]nativeOutputProduct, 0, len(collected))
		for _, item := range collected {
			products = append(products, nativeOutputProduct{Name: item.Path, Size: item.Size, SHA256: item.SHA256, Reader: bytes.NewReader(item.Bytes)})
		}
		if err := sink.Deliver(products); err != nil {
			return nativeBuildFail("OUTPUT", "", 0, "", err)
		}
	}
	if err := publishNativeReceipt(stdout, receipt); err != nil {
		return nativeBuildFail("INTERNAL", "", 0, "", err)
	}
	return nil
}

func retireNativeRequestAssertion(run *nativePreparedRun) {
	if run != nil && run.requestAssertion != nil {
		run.requestAssertion.retire()
		run.requestAssertion = nil
	}
}

func validateNativeRequestAuditSelection(run *nativePreparedRun) error {
	if run == nil {
		return errors.New("native request audit owner unavailable")
	}
	if !run.RequestAudit && run.requestAssertion == nil {
		return nil
	}
	if run.RequestAudit && run.ReceiptVersion == 2 && run.Capture != nil && run.Capture.core != nil && run.requestAssertion != nil && run.requestAssertion.state == nativeRequestInputsSealed {
		return nil
	}
	return errors.New("native request audit owner unavailable")
}

func rejectNativeRequestAuditSelection(run *nativePreparedRun, cause error) error {
	runID := run.LayoutRunID()
	retireNativeRequestAssertion(run)
	if err := cleanupPreparedNativeRun(run); err != nil {
		return nativeBuildFail("CLEANUP", "", 0, runID, err)
	}
	return nativeBuildFail("ADMISSION", "", 0, "", cause)
}

func runNativePlanPhaseSteps(steps []NativePlanStep, visit func(index int, step NativePlanStep) error) error {
	for index, step := range steps {
		if err := visit(index, step); err != nil {
			return err
		}
	}
	return nil
}

func nativeStepFailureCode(result sandbox.NativeStepResult, err error) string {
	if result.Refused || errors.Is(err, sandbox.ErrNativeStepRefused) || (!result.Spawned && result.Quiescent) {
		return "SANDBOX"
	}
	return "STEP"
}

func publishNativeReceipt(w io.Writer, receipt []byte) error {
	// A write to fd 1 with no reader can otherwise terminate the process with
	// SIGPIPE before the promised INTERNAL diagnostic reaches stderr. Keep this
	// handler scoped to the one authorized publication write; it is deliberately
	// separate from the invocation's SIGINT/SIGTERM cancellation controller.
	pipeSignals := make(chan os.Signal, 1)
	signal.Notify(pipeSignals, syscall.SIGPIPE)
	defer signal.Stop(pipeSignals)
	n, err := w.Write(receipt)
	if err != nil {
		return err
	}
	if n != len(receipt) {
		return io.ErrShortWrite
	}
	return nil
}

func (p *nativePreparedRun) LayoutRunID() string {
	if p == nil || p.Layout == nil {
		return ""
	}
	return p.Layout.RunID
}

func cleanupPreparedNativeRun(p *nativePreparedRun) error {
	var retErr error
	defer func() {
		if retErr != nil {
			retireNativeRequestAssertion(p)
		}
	}()
	if p == nil || p.Layout == nil {
		retErr = errors.New("private run layout is unavailable")
		return retErr
	}
	var closeErr error
	if p.Build != nil {
		closeErr = errors.Join(closeErr, p.Build.Close())
		p.Build = nil
	}
	if p.Test != nil {
		closeErr = errors.Join(closeErr, p.Test.Close())
		p.Test = nil
	}
	if p.Frozen != nil {
		closeErr = errors.Join(closeErr, p.Frozen.Close())
		p.Frozen = nil
	}
	runID := p.Layout.RunID
	layout := p.Layout
	cleanupErr := cleanupNativeLayout(layout)
	if cleanupErr != nil {
		cleanupErr = errors.Join(cleanupErr, layout.CloseDescriptors())
	}
	p.Layout = nil
	retErr = errors.Join(closeErr, cleanupErrWithRunID(runID, cleanupErr))
	return retErr
}

func cleanupErrWithRunID(runID string, err error) error {
	if err != nil {
		return fmt.Errorf("run %s cleanup failed: %w", runID, err)
	}
	return nil
}

func runErrOrDefault(err error, message string) error {
	if err != nil {
		return err
	}
	return errors.New(message)
}

func nativeBuildCancellation(control *nativeBuildControl, phase string, step int, runID string) error {
	sig, timeout := control.cancellation()
	if sig != nil {
		return nativeBuildFail("CANCELLED", phase, step, runID, context.Canceled)
	}
	if timeout {
		return nativeBuildFail("TIMEOUT", phase, step, runID, context.DeadlineExceeded)
	}
	if errors.Is(control.ctx.Err(), context.Canceled) {
		return nativeBuildFail("CANCELLED", phase, step, runID, context.Canceled)
	}
	return nativeBuildFail("INTERNAL", phase, step, runID, errors.New("cancellation state is unavailable"))
}

func writeNativeBuildDiagnostic(w io.Writer, f *nativeBuildFailure) {
	if f == nil || f.Code == "" {
		_, _ = io.WriteString(w, "kiln: INTERNAL\n")
		return
	}
	var b strings.Builder
	b.WriteString("kiln: ")
	b.WriteString(f.Code)
	if f.Phase != "" && f.Step > 0 {
		fmt.Fprintf(&b, " [phase=%s step=%d]", f.Phase, f.Step)
	}
	if len(f.RunID) == 16 && nativeLowerHex(f.RunID) {
		b.WriteString(" [run=")
		b.WriteString(f.RunID)
		b.WriteByte(']')
	}
	b.WriteByte('\n')
	if b.Len() > 256 {
		_, _ = io.WriteString(w, "kiln: INTERNAL\n")
		return
	}
	_, _ = io.WriteString(w, b.String())
}

func nativeLowerHex(s string) bool {
	for _, r := range s {
		if !((r >= '0' && r <= '9') || (r >= 'a' && r <= 'f')) {
			return false
		}
	}
	return s != ""
}

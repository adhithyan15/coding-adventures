package sandbox

import "errors"

// NativeStepRequest is the sealed per-tool handoff from the Kiln parent to
// the private supervisor. The caller supplies the invocation context so a
// multi-step caller can keep one deadline rather than resetting it per step.
type NativeStepRequest struct {
	RunnerPath   string
	ConfigPath   string
	ConfigSHA256 string
	Action       string
	Workspace    string
	Argv         []string
}

// NativeStepResult records whether the exact init was spawned and whether a
// terminal Wait4 acknowledgement proves namespace teardown.
type NativeStepResult struct {
	Spawned   bool
	Quiescent bool
	Refused   bool
	Cancelled bool
	ExitCode  int
}

var (
	ErrNativeStepRefused       = errors.New("native supervisor refused before spawning init")
	ErrNativeStepCancelled     = errors.New("native sandbox step was cancelled")
	ErrNativeQuiescenceUnknown = errors.New("native sandbox quiescence is unknown")
)

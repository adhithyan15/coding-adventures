//go:build linux && amd64

package main

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"path"
	"strings"
	"unicode/utf8"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativeaction"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

// A request assertion owns caller-derived scalar metadata for a future,
// separately wired audit consumer. It is not evidence of stage chronology,
// execution, host truth, or an independent observation of the producer.
type nativeRequestAssertionState uint8

const (
	nativeRequestBorrowed nativeRequestAssertionState = iota
	nativeRequestInputsSealed
	nativeRequestProductsSealed
	nativeRequestConsumed
	nativeRequestRetired
)

// The owner retains only bounded identity rows and intended output names. It
// never retains a prepared run, capture, receipt, callback, or raw payload.
type nativeRequestAssertion struct {
	state       nativeRequestAssertionState
	expected    nativeaction.Request
	outputPaths []string
}

func (owner *nativeRequestAssertion) retire() {
	if owner == nil {
		return
	}
	owner.expected = nativeaction.Request{}
	owner.outputPaths = nil
	owner.state = nativeRequestRetired
}

// takeExpectedForAudit transfers the complete assertion exactly once after
// successful product sealing. This private provider does not itself establish
// that cleanup succeeded or that any future caller reached an audit boundary.
func (owner *nativeRequestAssertion) takeExpectedForAudit() (nativeaction.Request, error) {
	if owner == nil || owner.state != nativeRequestProductsSealed {
		if owner != nil {
			owner.retire()
		}
		return nativeaction.Request{}, errors.New("native request assertion is unavailable")
	}
	request := owner.expected
	owner.expected = nativeaction.Request{}
	owner.outputPaths = nil
	owner.state = nativeRequestConsumed
	return request, nil
}

func nativeRequestValidSHA(value string) bool {
	if len(value) != 64 || strings.ToLower(value) != value {
		return false
	}
	decoded, err := hex.DecodeString(value)
	return err == nil && len(decoded) == sha256.Size
}

func nativeRequestIdentity(data []byte) nativecapture.Identity { return nativecapture.IdentityOf(data) }

// sealNativeRequestInputs snapshots bounded caller facts after header checks
// and full shared-plan preflight. It does not borrow facts from capture state.
func sealNativeRequestInputs(run *nativePreparedRun) (*nativeRequestAssertion, error) {
	refuse := func() (*nativeRequestAssertion, error) {
		return nil, errors.New("native request assertion input refused")
	}
	if run == nil || run.Frozen == nil || run.Frozen.Source == nil || run.Build == nil || run.Test == nil {
		return refuse()
	}
	plan := run.Plan
	if len(plan.Phases) != 2 || len(plan.Inputs) > 4096 || len(plan.Outputs) > 256 {
		return refuse()
	}
	stepCount := 0
	for _, phase := range plan.Phases {
		if len(phase.Inputs) > 4096 || len(phase.Outputs) > 256 || len(phase.Steps) > 256-stepCount {
			return refuse()
		}
		stepCount += len(phase.Steps)
	}
	projected := projectNativeCapturePlan(plan)
	if err := nativecapture.PreflightPlan(projected); err != nil {
		return nil, err
	}
	if len(plan.Tools) != 0 || run.Executables.RunnerSize <= 0 || run.Executables.RunnerSize > 64<<20 || !nativeRequestValidSHA(run.Executables.RunnerSHA256) {
		return refuse()
	}
	for _, phase := range plan.Phases {
		for _, step := range phase.Steps {
			if step.Kind != "builtin" {
				return refuse()
			}
		}
	}
	buildPath := path.Join(plan.Package, "BUILD")
	buildBytes, ok := run.Frozen.Source.bytes[buildPath]
	if !ok || len(buildBytes) > 1<<20 {
		return refuse()
	}
	paths := make(map[string]bool)
	var total int64
	for index, phase := range plan.Phases {
		workspace := run.Build
		if index == 1 {
			workspace = run.Test
		}
		for _, name := range phase.Inputs {
			data, found := run.Frozen.Source.bytes[path.Join(plan.Package, name)]
			if !found || len(data) > 16<<20 {
				return refuse()
			}
			if !paths[name] {
				paths[name] = true
				if int64(len(data)) > (256<<20)-total {
					return refuse()
				}
				total += int64(len(data))
				if len(paths) > 4096 {
					return refuse()
				}
			}
			mode, exists := workspace.creationModes[name]
			if !exists || mode > 4095 {
				return refuse()
			}
		}
	}
	if !utf8.ValidString(run.Build.Path) || !utf8.ValidString(run.Test.Path) || len(run.Build.Path) == 0 || len(run.Test.Path) == 0 || len(run.Build.Path) > 4096 || len(run.Test.Path) > 4096 || strings.ContainsRune(run.Build.Path, 0) || strings.ContainsRune(run.Test.Path, 0) || run.Build.Path[0] != '/' || run.Test.Path[0] != '/' {
		return refuse()
	}
	planID, err := nativecapture.PlanIdentity(projected)
	if err != nil {
		return nil, err
	}
	req := nativeaction.Request{Package: plan.Package, Target: plan.Target, ExpandedPlan: planID, FrozenBuild: nativeRequestIdentity(buildBytes), Runner: nativecapture.Identity{Size: run.Executables.RunnerSize, SHA256: run.Executables.RunnerSHA256}, RunnerMode: 320}
	if req.BuildSources, err = nativeRequestSourceRows(plan.Phases[0], run.Build, run.Frozen.Source.bytes, plan.Package); err != nil {
		return refuse()
	}
	if req.TestSources, err = nativeRequestSourceRows(plan.Phases[1], run.Test, run.Frozen.Source.bytes, plan.Package); err != nil {
		return refuse()
	}
	if req.BuildSteps, err = nativeRequestStepRows(plan.Phases[0], run.Build.Path); err != nil {
		return refuse()
	}
	if req.TestSteps, err = nativeRequestStepRows(plan.Phases[1], run.Test.Path); err != nil {
		return refuse()
	}
	outputs := append([]string(nil), plan.Outputs...)
	return &nativeRequestAssertion{state: nativeRequestInputsSealed, expected: req, outputPaths: outputs}, nil
}

func nativeRequestSourceRows(phase NativePlanPhase, workspace *nativeWorkspace, frozen map[string][]byte, pkg string) ([]nativeaction.ExpectedSource, error) {
	names := phase.Inputs
	rows := make([]nativeaction.ExpectedSource, 0, len(names))
	for _, name := range names {
		mode, ok := workspace.creationModes[name]
		data, found := frozen[path.Join(pkg, name)]
		if !ok || mode > 4095 || !found {
			return nil, errors.New("source facts unavailable")
		}
		rows = append(rows, nativeaction.ExpectedSource{Path: name, Identity: nativeRequestIdentity(data), Mode: mode})
	}
	return rows, nil
}

func nativeRequestStepRows(phase NativePlanPhase, cwd string) ([]nativeaction.ExpectedStep, error) {
	rows := make([]nativeaction.ExpectedStep, 0, len(phase.Steps))
	for i, step := range phase.Steps {
		argv, err := nativecapture.EffectiveArgvIdentity(step.Name, step.Argv)
		if err != nil {
			return nil, err
		}
		rows = append(rows, nativeaction.ExpectedStep{Index: uint32(i), Kind: step.Kind, Name: step.Name, Argv: argv, Cwd: nativeRequestIdentity([]byte(cwd))})
	}
	return rows, nil
}

// sealProducts compares complete original transferred products before retaining
// only identities and initial test-copy modes. It never reads those test copies.
func (owner *nativeRequestAssertion) sealProducts(collected []nativeCollectedOutput, test *nativeWorkspace) error {
	refuse := func() error {
		if owner != nil {
			owner.retire()
		}
		return errors.New("native request assertion products refused")
	}
	if owner == nil || owner.state != nativeRequestInputsSealed || test == nil {
		return refuse()
	}
	if len(collected) > 256 || len(collected) != len(owner.outputPaths) {
		return refuse()
	}
	var total int64
	for i, item := range collected {
		if len(item.Path) > 256 || item.Path != owner.outputPaths[i] || item.Size < 0 || item.Size > 16<<20 || item.Size != int64(len(item.Bytes)) || !nativeRequestValidSHA(item.SHA256) {
			return refuse()
		}
		if item.Size > (64<<20)-total {
			return refuse()
		}
		mode, ok := test.creationModes[item.Path]
		if !ok || mode > 4095 {
			return refuse()
		}
		total += item.Size
	}
	rows := make([]nativeaction.ExpectedProduct, len(collected))
	for i, item := range collected {
		identity := nativeRequestIdentity(item.Bytes)
		if identity.Size != item.Size || identity.SHA256 != item.SHA256 {
			return refuse()
		}
		rows[i] = nativeaction.ExpectedProduct{Path: item.Path, Identity: identity, Mode: test.creationModes[item.Path]}
	}
	owner.expected.TestProducts = rows
	owner.state = nativeRequestProductsSealed
	return nil
}

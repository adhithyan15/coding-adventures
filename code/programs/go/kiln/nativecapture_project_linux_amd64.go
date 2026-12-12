//go:build linux && amd64

package main

import (
	"errors"
	"fmt"
	"path"
	"reflect"
	"sort"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

// nativePreparedCapture owns the association between pure audit values and
// this application's actual handoff. The core sees no file/descriptor. We
// retain small invocation copies for comparison immediately before each call,
// and original product facts before writable test copies can change them.
type nativePreparedCapture struct {
	core                      *nativecapture.Prepared
	invocations               map[string]nativeCapturedInvocation
	products                  []nativecapture.ProductInput
	phaseNames                []string
	phaseStarts               []int
	nextPhase, nextInvocation int
	productsCaptured          bool
}

type nativeCapturedInvocation struct {
	kind, name, cwd, configSHA string
	argv                       []string
	ordinal                    int
}

func nativeCaptureStepID(phase string, index int) string {
	return fmt.Sprintf("%s:%d", phase, index)
}

// This explicit guard makes a future main-package field addition refuse v2
// until its closed projection is reviewed. Reflection observes type metadata,
// never a host service; encoding remains in the portable closed-schema core.
func checkNativeCapturePlanShape() error {
	checks := []struct {
		typeOf reflect.Type
		fields []string
	}{
		{reflect.TypeOf(NativePlan{}), []string{"Schema", "Status", "Package", "Target", "Inputs", "Outputs", "Tools", "Phases"}},
		{reflect.TypeOf(NativePlanPhase{}), []string{"Name", "DependsOn", "Inputs", "Outputs", "Steps"}},
		{reflect.TypeOf(NativePlanStep{}), []string{"Kind", "Name", "Argv"}},
	}
	for _, check := range checks {
		if check.typeOf.NumField() != len(check.fields) {
			return errors.New("native capture plan shape is unsupported")
		}
		for i, name := range check.fields {
			if check.typeOf.Field(i).Name != name {
				return errors.New("native capture plan field is unsupported")
			}
		}
	}
	return nil
}

func projectNativeCapturePlan(plan NativePlan) nativecapture.Plan {
	result := nativecapture.Plan{Schema: plan.Schema, Status: plan.Status, Package: plan.Package,
		Target: plan.Target, Inputs: plan.Inputs, Outputs: plan.Outputs, Tools: plan.Tools,
		Phases: make([]nativecapture.PlanPhase, 0, len(plan.Phases))}
	for _, phase := range plan.Phases {
		row := nativecapture.PlanPhase{Name: phase.Name, DependsOn: phase.DependsOn,
			Inputs: phase.Inputs, Outputs: phase.Outputs,
			Steps: make([]nativecapture.PlanStep, 0, len(phase.Steps))}
		for _, step := range phase.Steps {
			row.Steps = append(row.Steps, nativecapture.PlanStep{Kind: step.Kind, Name: step.Name, Argv: step.Argv})
		}
		result.Phases = append(result.Phases, row)
	}
	return result
}

func prepareNativeCapture(run *nativePreparedRun) (*nativePreparedCapture, error) {
	if err := checkNativeCapturePlanShape(); err != nil {
		return nil, err
	}
	if run.Frozen == nil || run.Frozen.Source == nil || run.Build == nil || run.Test == nil {
		return nil, errors.New("native capture requires owned preparation state")
	}
	// Native preparation already admitted these fixed headers. Repeat the
	// small count guard before projecting them, then let the shared portable
	// preflight examine borrowed operands before retaining effective argv.
	if len(run.Plan.Phases) != 2 || len(run.Plan.Phases[0].Steps) > maxNativePlanSteps ||
		len(run.Plan.Phases[1].Steps) > maxNativePlanSteps-len(run.Plan.Phases[0].Steps) {
		return nil, errors.New("native capture phase/step headers exceed their profile")
	}
	plan := projectNativeCapturePlan(run.Plan)
	if err := nativecapture.PreflightPlan(plan); err != nil {
		return nil, err
	}
	build, ok := run.Frozen.Source.bytes[path.Join(run.Plan.Package, "BUILD")]
	if !ok {
		return nil, errors.New("native capture frozen BUILD is missing")
	}
	facts := nativecapture.PreparedFacts{
		FrozenBuild: nativecapture.IdentityOf(build),
		Runner: nativecapture.Executable{Identity: nativecapture.Identity{Size: run.Executables.RunnerSize,
			SHA256: run.Executables.RunnerSHA256}, Mode: 0o500},
		SourceFiles: make([]nativecapture.SourceFile, 0), Tools: make([]nativecapture.Tool, 0),
		Phases: make([]nativecapture.PhaseCapture, 0, len(run.Plan.Phases)),
	}
	for _, tool := range run.Executables.Tools {
		facts.Tools = append(facts.Tools, nativecapture.Tool{Name: tool.Name,
			Identity: nativecapture.Identity{Size: tool.Size, SHA256: tool.SHA256}, Mode: 0o500})
	}
	sourceNames := map[string]bool{}
	for _, phase := range run.Plan.Phases {
		for _, name := range phase.Inputs {
			sourceNames[name] = true
		}
	}
	names := make([]string, 0, len(sourceNames))
	for name := range sourceNames {
		names = append(names, name)
	}
	sort.Strings(names)
	for _, name := range names {
		data, ok := run.Frozen.Source.bytes[path.Join(run.Plan.Package, name)]
		if !ok {
			return nil, errors.New("native capture selected source was not frozen")
		}
		facts.SourceFiles = append(facts.SourceFiles, nativecapture.SourceFile{Path: name, Identity: nativecapture.IdentityOf(data)})
	}
	capture := &nativePreparedCapture{invocations: make(map[string]nativeCapturedInvocation),
		products: make([]nativecapture.ProductInput, 0)}
	for _, phase := range run.Plan.Phases {
		workspace := run.Build
		if phase.Name == "test" {
			workspace = run.Test
		}
		row := nativecapture.PhaseCapture{Name: phase.Name,
			SourceInputs: make([]nativecapture.SourceInput, 0, len(phase.Inputs)),
			Steps:        make([]nativecapture.StepCapture, 0, len(phase.Steps))}
		capture.phaseNames = append(capture.phaseNames, phase.Name)
		capture.phaseStarts = append(capture.phaseStarts, len(capture.invocations))
		for _, name := range phase.Inputs {
			mode, ok := workspace.creationModes[name]
			if !ok {
				return nil, errors.New("native capture source creation mode is missing")
			}
			row.SourceInputs = append(row.SourceInputs, nativecapture.SourceInput{Path: name, Mode: int(mode)})
		}
		for index, step := range phase.Steps {
			argv := append([]string{step.Name}, step.Argv...)
			observed := nativecapture.StepCapture{Index: index, Kind: step.Kind,
				Name: step.Name, Argv: argv, Cwd: workspace.Path}
			sealed := nativeCapturedInvocation{kind: step.Kind, name: step.Name,
				cwd: workspace.Path, argv: argv, ordinal: len(capture.invocations)}
			if step.Kind == "tool" {
				config, ok := run.Configs[nativeCaptureStepID(phase.Name, index)]
				if !ok {
					return nil, errors.New("native capture tool configuration is missing")
				}
				observed.Action = "."
				observed.Configuration = &nativecapture.Configuration{Bytes: config.Bytes, SHA256: config.SHA256}
				sealed.configSHA = config.SHA256
			}
			row.Steps = append(row.Steps, observed)
			capture.invocations[nativeCaptureStepID(phase.Name, index)] = sealed
		}
		facts.Phases = append(facts.Phases, row)
	}
	var err error
	capture.core, err = nativecapture.Prepare(plan, facts)
	if err != nil {
		return nil, err
	}
	return capture, nil
}

// checkInvocation compares the very values that will enter ApplyBuiltin or
// RunNativeStep, rather than accepting a plugin-supplied digest as observation.
// A test-time mutation of a prepared plan/config cannot silently substitute a
// different invocation after successful preflight.
func (c *nativePreparedCapture) checkInvocation(phase string, index int, step NativePlanStep, argv []string, cwd string, config *nativeSealedConfig) error {
	sealed, ok := c.invocations[nativeCaptureStepID(phase, index)]
	if c.nextPhase == 0 || phase != c.phaseNames[c.nextPhase-1] || !ok || sealed.ordinal != c.nextInvocation || sealed.kind != step.Kind || sealed.name != step.Name || sealed.cwd != cwd || len(sealed.argv) != len(argv) {
		return errors.New("native capture invocation changed after preparation")
	}
	for i, arg := range argv {
		if sealed.argv[i] != arg {
			return errors.New("native capture effective argv changed after preparation")
		}
	}
	if step.Kind == "tool" {
		if config == nil || config.SHA256 != sealed.configSHA || nativeDigest(config.Bytes) != sealed.configSHA {
			return errors.New("native capture sealed configuration changed after preparation")
		}
	} else if config != nil {
		return errors.New("native capture builtin acquired a tool configuration")
	}
	c.nextInvocation++
	return nil
}

func (c *nativePreparedCapture) enterPhase(index int, name string) error {
	if index != c.nextPhase || index >= len(c.phaseNames) || name != c.phaseNames[index] || c.nextInvocation != c.phaseStarts[index] {
		return errors.New("native capture phase sequence changed after preparation")
	}
	c.nextPhase++
	return nil
}

func (c *nativePreparedCapture) finishExecution() error {
	if c.nextPhase != len(c.phaseNames) || c.nextInvocation != len(c.invocations) || !c.productsCaptured {
		return errors.New("native capture execution did not complete its prepared sequence")
	}
	return nil
}

func (c *nativePreparedCapture) takeProducts(collected []nativeCollectedOutput, test *nativeWorkspace) error {
	products := make([]nativecapture.ProductInput, 0, len(collected))
	for _, item := range collected {
		identity := nativecapture.IdentityOf(item.Bytes)
		mode, ok := test.creationModes[item.Path]
		if !ok || identity.Size != item.Size || identity.SHA256 != item.SHA256 {
			return errors.New("native capture original transfer fact is inconsistent")
		}
		products = append(products, nativecapture.ProductInput{Path: item.Path, Identity: identity, Mode: int(mode)})
	}
	c.products = products
	c.productsCaptured = true
	return nil
}

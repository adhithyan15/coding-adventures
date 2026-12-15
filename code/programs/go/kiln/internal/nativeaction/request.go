package nativeaction

import (
	"crypto/sha256"
	"encoding/hex"
	"fmt"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

// ExpectedSource asserts content identity and the full phase-specific mode.
// The caller supplies these facts independently of the completed capture.
type ExpectedSource struct {
	Path     string
	Identity nativecapture.Identity
	Mode     uint32
}

// ExpectedProduct describes original transferred bytes and initial test-copy mode.
type ExpectedProduct struct {
	Path     string
	Identity nativecapture.Identity
	Mode     uint32
}

// ExpectedStep binds the positional builtin and its argv/cwd byte identities.
type ExpectedStep struct {
	Index      uint32
	Kind, Name string
	Argv, Cwd  nativecapture.Identity
}

// Request is a caller assertion, not a second capture or an execution permit.
// The caller must keep it and products exclusively unmodified during the call.
type Request struct {
	Package, Target                   string
	ExpandedPlan, FrozenBuild, Runner nativecapture.Identity
	RunnerMode                        uint32
	BuildSources, TestSources         []ExpectedSource
	BuildSteps, TestSteps             []ExpectedStep
	TestProducts                      []ExpectedProduct
}

// Bounds are checked before comparison. In particular, signed sizes must never
// become huge unsigned quantities, and full modes must not be narrowed first.
// Capture-side admission still defines the logical-path/string profile: exact
// matching below adds no narrower package or source path convention.
func validateExpected(s nativecapture.Snapshot, expected Request) error {
	if !validID(expected.ExpandedPlan, 16<<20, false) ||
		!validID(expected.FrozenBuild, 1<<20, false) ||
		!validID(expected.Runner, 64<<20, true) {
		return fmt.Errorf("expected identity bounds")
	}
	if expected.RunnerMode > 4095 || expected.RunnerMode != 320 {
		return fmt.Errorf("expected runner mode")
	}
	validateSourceRows := func(rows []ExpectedSource) error {
		if len(rows) > 4096 {
			return fmt.Errorf("expected source count")
		}
		for i, row := range rows {
			if len(row.Path) > 4096 || row.Mode > 4095 || !validID(row.Identity, 16<<20, false) {
				return fmt.Errorf("expected source bounds")
			}
			if i > 0 && rows[i-1].Path >= row.Path {
				return fmt.Errorf("expected source order")
			}
		}
		return nil
	}
	validateStepRows := func(rows []ExpectedStep) error {
		if len(rows) > 256 {
			return fmt.Errorf("expected step count")
		}
		for _, row := range rows {
			if row.Index > 255 || !validID(row.Argv, 16<<20, false) || !validID(row.Cwd, 4096, false) {
				return fmt.Errorf("expected step bounds")
			}
		}
		return nil
	}
	if err := validateSourceRows(expected.BuildSources); err != nil {
		return err
	}
	if err := validateSourceRows(expected.TestSources); err != nil {
		return err
	}
	if err := validateExpectedSourceUnion(expected.BuildSources, expected.TestSources); err != nil {
		return err
	}
	if err := validateStepRows(expected.BuildSteps); err != nil {
		return err
	}
	if err := validateStepRows(expected.TestSteps); err != nil {
		return err
	}
	if len(expected.TestProducts) > 256 {
		return fmt.Errorf("expected product count")
	}
	var productsTotal uint64
	for _, row := range expected.TestProducts {
		if len(row.Path) > 256 || row.Mode > 4095 || !validID(row.Identity, 16<<20, false) {
			return fmt.Errorf("expected product bounds")
		}
		if !add(&productsTotal, uint64(row.Identity.Size)) || productsTotal > 64<<20 {
			return fmt.Errorf("expected product total")
		}
	}
	if expected.Package != s.Package || expected.Target != s.Target ||
		expected.RunnerMode != uint32(s.Runner.Mode) || expected.ExpandedPlan != s.ExpandedPlan ||
		expected.FrozenBuild != s.FrozenBuild || expected.Runner != s.Runner.Identity {
		return fmt.Errorf("request identity")
	}
	checkSources := func(actual []nativecapture.SourceInput, want []ExpectedSource) error {
		if len(actual) != len(want) {
			return fmt.Errorf("source rows")
		}
		for i, input := range actual {
			row := want[i]
			if row.Path != input.Path || row.Mode != uint32(input.Mode) {
				return fmt.Errorf("source mismatch")
			}
			file, ok := findSource(s.SourceFiles, input.Path)
			if !ok || row.Identity != file.Identity {
				return fmt.Errorf("source identity")
			}
		}
		return nil
	}
	checkSteps := func(actual []nativecapture.Step, want []ExpectedStep) error {
		if len(actual) != len(want) {
			return fmt.Errorf("step rows")
		}
		for i, step := range actual {
			row := want[i]
			if row.Index != uint32(step.Index) || row.Kind != step.Kind || row.Name != step.Name || row.Argv != step.Argv || row.Cwd != step.Cwd {
				return fmt.Errorf("step mismatch")
			}
		}
		return nil
	}
	if err := checkSources(s.Phases[0].SourceInputs, expected.BuildSources); err != nil {
		return err
	}
	if err := checkSources(s.Phases[1].SourceInputs, expected.TestSources); err != nil {
		return err
	}
	if err := checkSteps(s.Phases[0].Steps, expected.BuildSteps); err != nil {
		return err
	}
	if err := checkSteps(s.Phases[1].Steps, expected.TestSteps); err != nil {
		return err
	}
	products := s.Phases[1].ProductInputs
	if len(products) != len(expected.TestProducts) {
		return fmt.Errorf("product rows")
	}
	for i, product := range products {
		row := expected.TestProducts[i]
		if row.Path != product.Path || row.Identity != product.Identity || row.Mode != uint32(product.Mode) {
			return fmt.Errorf("product mismatch")
		}
	}
	return nil
}

// Two sorted lists admit a linear, allocation-free union count. A shared path
// appears once in the content table, while each phase may give it a different
// full mode. Distinct paths with equal content identities remain valid.
func validateExpectedSourceUnion(build, test []ExpectedSource) error {
	i, j, count := 0, 0, 0
	var total uint64
	for i < len(build) || j < len(test) {
		var row ExpectedSource
		switch {
		case j == len(test) || i < len(build) && build[i].Path < test[j].Path:
			row = build[i]
			i++
		case i == len(build) || test[j].Path < build[i].Path:
			row = test[j]
			j++
		default:
			row = build[i]
			if row.Identity != test[j].Identity {
				return fmt.Errorf("expected shared source identity")
			}
			i++
			j++
		}
		count++
		if count > 4096 || !add(&total, uint64(row.Identity.Size)) || total > 256<<20 {
			return fmt.Errorf("expected source union bounds")
		}
	}
	return nil
}

// MakeNativeRequestReceipt emits a completion-time producer assertion. Complete
// validates supplied facts; it proves no native execution, tests, quiescence,
// cleanup, truth, authentication, freshness, or cache/skip authority.
//
// The one Complete call below yields owned facts for both phases. Existing
// Complete buffers precede comparison. Both key budgets and the whole-document
// count precede every NEW recipe/key/digest/output buffer. No caller memory is
// retained, and errors return nil output rather than partially encoded bytes.
func MakeNativeRequestReceipt(prepared *nativecapture.Prepared, products []nativecapture.ProductInput, expected Request) ([]byte, error) {
	if prepared == nil {
		return nil, fmt.Errorf("nil prepared")
	}
	s, snapshot, _, err := prepared.Complete(products)
	if err != nil {
		return nil, err
	}
	if err := validateCompleted(s, snapshot); err != nil {
		return nil, err
	}
	for _, phase := range s.Phases {
		if err := validateMappedPhase(s, phase); err != nil {
			return nil, err
		}
	}
	if err := validateExpected(s, expected); err != nil {
		return nil, err
	}
	var lengths [2]uint64
	for i, phase := range s.Phases {
		lengths[i], err = measureMappedPhase(s, phase.Name, phase)
		if err != nil {
			return nil, err
		}
	}
	outputLength, err := measureAudit(s)
	if err != nil {
		return nil, err
	}

	// Fixed-width lowercase hex substitutes for the placeholders only after
	// every phase and document bound has passed. Keys use original product rows.
	digest := sha256.Sum256(snapshot)
	snapshotHex := hex.EncodeToString(digest[:])
	var keys [2]string
	for i, phase := range s.Phases {
		key, err := keyFromCompletedPhase(s, phase.Name, phase, lengths[i])
		if err != nil {
			return nil, err
		}
		keys[i] = hex.EncodeToString(key[:])
	}
	out := &writer{b: make([]byte, 0, int(outputLength))}
	emitAudit(out, s, snapshotHex, keys)
	if out.err != nil || out.n != outputLength {
		return nil, fmt.Errorf("receipt encoding")
	}
	return out.b, nil
}

// Counting and emission traverse the same owned fields in the same closed
// order. Expected Request is never an emitter input, even after a match.
func writeOwnedRequest(w *writer, s nativecapture.Snapshot) {
	w.raw(`{"package":`)
	w.quoted(s.Package)
	w.raw(`,"target":`)
	w.quoted(s.Target)
	w.raw(`,"expanded_plan":`)
	w.identity(s.ExpandedPlan)
	w.raw(`,"frozen_build":`)
	w.identity(s.FrozenBuild)
	w.raw(`,"runner":`)
	w.identity(s.Runner.Identity)
	w.raw(`,"runner_mode":`)
	w.integer(int64(s.Runner.Mode))
	w.raw(`,"build_sources":[`)
	writeOwnedSources(w, s, s.Phases[0])
	w.raw(`],"test_sources":[`)
	writeOwnedSources(w, s, s.Phases[1])
	w.raw(`],"build_steps":[`)
	writeOwnedSteps(w, s.Phases[0].Steps)
	w.raw(`],"test_steps":[`)
	writeOwnedSteps(w, s.Phases[1].Steps)
	w.raw(`],"test_products":[`)
	writeOwnedProducts(w, s.Phases[1].ProductInputs)
	w.raw(`]}`)
}

func writeOwnedSteps(w *writer, rows []nativecapture.Step) {
	for i, step := range rows {
		if i != 0 {
			w.raw(`,`)
		}
		w.raw(`{"index":`)
		w.integer(int64(step.Index))
		w.raw(`,"kind":`)
		w.quoted(step.Kind)
		w.raw(`,"name":`)
		w.quoted(step.Name)
		w.raw(`,"argv":`)
		w.identity(step.Argv)
		w.raw(`,"cwd":`)
		w.identity(step.Cwd)
		w.raw(`}`)
	}
}

func writeOwnedSources(w *writer, s nativecapture.Snapshot, phase nativecapture.Phase) {
	for i, input := range phase.SourceInputs {
		if i != 0 {
			w.raw(`,`)
		}
		file, ok := findSource(s.SourceFiles, input.Path)
		if !ok {
			w.err = fmt.Errorf("unjoined source input")
			return
		}
		w.sourceInput(input, file)
	}
}

func writeOwnedProducts(w *writer, rows []nativecapture.ProductInput) {
	for i, product := range rows {
		if i != 0 {
			w.raw(`,`)
		}
		w.product(product)
	}
}

func emitAudit(w *writer, s nativecapture.Snapshot, snapshotHex string, keys [2]string) {
	w.raw(`{"schema":"kiln.native-request-audit.v1","profile":`)
	w.quoted(nativecapture.Profile)
	w.raw(`,"snapshot_sha256":`)
	w.quoted(snapshotHex)
	w.raw(`,"request":`)
	writeOwnedRequest(w, s)
	w.raw(`,"phases":[`)
	for i, phase := range s.Phases {
		if i != 0 {
			w.raw(`,`)
		}
		w.raw(`{"phase":`)
		w.quoted(phase.Name)
		w.raw(`,"snapshot_sha256":`)
		w.quoted(snapshotHex)
		w.raw(`,"source_inputs":[`)
		writeOwnedSources(w, s, phase)
		w.raw(`],"steps":[`)
		writeOwnedSteps(w, phase.Steps)
		w.raw(`],"products":[`)
		writeOwnedProducts(w, phase.ProductInputs)
		w.raw(`],"action_key":`)
		w.quoted(keys[i])
		w.raw(`}`)
	}
	w.raw("]}\n")
}

// measureAudit is a count-only layer. Its caller has already admitted the
// snapshot shape. Fixed-width placeholders avoid computing any digest/key.
func measureAudit(s nativecapture.Snapshot) (uint64, error) {
	const placeholder = "0000000000000000000000000000000000000000000000000000000000000000"
	counter := &writer{}
	emitAudit(counter, s, placeholder, [2]string{placeholder, placeholder})
	if counter.err != nil || counter.n > 256<<10 {
		return 0, fmt.Errorf("receipt size")
	}
	return counter.n, nil
}

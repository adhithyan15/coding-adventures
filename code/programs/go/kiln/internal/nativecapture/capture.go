package nativecapture

import (
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"
)

const placeholderSHA = "0000000000000000000000000000000000000000000000000000000000000000"

func text(s string, limit int, empty bool) bool {
	return len(s) <= limit && (empty || s != "") && utf8.ValidString(s) && !strings.ContainsRune(s, 0)
}
func identifier(s string, limit int) bool {
	if !text(s, limit, false) {
		return false
	}
	for i, c := range []byte(s) {
		if !(c >= 'A' && c <= 'Z' || c >= 'a' && c <= 'z' || c == '_' || i > 0 && (c >= '0' && c <= '9' || c == '-')) {
			return false
		}
	}
	return true
}
func logicalPath(s string, limit int) bool {
	if !text(s, limit, false) || strings.HasPrefix(s, "/") || strings.ContainsAny(s, `\:`) {
		return false
	}
	for _, c := range s {
		if unicode.IsControl(c) {
			return false
		}
	}
	for _, part := range strings.Split(s, "/") {
		if part == "" || part == "." || part == ".." || part == ".git" {
			return false
		}
	}
	return true
}
func pathList(values []string, count, size int) bool {
	if len(values) > count {
		return false
	}
	for i, value := range values {
		if !logicalPath(value, size) || i > 0 && values[i-1] >= value {
			return false
		}
	}
	return true
}
func lowerSHA(s string) bool {
	if len(s) != 64 {
		return false
	}
	for _, c := range []byte(s) {
		if !(c >= '0' && c <= '9' || c >= 'a' && c <= 'f') {
			return false
		}
	}
	return true
}
func identity(id Identity, limit int64, nonempty bool) bool {
	return id.Size >= 0 && id.Size <= limit && (!nonempty || id.Size != 0) && lowerSHA(id.SHA256)
}
func mode(value int) bool { return value >= 0 && value <= 4095 }
func collides(a, b string) bool {
	return a == b || strings.HasPrefix(a, b+"/") || strings.HasPrefix(b, a+"/")
}

// Sorted neighbors are insufficient: "a", "a-b", "a/child" still collide.
// Keep bounded previously admitted names and inspect actual segment prefixes.
func ancestorCollision(names []string) bool {
	seen := make(map[string]bool, len(names))
	for _, name := range names {
		for i := 0; i < len(name); i++ {
			if name[i] == '/' && seen[name[:i]] {
				return true
			}
		}
		seen[name] = true
	}
	return false
}

func validatePlan(p Plan) error {
	if p.Schema != 1 || p.Status != "unresolved-structural" {
		return reject("plan", "schema_status")
	}
	if p.Package != "." && !logicalPath(p.Package, 4096) || !identifier(p.Target, 256) {
		return reject("plan", "package_target")
	}
	if !pathList(p.Inputs, maxSources, 4096) || !pathList(p.Outputs, maxOutputs, 256) || len(p.Tools) > maxTools {
		return reject("plan", "names")
	}
	for i, name := range p.Tools {
		if !identifier(name, 64) || i > 0 && p.Tools[i-1] >= name {
			return reject("tools", "names")
		}
	}
	if len(p.Phases) != 2 || p.Phases[0].Name != "build" || p.Phases[1].Name != "test" {
		return reject("plan", "phases")
	}
	build, test := p.Phases[0], p.Phases[1]
	if len(build.DependsOn) != 0 || !slices.Equal(build.Inputs, p.Inputs) || !slices.Equal(build.Outputs, p.Outputs) ||
		len(test.DependsOn) != 1 || test.DependsOn[0] != p.Target+":build" || len(test.Outputs) != 0 ||
		!pathList(test.Inputs, maxSources, 4096) || len(test.Steps) == 0 {
		return reject("plan", "phase_relations")
	}
	for _, input := range p.Inputs {
		if _, ok := slices.BinarySearch(test.Inputs, input); !ok {
			return reject("plan", "source_union")
		}
	}
	if ancestorCollision(test.Inputs) || ancestorCollision(p.Outputs) {
		return reject("plan", "path_collision")
	}
	// Native admission has already excluded collisions. Preserve that essential
	// relation independently in the portable statement instead of trusting it.
	for _, output := range p.Outputs {
		for _, input := range test.Inputs {
			if collides(output, input) {
				return reject("plan", "path_collision")
			}
		}
	}
	steps, args := 0, 0
	for _, phase := range p.Phases {
		if len(phase.Steps) > maxSteps-steps {
			return reject("plan", "step_count")
		}
		steps += len(phase.Steps)
		for _, step := range phase.Steps {
			if !identifier(step.Name, 64) || step.Kind != "tool" && step.Kind != "builtin" {
				return reject("plan", "step_variant")
			}
			if step.Kind == "tool" {
				if _, ok := slices.BinarySearch(p.Tools, step.Name); !ok {
					return reject("plan", "undeclared_tool")
				}
			} else if step.Name != "copy" && step.Name != "mkdir" && step.Name != "remove" && step.Name != "write" {
				return reject("plan", "unknown_builtin")
			}
			if step.Kind == "builtin" {
				want := 1
				if step.Name == "copy" || step.Name == "write" {
					want = 2
				}
				if len(step.Argv) != want {
					return reject("plan", "builtin_arity")
				}
				for i, arg := range step.Argv {
					if step.Name == "write" && i == 1 {
						continue
					}
					if !logicalPath(arg, 4096) {
						return reject("plan", "builtin_path")
					}
				}
			}
			if len(step.Argv) >= maxArgStrings-args {
				return reject("plan", "argv_count")
			}
			args += len(step.Argv) + 1
			for _, arg := range step.Argv {
				if !text(arg, maxArgBytes, true) {
					return reject("plan", "argv_text")
				}
			}
		}
	}
	return nil
}

func validateFacts(p Plan, facts PreparedFacts) error {
	if !identity(facts.FrozenBuild, 1<<20, false) {
		return reject("frozen_build", "identity")
	}
	if len(facts.SourceFiles) != len(p.Phases[1].Inputs) {
		return reject("source_files", "bijection")
	}
	total := int64(0)
	for i, file := range facts.SourceFiles {
		if file.Path != p.Phases[1].Inputs[i] || !identity(file.Identity, maxSourceBytes, false) || file.Size > maxSourceTotal-total {
			return reject("source_files", "identity_bijection_limit")
		}
		total += file.Size
		if file.Path == "BUILD" && file.Identity != facts.FrozenBuild {
			return reject("source_files", "build_identity")
		}
	}
	if !identity(facts.Runner.Identity, maxExecutableBytes, true) || facts.Runner.Mode != 320 {
		return reject("runner", "identity_mode")
	}
	total = facts.Runner.Size
	if len(facts.Tools) != len(p.Tools) {
		return reject("tools", "bijection")
	}
	for i, tool := range facts.Tools {
		if tool.Name != p.Tools[i] || !identity(tool.Identity, maxExecutableBytes, true) || tool.Mode != 320 || tool.Size > maxExecutableTotal-total {
			return reject("tools", "identity_mode_bijection_limit")
		}
		total += tool.Size
	}
	if len(facts.Phases) != 2 {
		return reject("phases", "count")
	}
	for i, phase := range facts.Phases {
		plan := p.Phases[i]
		if phase.Name != plan.Name || len(phase.SourceInputs) != len(plan.Inputs) || len(phase.Steps) != len(plan.Steps) {
			return reject("phases", "bijection")
		}
		for j, input := range phase.SourceInputs {
			if input.Path != plan.Inputs[j] || !mode(input.Mode) {
				return reject("source_inputs", "path_mode")
			}
		}
		cwd := ""
		for j, step := range phase.Steps {
			expected := plan.Steps[j]
			if step.Index != j || step.Kind != expected.Kind || step.Name != expected.Name || len(step.Argv) != len(expected.Argv)+1 || step.Argv[0] != expected.Name || !slices.Equal(step.Argv[1:], expected.Argv) {
				return reject("steps", "plan_handoff")
			}
			if !text(step.Cwd, 4096, false) || !strings.HasPrefix(step.Cwd, "/") || j > 0 && step.Cwd != cwd {
				return reject("steps", "cwd")
			}
			cwd = step.Cwd
			if step.Kind == "builtin" {
				if step.Action != "" || step.Configuration != nil {
					return reject("steps", "builtin_fields")
				}
			} else {
				config := step.Configuration
				if step.Action != "." || config == nil || len(config.Bytes) > maxConfigBytes || !lowerSHA(config.SHA256) {
					return reject("steps", "tool_fields")
				}
				if IdentityOf(config.Bytes).SHA256 != config.SHA256 {
					return reject("steps", "configuration_identity")
				}
			}
		}
	}
	return nil
}

// PreflightPlan admits a borrowed closed projection before a native caller
// copies operand slices or captures effective argv. It checks the same plan
// invariants as Prepare, then counts the exact plan and every effective argv
// document against their shared budget. It retains no values and allocates no
// complete representation. The plan must remain stable during this call;
// passing this gate does not replace Prepare's fixed-fact/final-size checks.
func PreflightPlan(plan Plan) error {
	_, err := planPreimageSize(plan)
	return err
}

func planPreimageSize(plan Plan) (int, error) {
	if err := validatePlan(plan); err != nil {
		return 0, err
	}
	planSize, err := measure(MaxPreimageBytes, func(w *jsonBytes) { writePlan(w, plan) })
	if err != nil {
		return 0, err
	}
	total := planSize
	for _, phase := range plan.Phases {
		for _, step := range phase.Steps {
			size, err := measure(MaxPreimageBytes-total, func(w *jsonBytes) { writeEffectiveArgv(w, step) })
			if err != nil {
				return 0, err
			}
			total += size
		}
	}
	return planSize, nil
}

// Prepare performs every fixed-fact and worst-case final-size check before
// allocating any complete JSON document. Product placeholders charge the full
// admitted decimal/mode widths but are not treated as real 64-MiB-total facts.
// The caller must keep inputs stable during this synchronous call. Afterward
// it may mutate/release them: only owned small metadata and identities remain.
func Prepare(plan Plan, facts PreparedFacts) (*Prepared, error) {
	planSize, err := planPreimageSize(plan)
	if err != nil {
		return nil, err
	}
	if err := validateFacts(plan, facts); err != nil {
		return nil, err
	}
	s := Snapshot{Schema: SnapshotSchema, Profile: Profile, Platform: Platform{"linux", "amd64"}, Package: plan.Package, Target: plan.Target,
		FrozenBuild: facts.FrozenBuild, ExpandedPlan: Identity{int64(planSize), placeholderSHA},
		SourceFiles: append([]SourceFile{}, facts.SourceFiles...), Runner: facts.Runner, Tools: append([]Tool{}, facts.Tools...), Phases: make([]Phase, 2)}
	total := planSize
	for i, phase := range facts.Phases {
		out := Phase{Name: phase.Name, SourceInputs: append([]SourceInput{}, phase.SourceInputs...), ProductInputs: []ProductInput{}, Steps: make([]Step, len(phase.Steps))}
		for j, step := range phase.Steps {
			size, err := measure(MaxPreimageBytes-total, func(w *jsonBytes) { w.strings(step.Argv); w.raw("\n") })
			if err != nil {
				return nil, err
			}
			total += size
			out.Steps[j] = Step{Index: j, Kind: step.Kind, Name: step.Name, Argv: Identity{int64(size), placeholderSHA}, Cwd: IdentityOf([]byte(step.Cwd)), Action: step.Action}
			if step.Configuration != nil {
				id := IdentityOf(step.Configuration.Bytes)
				out.Steps[j].Configuration = &id
			}
		}
		s.Phases[i] = out
	}
	for _, name := range plan.Outputs {
		s.Phases[1].ProductInputs = append(s.Phases[1].ProductInputs, ProductInput{name, Identity{maxOutputBytes, placeholderSHA}, 4095})
	}
	if _, err := measure(MaxSnapshotBytes, func(w *jsonBytes) { writeSnapshot(w, s); w.raw("\n") }); err != nil {
		return nil, err
	}
	if _, err := measure(MaxReceiptBytes, func(w *jsonBytes) { writeReceipt(w, s, placeholderSHA) }); err != nil {
		return nil, err
	}
	// Only after all three independent budgets pass may whole preimages exist.
	planBytes, err := emit(planSize, func(w *jsonBytes) { writePlan(w, plan) })
	if err != nil {
		return nil, err
	}
	s.ExpandedPlan = IdentityOf(planBytes)
	for i, phase := range facts.Phases {
		for j, step := range phase.Steps {
			data, err := emit(int(s.Phases[i].Steps[j].Argv.Size), func(w *jsonBytes) { w.strings(step.Argv); w.raw("\n") })
			if err != nil {
				return nil, err
			}
			s.Phases[i].Steps[j].Argv = IdentityOf(data)
		}
	}
	s.Phases[1].ProductInputs = []ProductInput{}
	return &Prepared{snapshot: s, outputs: append([]string{}, plan.Outputs...)}, nil
}

// Complete accepts only original transferred products and their observed
// initial test-copy modes. It validates/copies those facts, derives receipt
// outputs from the same rows, then measures both final documents before either
// whole representation is allocated. The returned Snapshot shares no mutable
// containers with Prepared or with caller inputs. Products must remain stable
// during this synchronous call and may be mutated or released after return.
func (p *Prepared) Complete(products []ProductInput) (Snapshot, []byte, []byte, error) {
	if p == nil || len(p.snapshot.Phases) != 2 {
		return Snapshot{}, nil, nil, reject("prepared", "uninitialized")
	}
	if len(products) != len(p.outputs) {
		return Snapshot{}, nil, nil, reject("products", "bijection")
	}
	total := int64(0)
	for i, product := range products {
		if product.Path != p.outputs[i] || !identity(product.Identity, maxOutputBytes, false) || !mode(product.Mode) || product.Size > maxOutputTotal-total {
			return Snapshot{}, nil, nil, reject("products", "identity_mode_bijection_limit")
		}
		total += product.Size
	}
	s := p.snapshot
	s.SourceFiles = append([]SourceFile{}, s.SourceFiles...)
	s.Tools = append([]Tool{}, s.Tools...)
	s.Phases = append([]Phase{}, s.Phases...)
	for i := range s.Phases {
		s.Phases[i].SourceInputs = append([]SourceInput{}, s.Phases[i].SourceInputs...)
		s.Phases[i].Steps = append([]Step{}, s.Phases[i].Steps...)
		for j := range s.Phases[i].Steps {
			if id := s.Phases[i].Steps[j].Configuration; id != nil {
				copy := *id
				s.Phases[i].Steps[j].Configuration = &copy
			}
		}
		s.Phases[i].ProductInputs = []ProductInput{}
	}
	s.Phases[1].ProductInputs = append([]ProductInput{}, products...)
	snapshotSize, err := measure(MaxSnapshotBytes, func(w *jsonBytes) { writeSnapshot(w, s); w.raw("\n") })
	if err != nil {
		return Snapshot{}, nil, nil, err
	}
	receiptSize, err := measure(MaxReceiptBytes, func(w *jsonBytes) { writeReceipt(w, s, placeholderSHA) })
	if err != nil {
		return Snapshot{}, nil, nil, err
	}
	snapshot, err := emit(snapshotSize, func(w *jsonBytes) { writeSnapshot(w, s); w.raw("\n") })
	if err != nil {
		return Snapshot{}, nil, nil, err
	}
	receipt, err := emit(receiptSize, func(w *jsonBytes) { writeReceipt(w, s, IdentityOf(snapshot).SHA256) })
	if err != nil {
		return Snapshot{}, nil, nil, err
	}
	return s, snapshot, receipt, nil
}

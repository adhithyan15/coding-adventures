package nativecapture

import (
	"encoding/json"
	"fmt"
	"math"
	"strings"
	"testing"
)

// This test-only model uses the standard JSON implementation on ASCII-only
// fixtures, independently of the production counting writer. Unknown product
// sizes charge their maximum digit widths without claiming that their sum is
// a legal final product bundle.
func templateSizes(t *testing.T, p Plan, f PreparedFacts) (int, int) {
	t.Helper()
	planSize, err := measure(math.MaxInt, func(w *jsonBytes) { writePlan(w, p) })
	if err != nil {
		t.Fatal(err)
	}
	s := Snapshot{Schema: SnapshotSchema, Profile: Profile, Platform: Platform{"linux", "amd64"}, Package: p.Package, Target: p.Target, FrozenBuild: f.FrozenBuild, ExpandedPlan: id(int64(planSize)), SourceFiles: f.SourceFiles, Runner: f.Runner, Tools: f.Tools, Phases: []Phase{}}
	for _, phase := range f.Phases {
		out := Phase{Name: phase.Name, SourceInputs: phase.SourceInputs, ProductInputs: []ProductInput{}, Steps: []Step{}}
		for _, step := range phase.Steps {
			argv, _ := json.Marshal(step.Argv)
			row := Step{Index: step.Index, Kind: step.Kind, Name: step.Name, Argv: id(int64(len(argv) + 1)), Cwd: IdentityOf([]byte(step.Cwd)), Action: step.Action}
			if step.Configuration != nil {
				identity := IdentityOf(step.Configuration.Bytes)
				row.Configuration = &identity
			}
			out.Steps = append(out.Steps, row)
		}
		s.Phases = append(s.Phases, out)
	}
	type tool struct {
		Name   string `json:"name"`
		SHA256 string `json:"sha256"`
	}
	tools := []tool{}
	for _, row := range f.Tools {
		tools = append(tools, tool{row.Name, row.SHA256})
	}
	outputs := []SourceFile{}
	for _, name := range p.Outputs {
		s.Phases[1].ProductInputs = append(s.Phases[1].ProductInputs, ProductInput{name, id(maxOutputBytes), 4095})
		outputs = append(outputs, SourceFile{name, id(maxOutputBytes)})
	}
	r := struct {
		Schema     string       `json:"schema"`
		Package    string       `json:"package"`
		Target     string       `json:"target"`
		BuildSteps int          `json:"build_steps"`
		TestSteps  int          `json:"test_steps"`
		Tools      []tool       `json:"tools"`
		Outputs    []SourceFile `json:"outputs"`
		Snapshot   Snapshot     `json:"snapshot"`
		SHA256     string       `json:"snapshot_sha256"`
	}{ReceiptSchema, p.Package, p.Target, len(p.Phases[0].Steps), len(p.Phases[1].Steps), tools, outputs, s, placeholderSHA}
	snapshot, e := json.Marshal(s)
	if e != nil {
		t.Fatal(e)
	}
	receipt, e := json.Marshal(r)
	if e != nil {
		t.Fatal(e)
	}
	return len(snapshot) + 1, len(receipt) + 1
}

func sourceCountPlan(count int, outputs bool) Plan {
	p, _ := simple()
	p.Package = "p"
	for i := 0; i < count; i++ {
		p.Phases[1].Inputs = append(p.Phases[1].Inputs, fmt.Sprintf("s%04d", i))
	}
	if outputs {
		for i := 0; i < 256; i++ {
			p.Outputs = append(p.Outputs, fmt.Sprintf("o%03d", i)+strings.Repeat("x", 250))
		}
		p.Phases[0].Outputs = p.Outputs
	}
	return p
}

func boundarySources(t *testing.T, receipt bool) int {
	t.Helper()
	low, high := 0, maxSources
	for low < high {
		mid := (low + high + 1) / 2
		p := sourceCountPlan(mid, receipt)
		s, r := templateSizes(t, p, factsFor(p))
		size, limit := s, MaxSnapshotBytes
		if receipt {
			size, limit = r, MaxReceiptBytes
		}
		if size <= limit {
			low = mid
		} else {
			high = mid - 1
		}
	}
	return low
}

func toolPlan(steps int, args []string) Plan {
	p, _ := simple()
	p.Tools = []string{"tool"}
	p.Phases[0].Steps = nil
	p.Phases[1].Steps = nil
	for i := 0; i < steps; i++ {
		phase := 0
		if i == steps-1 {
			phase = 1
		}
		p.Phases[phase].Steps = append(p.Phases[phase].Steps, PlanStep{"tool", "tool", args})
	}
	return p
}

func TestExactCountBudgetsAndOneOver(t *testing.T) {
	// 256 * (255 operands + the executable name) is exactly 65536 strings.
	p := toolPlan(maxSteps, make([]string, 255))
	if err := PreflightPlan(p); err != nil {
		t.Fatal(err)
	}
	mustPrepare(t, p, factsFor(p))
	p.Phases[1].Steps[0].Argv = append(p.Phases[1].Steps[0].Argv, "")
	if err := PreflightPlan(p); err == nil {
		t.Fatal("preflight effective argv count +1 accepted")
	}
	if _, err := Prepare(p, factsFor(p)); err == nil {
		t.Fatal("effective argv count +1 accepted")
	}
	p = toolPlan(maxSteps+1, nil)
	if _, err := Prepare(p, factsFor(p)); err == nil {
		t.Fatal("step count +1 accepted")
	}
	p, _ = simple()
	for i := 0; i < maxSources; i++ {
		p.Phases[1].Inputs = append(p.Phases[1].Inputs, fmt.Sprintf("s%04d", i))
	}
	if err := validatePlan(p); err != nil {
		t.Fatal(err)
	}
	p.Phases[1].Inputs = append(p.Phases[1].Inputs, "z")
	if err := validatePlan(p); err == nil {
		t.Fatal("source count +1 accepted")
	}
	p, _ = simple()
	for i := 0; i < maxTools; i++ {
		p.Tools = append(p.Tools, fmt.Sprintf("tool%02d", i))
	}
	mustPrepare(t, p, factsFor(p))
	p.Tools = append(p.Tools, "z")
	if err := validatePlan(p); err == nil {
		t.Fatal("tool count +1 accepted")
	}
	// Preflight charges numeric widths, not an impossible 256 * 16-MiB total.
	p, _ = simple()
	for i := 0; i < maxOutputs; i++ {
		p.Outputs = append(p.Outputs, fmt.Sprintf("o%03d", i))
	}
	p.Phases[0].Outputs = p.Outputs
	prepared := mustPrepare(t, p, factsFor(p))
	products := make([]ProductInput, maxOutputs)
	for i, name := range p.Outputs {
		products[i] = ProductInput{name, id(0), 4095}
	}
	if _, _, _, err := prepared.Complete(products); err != nil {
		t.Fatal("empty products rejected", err)
	}
	p.Outputs = append(p.Outputs, "z")
	p.Phases[0].Outputs = p.Outputs
	if err := validatePlan(p); err == nil {
		t.Fatal("output count +1 accepted")
	}
}

func TestExactResourceSizesTotalsAndOverflowControls(t *testing.T) {
	p, _ := simple()
	p.Phases[1].Inputs = []string{}
	for i := 0; i < 16; i++ {
		p.Phases[1].Inputs = append(p.Phases[1].Inputs, fmt.Sprintf("s%02d", i))
	}
	f := factsFor(p)
	f.FrozenBuild = id(1 << 20)
	for i := range f.SourceFiles {
		f.SourceFiles[i].Identity = id(maxSourceBytes)
	}
	if err := validateFacts(p, f); err != nil {
		t.Fatal(err)
	}
	f.SourceFiles[0].Size++
	if err := validateFacts(p, f); err == nil {
		t.Fatal("source per-file +1 accepted")
	}
	f.SourceFiles[0].Size = maxSourceBytes
	p.Phases[1].Inputs = append(p.Phases[1].Inputs, "z")
	f.SourceFiles = append(f.SourceFiles, SourceFile{"z", id(1)})
	if err := validateFacts(p, f); err == nil {
		t.Fatal("source aggregate +1 accepted")
	}
	f.SourceFiles[0].Size = math.MaxInt64
	if err := validateFacts(p, f); err == nil {
		t.Fatal("source signed overflow accepted")
	}
	p, _ = simple()
	p.Tools = []string{"a", "b", "c"}
	f = factsFor(p)
	f.Runner.Identity = id(maxExecutableBytes)
	for i := range f.Tools {
		f.Tools[i].Identity = id(maxExecutableBytes)
	}
	if err := validateFacts(p, f); err != nil {
		t.Fatal(err)
	}
	p.Tools = append(p.Tools, "d")
	f.Tools = append(f.Tools, Tool{"d", id(1), 320})
	if err := validateFacts(p, f); err == nil {
		t.Fatal("executable aggregate +1 accepted")
	}
	p, _ = simple()
	p.Outputs = []string{"a", "b", "c", "d", "e"}
	p.Phases[0].Outputs = p.Outputs
	prepared := mustPrepare(t, p, factsFor(p))
	products := make([]ProductInput, 5)
	for i, name := range p.Outputs {
		size := maxOutputBytes
		if i == 4 {
			size = 0
		}
		products[i] = ProductInput{name, id(size), 0}
	}
	if _, _, _, err := prepared.Complete(products); err != nil {
		t.Fatal(err)
	}
	products[4].Size = 1
	if _, _, _, err := prepared.Complete(products); err == nil {
		t.Fatal("product aggregate +1 accepted")
	}
}

func TestTextAndConfigurationBounds(t *testing.T) {
	p := toolPlan(1, []string{strings.Repeat("x", maxArgBytes)})
	p.Package = strings.Repeat("p", 4096)
	p.Target = strings.Repeat("t", 256)
	p.Phases[1].DependsOn = []string{p.Target + ":build"}
	p.Tools = []string{strings.Repeat("a", 64)}
	p.Phases[1].Steps[0].Name = p.Tools[0]
	p.Phases[1].Inputs = []string{strings.Repeat("s", 4096)}
	p.Outputs = []string{strings.Repeat("o", 256)}
	p.Phases[0].Outputs = p.Outputs
	f := factsFor(p)
	f.Phases[1].Steps[0].Cwd = "/" + strings.Repeat("c", 4095)
	f.Phases[1].Steps[0].Configuration = &Configuration{make([]byte, maxConfigBytes), ""}
	f.Phases[1].Steps[0].Configuration.SHA256 = IdentityOf(f.Phases[1].Steps[0].Configuration.Bytes).SHA256
	mustPrepare(t, p, f)
	for name, change := range map[string]func(*Plan, *PreparedFacts){
		"package": func(p *Plan, f *PreparedFacts) { p.Package += "x" },
		"target":  func(p *Plan, f *PreparedFacts) { p.Target += "x" },
		"tool":    func(p *Plan, f *PreparedFacts) { p.Tools[0] += "x" },
		"source":  func(p *Plan, f *PreparedFacts) { p.Phases[1].Inputs[0] += "x" },
		"output":  func(p *Plan, f *PreparedFacts) { p.Outputs[0] += "x" },
		"operand": func(p *Plan, f *PreparedFacts) { p.Phases[1].Steps[0].Argv[0] += "x" },
		"cwd":     func(p *Plan, f *PreparedFacts) { f.Phases[1].Steps[0].Cwd += "x" },
		"config": func(p *Plan, f *PreparedFacts) {
			f.Phases[1].Steps[0].Configuration.Bytes = make([]byte, maxConfigBytes+1)
		},
	} {
		t.Run(name, func(t *testing.T) {
			// Rebuild independent finite values so one failure cannot mask another.
			q := toolPlan(1, nil)
			g := factsFor(q)
			switch name {
			case "package":
				q.Package = strings.Repeat("p", 4096)
			case "target":
				q.Target = strings.Repeat("t", 256)
			case "tool":
				q.Tools = []string{strings.Repeat("a", 64)}
			case "source":
				q.Phases[1].Inputs = []string{strings.Repeat("s", 4096)}
			case "output":
				q.Outputs = []string{strings.Repeat("o", 256)}
			case "operand":
				q.Phases[1].Steps[0].Argv = []string{strings.Repeat("x", maxArgBytes)}
			case "cwd":
				g.Phases[1].Steps[0].Cwd = "/" + strings.Repeat("c", 4095)
			}
			change(&q, &g)
			if _, err := Prepare(q, g); err == nil {
				t.Fatal("one-over text/config bound accepted")
			}
		})
	}
	for _, name := range []string{"", "/abs", "a//b", "a/./b", "a/../b", "a\\b", "a:b", "a/.git/b", "a\nb", "\xff", strings.Repeat("x", 4097)} {
		if logicalPath(name, 4096) {
			t.Errorf("invalid logical path %q", name)
		}
	}
	for _, name := range []string{"1a", "a!", "é", strings.Repeat("a", 65)} {
		if identifier(name, 64) {
			t.Errorf("invalid identifier %q", name)
		}
	}
	for _, name := range []string{"a_1-b", "_"} {
		if !identifier(name, 64) {
			t.Errorf("valid identifier %q", name)
		}
	}
}

func TestPreimageBudgetExactAndOneOverAndEscapingGrowth(t *testing.T) {
	arg := strings.Repeat("x", maxArgBytes)
	p := toolPlan(1, []string{arg, arg, arg, arg, arg, arg, arg, arg})
	p.Package = "p"
	count := func(p Plan) int {
		n, e := measure(math.MaxInt, func(w *jsonBytes) { writePlan(w, p) })
		if e != nil {
			t.Fatal(e)
		}
		a, e := measure(math.MaxInt, func(w *jsonBytes) { w.strings(append([]string{"tool"}, p.Phases[1].Steps[0].Argv...)); w.raw("\n") })
		if e != nil {
			t.Fatal(e)
		}
		return n + a
	}
	excess := count(p) - MaxPreimageBytes
	if excess%2 != 0 {
		p.Package += "p"
		excess++
	}
	p.Phases[1].Steps[0].Argv[7] = arg[:len(arg)-excess/2]
	if got := count(p); got != MaxPreimageBytes {
		t.Fatalf("boundary setup %d", got)
	}
	if err := PreflightPlan(p); err != nil {
		t.Fatal(err)
	}
	mustPrepare(t, p, factsFor(p))
	p.Package += "p"
	if err := PreflightPlan(p); err == nil {
		t.Fatal("preflight preimage byte +1 accepted")
	}
	if _, err := Prepare(p, factsFor(p)); err == nil {
		t.Fatal("aggregate preimage byte +1 accepted")
	}
	p = toolPlan(1, []string{strings.Repeat("\x01", maxArgBytes), strings.Repeat("\x01", maxArgBytes), strings.Repeat("\x01", maxArgBytes)})
	if err := PreflightPlan(p); err == nil {
		t.Fatal("preflight escaping-expanded plan accepted")
	}
	if _, err := Prepare(p, factsFor(p)); err == nil {
		t.Fatal("escaping-expanded plan accepted")
	}
}

func TestPlanPreflightUsesBorrowedOperandsAndRejectsCountBeforeTextWork(t *testing.T) {
	p := toolPlan(1, make([]string, maxArgStrings))
	// This operand would fail UTF8 admission if inspected. The complete count
	// must refuse first, without capturing a 65537-entry effective argv slice.
	p.Phases[1].Steps[0].Argv[0] = "\xff"
	err := PreflightPlan(p)
	if detail, ok := err.(*Error); !ok || detail.Field != "plan" || detail.Kind != "argv_count" {
		t.Fatalf("count admission did not precede text traversal: %v", err)
	}
	p, f, _ := fixture()
	if err := PreflightPlan(p); err != nil {
		t.Fatal(err)
	}
	step := p.Phases[0].Steps[0]
	n, err := measure(MaxPreimageBytes, func(w *jsonBytes) { writeEffectiveArgv(w, step) })
	if err != nil {
		t.Fatal(err)
	}
	data, err := emit(n, func(w *jsonBytes) { writeEffectiveArgv(w, step) })
	if err != nil {
		t.Fatal(err)
	}
	want, err := measure(MaxPreimageBytes, func(w *jsonBytes) { w.strings(f.Phases[0].Steps[0].Argv); w.raw("\n") })
	if err != nil || n != want {
		t.Fatalf("effective argv size drift: %d != %d: %v", n, want, err)
	}
	prepared := mustPrepare(t, p, f)
	if prepared.snapshot.Phases[0].Steps[0].Argv != IdentityOf(data) {
		t.Fatal("borrowed-plan count differs from captured effective argv")
	}
	p.Schema = 2
	if err := PreflightPlan(p); err == nil {
		t.Fatal("preflight bypassed plan validation")
	}
}

func TestSnapshotAndReceiptPreflightAreIndependent(t *testing.T) {
	p, _ := simple()
	for i := 0; i < 1000; i++ {
		p.Phases[1].Inputs = append(p.Phases[1].Inputs, fmt.Sprintf("s%04d", i)+strings.Repeat("x", 200))
	}
	if _, err := Prepare(p, factsFor(p)); err == nil {
		t.Fatal("oversize snapshot template accepted")
	}
	p = sourceCountPlan(boundarySources(t, true)+1, true)
	size, receiptSize := templateSizes(t, p, factsFor(p))
	if size > MaxSnapshotBytes || receiptSize <= MaxReceiptBytes {
		t.Fatalf("negative control masks intended receipt bound: snapshot=%d receipt=%d", size, receiptSize)
	}
	if _, err := Prepare(p, factsFor(p)); err == nil {
		t.Fatal("oversize combined receipt template accepted")
	}
	// Exercise the two independent final guards even against internal corruption;
	// ordinary callers cannot install fields in an already prepared value.
	q, g := simple()
	prepared := mustPrepare(t, q, g)
	prepared.snapshot.Package = strings.Repeat("x", MaxSnapshotBytes)
	if _, _, _, err := prepared.Complete(nil); err == nil {
		t.Fatal("final snapshot bound not checked")
	}
	prepared = mustPrepare(t, q, g)
	prepared.snapshot.Phases[1].ProductInputs = nil
	prepared.snapshot.Tools = make([]Tool, 1000)
	for i := range prepared.snapshot.Tools {
		prepared.snapshot.Tools[i] = Tool{Name: strings.Repeat("x", 64), Identity: id(1), Mode: 320}
	}
	if _, _, _, err := prepared.Complete(nil); err == nil {
		t.Fatal("final document bound not checked")
	}
}

func TestExactSnapshotAndConservativeReceiptByteLimits(t *testing.T) {
	p := sourceCountPlan(boundarySources(t, false), false)
	f := factsFor(p)
	size, _ := templateSizes(t, p, f)
	p.Package += strings.Repeat("p", MaxSnapshotBytes-size)
	if size, _ := templateSizes(t, p, f); size != MaxSnapshotBytes {
		t.Fatalf("snapshot exact-bound setup %d", size)
	}
	prepared := mustPrepare(t, p, f)
	_, snapshot, _, err := prepared.Complete(nil)
	if err != nil || len(snapshot) != MaxSnapshotBytes {
		t.Fatalf("snapshot exact bound %d %v", len(snapshot), err)
	}
	p.Package += "p"
	if _, err := Prepare(p, f); err == nil {
		t.Fatal("snapshot byte +1 accepted")
	}
	p = sourceCountPlan(boundarySources(t, true), true)
	f = factsFor(p)
	found := false
	for _, mode := range []int{384, 0, 10, 1000} {
		p.Package = "p"
		f.Phases[1].SourceInputs[0].Mode = mode
		_, size := templateSizes(t, p, f)
		gap := MaxReceiptBytes - size
		if gap < 0 || gap%2 != 0 {
			continue
		}
		p.Package += strings.Repeat("p", gap/2)
		if s, r := templateSizes(t, p, f); s <= MaxSnapshotBytes && r == MaxReceiptBytes {
			found = true
			break
		}
	}
	if !found {
		t.Fatal("no exact receipt-bound setup")
	}
	mustPrepare(t, p, f)
	// One extra mode digit contributes one byte to the nested snapshot and
	// therefore one byte to the combined receipt, without changing its paths.
	old := f.Phases[1].SourceInputs[0].Mode
	if old < 10 {
		f.Phases[1].SourceInputs[0].Mode = 10
	} else if old < 100 {
		f.Phases[1].SourceInputs[0].Mode = 100
	} else if old < 1000 {
		f.Phases[1].SourceInputs[0].Mode = 1000
	} else {
		f.Phases[1].SourceInputs[0].Mode = 999
		p.Package += "p"
	}
	_, over := templateSizes(t, p, f)
	if over != MaxReceiptBytes+1 {
		t.Fatalf("receipt exact one-over setup %d", over)
	}
	if _, err := Prepare(p, f); err == nil {
		t.Fatal("conservative receipt +1 accepted")
	}
}

func TestNonAdjacentAncestorsAndBuiltinAdmission(t *testing.T) {
	if !ancestorCollision([]string{"a", "a-b", "a/child"}) || ancestorCollision([]string{"a", "ab/child"}) {
		t.Fatal("segment ancestor check changed")
	}
	for _, kind := range []string{"source", "output"} {
		p, _ := simple()
		if kind == "source" {
			p.Phases[1].Inputs = []string{"a", "a-b", "a/child"}
		} else {
			p.Outputs = []string{"a", "a-b", "a/child"}
			p.Phases[0].Outputs = p.Outputs
		}
		if err := validatePlan(p); err == nil {
			t.Fatal("nonadjacent ancestor accepted")
		}
	}
	for _, step := range []PlanStep{{"builtin", "mkdir", nil}, {"builtin", "remove", []string{".."}}, {"builtin", "copy", []string{"a"}}, {"builtin", "copy", []string{"a", "b"}}} {
		p, _ := simple()
		p.Phases[1].Steps = []PlanStep{step}
		err := validatePlan(p)
		if step.Name == "copy" && len(step.Argv) == 2 {
			if err != nil {
				t.Fatal(err)
			}
		} else if err == nil {
			t.Fatal("malformed builtin accepted")
		}
	}
}

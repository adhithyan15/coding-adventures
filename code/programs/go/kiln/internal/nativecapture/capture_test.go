package nativecapture

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"math"
	"strings"
	"testing"
)

func hash(data string) string { sum := sha256.Sum256([]byte(data)); return hex.EncodeToString(sum[:]) }
func id(size int64) Identity  { return Identity{size, placeholderSHA} }

// The fixture has one selected BUILD, one ordinary source, a test-only source,
// both step variants and two declared products. No filesystem fixture is read.
func fixture() (Plan, PreparedFacts, []ProductInput) {
	p := Plan{Schema: 1, Status: "unresolved-structural", Package: "pkg", Target: "app",
		Inputs: []string{"BUILD", "input"}, Outputs: []string{"a", "z"}, Tools: []string{"tool"}}
	p.Phases = []PlanPhase{
		{Name: "build", Inputs: p.Inputs, Outputs: p.Outputs, Steps: []PlanStep{{"builtin", "write", []string{"a", "<é>\u2028\u2029\x01\b\f\n\r\t\"\\�"}}, {"tool", "tool", []string{"build"}}}},
		{Name: "test", DependsOn: []string{"app:build"}, Inputs: []string{"BUILD", "input", "test"}, Steps: []PlanStep{{"tool", "tool", []string{"test"}}}},
	}
	f := factsFor(p)
	return p, f, []ProductInput{{"a", IdentityOf(nil), 0}, {"z", IdentityOf([]byte("original")), 4095}}
}

func factsFor(p Plan) PreparedFacts {
	f := PreparedFacts{FrozenBuild: IdentityOf([]byte("raw BUILD\r\n")), Runner: Executable{IdentityOf([]byte("runner")), 320}, SourceFiles: []SourceFile{}, Tools: []Tool{}, Phases: make([]PhaseCapture, 2)}
	for _, name := range p.Phases[1].Inputs {
		identity := IdentityOf([]byte(name))
		if name == "BUILD" {
			identity = f.FrozenBuild
		}
		f.SourceFiles = append(f.SourceFiles, SourceFile{name, identity})
	}
	for _, name := range p.Tools {
		f.Tools = append(f.Tools, Tool{name, IdentityOf([]byte(name)), 320})
	}
	for i, phase := range p.Phases {
		out := PhaseCapture{Name: phase.Name, SourceInputs: []SourceInput{}, Steps: []StepCapture{}}
		for _, name := range phase.Inputs {
			out.SourceInputs = append(out.SourceInputs, SourceInput{name, 384})
		}
		for j, step := range phase.Steps {
			capture := StepCapture{Index: j, Kind: step.Kind, Name: step.Name, Argv: append([]string{step.Name}, step.Argv...), Cwd: "/owned/" + phase.Name}
			if step.Kind == "tool" {
				capture.Action = "."
				capture.Configuration = &Configuration{[]byte("sealed config"), hash("sealed config")}
			}
			out.Steps = append(out.Steps, capture)
		}
		f.Phases[i] = out
	}
	return f
}

func simple() (Plan, PreparedFacts) {
	p := Plan{Schema: 1, Status: "unresolved-structural", Package: ".", Target: "app", Phases: []PlanPhase{
		{Name: "build"}, {Name: "test", DependsOn: []string{"app:build"}, Steps: []PlanStep{{"builtin", "mkdir", []string{"scratch"}}}},
	}}
	return p, factsFor(p)
}

func mustPrepare(t *testing.T, p Plan, f PreparedFacts) *Prepared {
	t.Helper()
	prepared, err := Prepare(p, f)
	if err != nil {
		t.Fatal(err)
	}
	return prepared
}

func TestCanonicalHandWrittenPlanSnapshotAndReceipt(t *testing.T) {
	p, f := simple()
	wantPlan := "{\"schema\":1,\"status\":\"unresolved-structural\",\"package\":\".\",\"target\":\"app\",\"inputs\":[],\"outputs\":[],\"tools\":[],\"phases\":[{\"name\":\"build\",\"depends_on\":[],\"inputs\":[],\"outputs\":[],\"steps\":[]},{\"name\":\"test\",\"depends_on\":[\"app:build\"],\"inputs\":[],\"outputs\":[],\"steps\":[{\"kind\":\"builtin\",\"name\":\"mkdir\",\"argv\":[\"scratch\"]}]}]}\n"
	prepared := mustPrepare(t, p, f)
	s, snapshot, receipt, err := prepared.Complete(nil)
	if err != nil {
		t.Fatal(err)
	}
	wantSnapshot := fmt.Sprintf(`{"schema":"kiln.native-snapshot.v1","profile":"linux-amd64-static-owned-snapshot/1","platform":{"os":"linux","arch":"amd64"},"package":".","target":"app","frozen_build":{"size":11,"sha256":"%s"},"expanded_plan":{"size":%d,"sha256":"%s"},"source_files":[],"runner":{"size":6,"sha256":"%s","mode":320},"tools":[],"phases":[{"name":"build","source_inputs":[],"product_inputs":[],"steps":[]},{"name":"test","source_inputs":[],"product_inputs":[],"steps":[{"index":0,"kind":"builtin","name":"mkdir","argv":{"size":20,"sha256":"%s"},"cwd":{"size":11,"sha256":"%s"}}]}]}`+"\n", hash("raw BUILD\r\n"), len(wantPlan), hash(wantPlan), hash("runner"), hash("[\"mkdir\",\"scratch\"]\n"), hash("/owned/test"))
	if string(snapshot) != wantSnapshot {
		t.Fatalf("snapshot\ngot  %s\nwant %s", snapshot, wantSnapshot)
	}
	wantReceipt := `{"schema":"kiln.native-run.v2","package":".","target":"app","build_steps":0,"test_steps":1,"tools":[],"outputs":[],"snapshot":` + strings.TrimSuffix(wantSnapshot, "\n") + `,"snapshot_sha256":"` + hash(wantSnapshot) + `"}` + "\n"
	if string(receipt) != wantReceipt {
		t.Fatalf("receipt\ngot %s\nwant %s", receipt, wantReceipt)
	}
	if s.ExpandedPlan != (Identity{int64(len(wantPlan)), hash(wantPlan)}) {
		t.Fatal("plan identity changed")
	}
	if bytes.Contains(receipt, []byte("null")) {
		t.Fatal("empty arrays became null")
	}
}

func TestOriginalProductsToolRowsAndIndependentIdentityRecomputation(t *testing.T) {
	p, f, products := fixture()
	s, snapshot, receipt, err := mustPrepare(t, p, f).Complete(products)
	if err != nil {
		t.Fatal(err)
	}
	if s.Schema != SnapshotSchema || s.Profile != Profile || s.Platform != (Platform{"linux", "amd64"}) {
		t.Fatal("profile changed")
	}
	if s.Phases[0].Steps[0].Configuration != nil || s.Phases[0].Steps[0].Action != "" {
		t.Fatal("builtin has tool fields")
	}
	if *s.Phases[0].Steps[1].Configuration != IdentityOf([]byte("sealed config")) {
		t.Fatal("config not exact bytes")
	}
	if s.Phases[0].Steps[0].Cwd.SHA256 != hash("/owned/build") {
		t.Fatal("cwd LF changed")
	}
	if len(s.SourceFiles) != 3 || s.SourceFiles[0].Identity != f.FrozenBuild || s.Phases[1].ProductInputs[1].SHA256 != hash("original") {
		t.Fatal("source/product association changed")
	}
	var decoded struct {
		Snapshot json.RawMessage `json:"snapshot"`
		SHA      string          `json:"snapshot_sha256"`
		Outputs  []SourceFile    `json:"outputs"`
	}
	if err := json.Unmarshal(receipt, &decoded); err != nil {
		t.Fatal(err)
	}
	if string(decoded.Snapshot)+"\n" != string(snapshot) || decoded.SHA != hash(string(snapshot)) {
		t.Fatal("nested/standalone snapshot binding changed")
	}
	if len(decoded.Outputs) != 2 || decoded.Outputs[0].Identity != products[0].Identity || decoded.Outputs[1].Path != "z" {
		t.Fatal("receipt outputs differ from test inputs")
	}
}

func TestPreparedAndReturnedSnapshotOwnTheirSmallMetadata(t *testing.T) {
	p, f, products := fixture()
	prepared := mustPrepare(t, p, f)
	_, before, receiptBefore, err := prepared.Complete(products)
	if err != nil {
		t.Fatal(err)
	}
	p.Inputs[0] = "changed"
	p.Outputs[0] = "changed"
	p.Tools[0] = "changed"
	p.Phases[0].Steps[0].Argv[0] = "changed"
	f.SourceFiles[0].SHA256 = placeholderSHA
	f.Tools[0].Mode = 0
	f.Phases[0].SourceInputs[0].Mode = 0
	f.Phases[0].Steps[0].Argv[0] = "changed"
	f.Phases[0].Steps[1].Configuration.Bytes[0] = 'X'
	s, after, receiptAfter, err := prepared.Complete(products)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(before, after) || !bytes.Equal(receiptBefore, receiptAfter) {
		t.Fatal("caller mutation changed prepared facts")
	}
	s.SourceFiles[0].Path = "changed"
	s.Tools[0].SHA256 = placeholderSHA
	s.Phases[0].SourceInputs[0].Mode = 0
	s.Phases[0].Steps[1].Configuration.Size = 0
	s.Phases[1].ProductInputs[0].Path = "changed"
	_, final, _, err := prepared.Complete(products)
	if err != nil || !bytes.Equal(before, final) {
		t.Fatal("returned snapshot mutated Prepared")
	}
	products[0].Size = 1
	if s.Phases[1].ProductInputs[0].Size != 0 {
		t.Fatal("returned product array aliases caller")
	}
}

func TestAllControlEscapesAndCountingBeforeEmission(t *testing.T) {
	input := "\"\\\b\f\n\r\t\x00\x01\x1f/<>&é�\u2028\u2029"
	want := `"\"\\\b\f\n\r\t\u0000\u0001\u001f/<>&é�\u2028\u2029"`
	n, err := measure(len(want), func(w *jsonBytes) { w.text(input) })
	if err != nil || n != len(want) {
		t.Fatalf("count=%d: %v", n, err)
	}
	got, err := emit(n, func(w *jsonBytes) { w.text(input) })
	if err != nil || string(got) != want {
		t.Fatalf("got=%q err=%v", got, err)
	}
	for c := 0; c < 32; c++ {
		_, err := measure(8, func(w *jsonBytes) { w.text(string(rune(c))) })
		if err != nil {
			t.Fatal(err)
		}
	}
	if _, err := measure(n-1, func(w *jsonBytes) { w.text(input) }); err == nil {
		t.Fatal("one-over escaping budget accepted")
	}
	if _, err := measure(100, func(w *jsonBytes) { w.text("\xff") }); err == nil {
		t.Fatal("invalid UTF8 encoded")
	}
	if _, err := emit(0, func(w *jsonBytes) { w.raw("x") }); err == nil {
		t.Fatal("overrun emitted")
	}
	if _, err := emit(1, func(w *jsonBytes) {}); err == nil {
		t.Fatal("undersized emission accepted")
	}
	w := &jsonBytes{limit: 8}
	w.text(strings.Repeat("\x01", maxArgBytes))
	if w.err == nil || w.data != nil {
		t.Fatal("counting retained complete representation")
	}
}

func TestInvalidPlanAndAllRedundantFactsRefuse(t *testing.T) {
	tests := map[string]func(*Plan, *PreparedFacts){
		"schema": func(p *Plan, f *PreparedFacts) { p.Schema = 2 }, "status": func(p *Plan, f *PreparedFacts) { p.Status = "resolved" },
		"package": func(p *Plan, f *PreparedFacts) { p.Package = "../escape" }, "target": func(p *Plan, f *PreparedFacts) { p.Target = "1bad" },
		"input order": func(p *Plan, f *PreparedFacts) { p.Inputs = []string{"input", "BUILD"} }, "output duplicate": func(p *Plan, f *PreparedFacts) { p.Outputs = []string{"a", "a"} },
		"source collision": func(p *Plan, f *PreparedFacts) {
			p.Phases[1].Inputs = []string{"BUILD", "input", "input/child", "test"}
		},
		"output collision":        func(p *Plan, f *PreparedFacts) { p.Outputs = []string{"a", "a/child"}; p.Phases[0].Outputs = p.Outputs },
		"source output collision": func(p *Plan, f *PreparedFacts) { p.Outputs = []string{"input/child"}; p.Phases[0].Outputs = p.Outputs },
		"tool order":              func(p *Plan, f *PreparedFacts) { p.Tools = []string{"tool", "tool"} }, "tool name": func(p *Plan, f *PreparedFacts) { p.Tools = []string{"bad/name"} },
		"phase count": func(p *Plan, f *PreparedFacts) { p.Phases = p.Phases[:1] }, "phase order": func(p *Plan, f *PreparedFacts) { p.Phases[0].Name = "test" },
		"build deps": func(p *Plan, f *PreparedFacts) { p.Phases[0].DependsOn = []string{"other"} }, "build inputs": func(p *Plan, f *PreparedFacts) { p.Phases[0].Inputs = nil },
		"build outputs": func(p *Plan, f *PreparedFacts) { p.Phases[0].Outputs = nil }, "test deps": func(p *Plan, f *PreparedFacts) { p.Phases[1].DependsOn = []string{"wrong:build"} },
		"test outputs": func(p *Plan, f *PreparedFacts) { p.Phases[1].Outputs = []string{"extra"} }, "test source order": func(p *Plan, f *PreparedFacts) { p.Phases[1].Inputs = []string{"input", "BUILD", "test"} },
		"test missing build input": func(p *Plan, f *PreparedFacts) { p.Phases[1].Inputs = []string{"BUILD", "test"} }, "no tests": func(p *Plan, f *PreparedFacts) { p.Phases[1].Steps = nil },
		"kind": func(p *Plan, f *PreparedFacts) { p.Phases[0].Steps[0].Kind = "shell" }, "builtin": func(p *Plan, f *PreparedFacts) { p.Phases[0].Steps[0].Name = "exec" },
		"step name": func(p *Plan, f *PreparedFacts) { p.Phases[0].Steps[0].Name = "bad/name" }, "undeclared tool": func(p *Plan, f *PreparedFacts) { p.Phases[0].Steps[1].Name = "other" },
		"NUL argv": func(p *Plan, f *PreparedFacts) { p.Phases[0].Steps[0].Argv[0] = "\x00" }, "UTF8 argv": func(p *Plan, f *PreparedFacts) { p.Phases[0].Steps[0].Argv[0] = "\xff" },
		"build size": func(p *Plan, f *PreparedFacts) { f.FrozenBuild.Size = 1<<20 + 1 }, "build digest": func(p *Plan, f *PreparedFacts) { f.FrozenBuild.SHA256 = strings.Repeat("A", 64) },
		"source count": func(p *Plan, f *PreparedFacts) { f.SourceFiles = f.SourceFiles[:2] }, "source reference": func(p *Plan, f *PreparedFacts) { f.SourceFiles[0].Path = "extra" },
		"source size": func(p *Plan, f *PreparedFacts) { f.SourceFiles[0].Size = -1 }, "selected BUILD": func(p *Plan, f *PreparedFacts) { f.SourceFiles[0].SHA256 = placeholderSHA },
		"runner mode": func(p *Plan, f *PreparedFacts) { f.Runner.Mode = 384 }, "runner empty": func(p *Plan, f *PreparedFacts) { f.Runner.Size = 0 },
		"tool count": func(p *Plan, f *PreparedFacts) { f.Tools = nil }, "tool reference": func(p *Plan, f *PreparedFacts) { f.Tools[0].Name = "other" },
		"tool mode": func(p *Plan, f *PreparedFacts) { f.Tools[0].Mode = 4096 }, "tool size": func(p *Plan, f *PreparedFacts) { f.Tools[0].Size = maxExecutableBytes + 1 },
		"capture phase count": func(p *Plan, f *PreparedFacts) { f.Phases = f.Phases[:1] }, "capture phase name": func(p *Plan, f *PreparedFacts) { f.Phases[0].Name = "unknown" },
		"source phase count": func(p *Plan, f *PreparedFacts) { f.Phases[0].SourceInputs = nil }, "source phase path": func(p *Plan, f *PreparedFacts) { f.Phases[0].SourceInputs[0].Path = "other" },
		"source phase mode": func(p *Plan, f *PreparedFacts) { f.Phases[0].SourceInputs[0].Mode = 4096 }, "step count": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps = nil },
		"step index": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[0].Index = 1 }, "step kind": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[0].Kind = "tool" },
		"step name capture": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[0].Name = "remove" }, "step argc": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[0].Argv = nil },
		"step argv name": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[0].Argv[0] = "other" }, "step argv operand": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[0].Argv[1] = "other" },
		"cwd empty": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[0].Cwd = "" }, "cwd mismatch": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[1].Cwd = "/other" },
		"builtin action": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[0].Action = "." }, "builtin config": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[0].Configuration = &Configuration{} },
		"tool action": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[1].Action = "other" }, "tool config": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[1].Configuration = nil },
		"config hash": func(p *Plan, f *PreparedFacts) { f.Phases[0].Steps[1].Configuration.SHA256 = placeholderSHA },
	}
	for name, mutate := range tests {
		t.Run(name, func(t *testing.T) {
			p, f, _ := fixture()
			mutate(&p, &f)
			if _, err := Prepare(p, f); err == nil {
				t.Fatal("invalid fact accepted")
			} else if strings.Contains(err.Error(), "sealed config") {
				t.Fatal("payload leaked")
			}
		})
	}
}

func TestCompleteRejectsInvalidProductsAndUninitializedPrepared(t *testing.T) {
	for _, prepared := range []*Prepared{nil, {}} {
		if _, _, _, err := prepared.Complete(nil); err == nil {
			t.Fatal("uninitialized completion accepted")
		}
	}
	p, f, products := fixture()
	prepared := mustPrepare(t, p, f)
	for _, change := range []func([]ProductInput) []ProductInput{
		func(p []ProductInput) []ProductInput { return p[:1] },
		func(p []ProductInput) []ProductInput { p[0].Path = "../other"; return p },
		func(p []ProductInput) []ProductInput { p[0], p[1] = p[1], p[0]; return p },
		func(p []ProductInput) []ProductInput { p[0].Size = -1; return p },
		func(p []ProductInput) []ProductInput { p[0].Size = math.MaxInt64; return p },
		func(p []ProductInput) []ProductInput { p[0].SHA256 = "invalid"; return p },
		func(p []ProductInput) []ProductInput { p[0].Mode = -1; return p },
		func(p []ProductInput) []ProductInput { p[0].Mode = 4096; return p },
	} {
		if _, _, _, err := prepared.Complete(change(append([]ProductInput{}, products...))); err == nil {
			t.Fatal("invalid product accepted")
		}
	}
}

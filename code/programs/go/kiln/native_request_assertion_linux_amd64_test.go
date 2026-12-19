//go:build linux && amd64

package main

import (
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativeaction"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

func TestNativeRequestAssertionRetireAndConsume(t *testing.T) {
	owner := &nativeRequestAssertion{state: nativeRequestProductsSealed, expected: nativeaction.Request{Package: "p", BuildSources: []nativeaction.ExpectedSource{{Path: "x"}}}, outputPaths: []string{"o"}}
	got, err := owner.takeExpectedForAudit()
	if err != nil || got.Package != "p" || len(got.BuildSources) != 1 || owner.state != nativeRequestConsumed || owner.expected.Package != "" || owner.outputPaths != nil {
		t.Fatalf("take: %#v %v %#v", got, err, owner)
	}
	if _, err := owner.takeExpectedForAudit(); err == nil {
		t.Fatal("second take succeeded")
	}
	var nilOwner *nativeRequestAssertion
	if _, err := nilOwner.takeExpectedForAudit(); err == nil {
		t.Fatal("nil take succeeded")
	}
	owner.retire()
	if owner.state != nativeRequestRetired {
		t.Fatal("retire did not clear owner")
	}
	var nilRetire *nativeRequestAssertion
	nilRetire.retire()
}

func TestNativeRequestAssertionProductSealIsExactAndOneShot(t *testing.T) {
	owner := &nativeRequestAssertion{state: nativeRequestInputsSealed, outputPaths: []string{"out/a"}}
	test := &nativeWorkspace{creationModes: map[string]uint32{"out/a": 0o600}}
	bytes := []byte("original")
	id := nativecapture.IdentityOf(bytes)
	products := []nativeCollectedOutput{{Path: "out/a", Size: id.Size, SHA256: id.SHA256, Bytes: bytes}}
	if err := owner.sealProducts(products, test); err != nil {
		t.Fatal(err)
	}
	bytes[0] = 'X'
	got, err := owner.takeExpectedForAudit()
	if err != nil || len(got.TestProducts) != 1 || got.TestProducts[0].Identity != id || got.TestProducts[0].Mode != 0o600 {
		t.Fatalf("product metadata: %#v %v", got, err)
	}
	if err := owner.sealProducts(products, test); err == nil || owner.state != nativeRequestRetired {
		t.Fatal("repeat seal did not retire")
	}
}

func TestNativeRequestAssertionProductFailuresRetire(t *testing.T) {
	cases := []struct {
		name     string
		paths    []string
		products []nativeCollectedOutput
		modes    map[string]uint32
	}{
		{name: "missing", paths: []string{"a"}},
		{name: "extra", paths: []string{}, products: []nativeCollectedOutput{{Path: "a"}}},
		{name: "wrong path", paths: []string{"a"}, products: []nativeCollectedOutput{{Path: "b"}}},
		{name: "missing mode", paths: []string{"a"}, products: []nativeCollectedOutput{{Path: "a"}}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			owner := &nativeRequestAssertion{state: nativeRequestInputsSealed, outputPaths: tc.paths}
			err := owner.sealProducts(tc.products, &nativeWorkspace{creationModes: tc.modes})
			if err == nil || owner.state != nativeRequestRetired || owner.expected.TestProducts != nil {
				t.Fatal("invalid products were usable")
			}
		})
	}
}

func TestNativeRequestAssertionInputSealUsesFixedPlanIdentity(t *testing.T) {
	plan := NativePlan{Schema: 1, Status: "unresolved-structural", Package: "p", Target: "t", Inputs: []string{}, Outputs: []string{}, Tools: []string{}, Phases: []NativePlanPhase{{Name: "build", DependsOn: []string{}, Inputs: []string{}, Outputs: []string{}, Steps: []NativePlanStep{}}, {Name: "test", DependsOn: []string{"t:build"}, Inputs: []string{}, Outputs: []string{}, Steps: []NativePlanStep{{Kind: "builtin", Name: "mkdir", Argv: []string{"x"}}}}}}
	buildPath := "p/BUILD"
	build := []byte{}
	run := &nativePreparedRun{Plan: plan, Frozen: &frozenNativePlan{Source: &frozenNativeSource{bytes: map[string][]byte{buildPath: build}}}, Executables: nativeStagedExecutables{RunnerSize: 1, RunnerSHA256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}, Build: &nativeWorkspace{Path: "/example", creationModes: map[string]uint32{}}, Test: &nativeWorkspace{Path: "/example", creationModes: map[string]uint32{}}}
	owner, err := sealNativeRequestInputs(run)
	if err != nil {
		t.Fatal(err)
	}
	if owner.state != nativeRequestInputsSealed || owner.expected.ExpandedPlan != (nativecapture.Identity{Size: 312, SHA256: "9bf79b72c03881ba9cf28d1dd78a6dd9e8d248104b9a74bdf53bfe533b8d9eef"}) || len(owner.outputPaths) != 0 || len(owner.expected.TestSources) != 0 {
		t.Fatalf("unexpected owned assertion: %#v", owner)
	}
	if owner.expected.TestSteps[0].Argv != (nativecapture.Identity{Size: 14, SHA256: "728faf90392fd6948768352b8191c8dedb57a06ec5485e62dcb9029c375d4e0c"}) || owner.expected.TestSteps[0].Cwd != (nativecapture.Identity{Size: 8, SHA256: "99d0533064c83d0483dc07145a0aa887cb104311dac8cc2ca57843c6723a5b69"}) {
		t.Fatalf("fixed argv/cwd oracle mismatch: %#v", owner.expected.TestSteps[0])
	}
}

func nativeRequestEmptyRun() *nativePreparedRun {
	plan := NativePlan{Schema: 1, Status: "unresolved-structural", Package: "p", Target: "t", Inputs: []string{}, Outputs: []string{}, Tools: []string{}, Phases: []NativePlanPhase{{Name: "build", DependsOn: []string{}, Inputs: []string{}, Outputs: []string{}, Steps: []NativePlanStep{}}, {Name: "test", DependsOn: []string{"t:build"}, Inputs: []string{}, Outputs: []string{}, Steps: []NativePlanStep{}}}}
	plan.Phases[1].Steps = []NativePlanStep{{Kind: "builtin", Name: "mkdir", Argv: []string{"x"}}}
	return &nativePreparedRun{Plan: plan, Frozen: &frozenNativePlan{Source: &frozenNativeSource{bytes: map[string][]byte{"p/BUILD": {}}}}, Executables: nativeStagedExecutables{RunnerSize: 1, RunnerSHA256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}, Build: &nativeWorkspace{Path: "/build", creationModes: map[string]uint32{}}, Test: &nativeWorkspace{Path: "/test", creationModes: map[string]uint32{}}}
}

func TestNativeRequestAssertionInputAdmissionFailures(t *testing.T) {
	if owner, err := sealNativeRequestInputs(nativeRequestEmptyRun()); err != nil || owner == nil {
		t.Fatalf("valid empty baseline refused: %#v %v", owner, err)
	}
	cases := []struct {
		name string
		edit func(*nativePreparedRun)
	}{
		{"nil run", func(r *nativePreparedRun) {}},
		{"phase header", func(r *nativePreparedRun) { r.Plan.Phases = r.Plan.Phases[:1] }},
		{"input header", func(r *nativePreparedRun) { r.Plan.Inputs = make([]string, 4097) }},
		{"output header", func(r *nativePreparedRun) { r.Plan.Outputs = make([]string, 257) }},
		{"step header", func(r *nativePreparedRun) { r.Plan.Phases[0].Steps = make([]NativePlanStep, 257) }},
		{"runner size", func(r *nativePreparedRun) { r.Executables.RunnerSize = 0 }},
		{"runner digest", func(r *nativePreparedRun) { r.Executables.RunnerSHA256 = "A" + r.Executables.RunnerSHA256[1:] }},
		{"runner oversized", func(r *nativePreparedRun) { r.Executables.RunnerSize = 64<<20 + 1 }},
		{"relative cwd", func(r *nativePreparedRun) { r.Test.Path = "test" }},
		{"nul cwd", func(r *nativePreparedRun) { r.Test.Path = "/test\x00bad" }},
		{"bad schema", func(r *nativePreparedRun) { r.Plan.Schema = 99 }},
		{"tools are not K14", func(r *nativePreparedRun) { r.Plan.Tools = []string{"tool"} }},
		{"non builtin", func(r *nativePreparedRun) { r.Plan.Phases[0].Steps = []NativePlanStep{{Kind: "tool", Name: "x"}} }},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if tc.name == "nil run" {
				if owner, err := sealNativeRequestInputs(nil); err == nil || owner != nil {
					t.Fatal("nil run admitted")
				}
				return
			}
			run := nativeRequestEmptyRun()
			tc.edit(run)
			if owner, err := sealNativeRequestInputs(run); err == nil || owner != nil {
				t.Fatalf("invalid input admitted: %#v", owner)
			}
		})
	}
}

func TestNativeRequestAssertionOwnedSourceRefusals(t *testing.T) {
	makeRun := func() *nativePreparedRun {
		r := nativeRequestEmptyRun()
		r.Plan.Inputs = []string{"src"}
		r.Plan.Phases[0].Inputs = []string{"src"}
		r.Plan.Phases[1].Inputs = []string{"src"}
		r.Frozen.Source.bytes["p/src"] = []byte("x")
		r.Build.creationModes["src"], r.Test.creationModes["src"] = 0o400, 0o400
		return r
	}
	if owner, err := sealNativeRequestInputs(makeRun()); err != nil || owner == nil {
		t.Fatalf("valid source baseline refused: %#v %v", owner, err)
	}
	cases := []struct {
		name string
		edit func(*nativePreparedRun)
	}{
		{"frozen missing", func(r *nativePreparedRun) { r.Frozen = nil }},
		{"frozen source missing", func(r *nativePreparedRun) { r.Frozen.Source = nil }},
		{"build workspace missing", func(r *nativePreparedRun) { r.Build = nil }},
		{"test workspace missing", func(r *nativePreparedRun) { r.Test = nil }},
		{"BUILD missing", func(r *nativePreparedRun) { delete(r.Frozen.Source.bytes, "p/BUILD") }},
		{"BUILD oversized", func(r *nativePreparedRun) { r.Frozen.Source.bytes["p/BUILD"] = make([]byte, 1<<20+1) }},
		{"source missing", func(r *nativePreparedRun) { delete(r.Frozen.Source.bytes, "p/src") }},
		{"source oversized", func(r *nativePreparedRun) { r.Frozen.Source.bytes["p/src"] = make([]byte, 16<<20+1) }},
		{"build mode missing", func(r *nativePreparedRun) { delete(r.Build.creationModes, "src") }},
		{"test mode missing", func(r *nativePreparedRun) { delete(r.Test.creationModes, "src") }},
		{"build mode too large", func(r *nativePreparedRun) { r.Build.creationModes["src"] = 4096 }},
		{"test mode too large", func(r *nativePreparedRun) { r.Test.creationModes["src"] = 4096 }},
		{"cwd empty", func(r *nativePreparedRun) { r.Test.Path = "" }},
		{"cwd invalid UTF8", func(r *nativePreparedRun) { r.Test.Path = string([]byte{'/', 0xff}) }},
		{"cwd oversized", func(r *nativePreparedRun) { r.Test.Path = strings.Repeat("/", 4097) }},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			r := makeRun()
			tc.edit(r)
			if owner, err := sealNativeRequestInputs(r); err == nil || owner != nil {
				t.Fatalf("invalid source admitted: %#v", owner)
			}
		})
	}
}

func TestNativeRequestAssertionK11ToolPlanPreflightsThenFailsK14(t *testing.T) {
	run := nativeRequestEmptyRun()
	run.Plan.Tools = []string{"tool"}
	run.Plan.Phases[0].Steps = []NativePlanStep{{Kind: "tool", Name: "tool", Argv: []string{}}}
	if err := nativecapture.PreflightPlan(projectNativeCapturePlan(run.Plan)); err != nil {
		t.Fatalf("valid K11 tool plan rejected by shared preflight: %v", err)
	}
	if owner, err := sealNativeRequestInputs(run); err == nil || owner != nil {
		t.Fatal("K14 owner admitted declared tool")
	}
}

func TestNativeRequestAssertionSharedPlanBudgetRefuses(t *testing.T) {
	run := nativeRequestEmptyRun()
	steps := make([]NativePlanStep, 9)
	for i := range steps {
		steps[i] = NativePlanStep{Kind: "builtin", Name: "write", Argv: []string{"x", strings.Repeat("x", 1<<20)}}
	}
	run.Plan.Phases[0].Steps = steps
	if owner, err := sealNativeRequestInputs(run); err == nil || owner != nil {
		t.Fatal("over-budget plan was admitted")
	}
	if err := nativecapture.PreflightPlan(projectNativeCapturePlan(run.Plan)); err == nil || !strings.Contains(err.Error(), "byte_limit") {
		t.Fatalf("expected shared byte limit, got %v", err)
	}
}

func TestNativeRequestAssertionFactoryProductLifecycle(t *testing.T) {
	run := nativeRequestEmptyRun()
	run.Plan.Outputs = []string{"out/a", "out/b"}
	run.Plan.Phases[0].Outputs = []string{"out/a", "out/b"}
	owner, err := sealNativeRequestInputs(run)
	if err != nil {
		t.Fatal(err)
	}
	run.Test.creationModes["out/a"] = 0
	run.Test.creationModes["out/b"] = 4095
	a, b := []byte("a"), []byte("b")
	ia, ib := nativecapture.IdentityOf(a), nativecapture.IdentityOf(b)
	products := []nativeCollectedOutput{{Path: "out/a", Size: ia.Size, SHA256: ia.SHA256, Bytes: a}, {Path: "out/b", Size: ib.Size, SHA256: ib.SHA256, Bytes: b}}
	if err := owner.sealProducts(products, run.Test); err != nil {
		t.Fatal(err)
	}
	products[0].Path = "mutated"
	run.Test.creationModes["out/b"] = 0
	run.Plan.Outputs[0] = "changed"
	got, err := owner.takeExpectedForAudit()
	if err != nil || len(got.TestProducts) != 2 || got.TestProducts[0].Path != "out/a" || got.TestProducts[1].Mode != 4095 {
		t.Fatalf("detached products mismatch %#v %v", got, err)
	}
}

func TestNativeRequestAssertionProductPathOrderingAndEmptyBytes(t *testing.T) {
	for _, duplicate := range []bool{false, true} {
		run := nativeRequestEmptyRun()
		run.Plan.Outputs = []string{"out/a", "out/b"}
		run.Plan.Phases[0].Outputs = []string{"out/a", "out/b"}
		owner, err := sealNativeRequestInputs(run)
		if err != nil {
			t.Fatal(err)
		}
		run.Test.creationModes["out/a"], run.Test.creationModes["out/b"] = 0, 4095
		a, b := []byte{}, []byte("b")
		ia, ib := nativecapture.IdentityOf(a), nativecapture.IdentityOf(b)
		products := []nativeCollectedOutput{{Path: "out/a", Size: ia.Size, SHA256: ia.SHA256, Bytes: a}, {Path: "out/b", Size: ib.Size, SHA256: ib.SHA256, Bytes: b}}
		if duplicate {
			products[1] = products[0]
		} else {
			products[0], products[1] = products[1], products[0]
		}
		if err := owner.sealProducts(products, run.Test); err == nil || owner.state != nativeRequestRetired {
			t.Fatalf("duplicate=%v path association accepted", duplicate)
		}
	}
	run := nativeRequestEmptyRun()
	run.Plan.Outputs = []string{"out/empty"}
	run.Plan.Phases[0].Outputs = []string{"out/empty"}
	owner, err := sealNativeRequestInputs(run)
	if err != nil {
		t.Fatal(err)
	}
	run.Test.creationModes["out/empty"] = 0
	if err := owner.sealProducts([]nativeCollectedOutput{{Path: "out/empty", Size: 0, SHA256: nativecapture.IdentityOf(nil).SHA256, Bytes: []byte{}}}, run.Test); err != nil {
		t.Fatal(err)
	}
	got, err := owner.takeExpectedForAudit()
	if err != nil || len(got.TestProducts) != 1 || got.TestProducts[0].Identity.Size != 0 || got.TestProducts[0].Mode != 0 {
		t.Fatalf("empty product failed: %#v %v", got, err)
	}
	var nilOwner *nativeRequestAssertion
	if err := nilOwner.sealProducts(nil, nil); err == nil {
		t.Fatal("nil owner accepted product seal")
	}
	owner = &nativeRequestAssertion{state: nativeRequestInputsSealed}
	if err := owner.sealProducts(nil, nil); err == nil || owner.state != nativeRequestRetired {
		t.Fatal("nil test workspace accepted")
	}
}

func TestNativeRequestAssertionSourceUnionBudgetRefuses(t *testing.T) {
	run := nativeRequestEmptyRun()
	shared := make([]byte, 16<<20)
	names := make([]string, 17)
	for i := range names {
		names[i] = string(rune('a' + i))
		run.Frozen.Source.bytes["p/"+names[i]] = shared
		run.Build.creationModes[names[i]] = 0
		run.Test.creationModes[names[i]] = 0
	}
	run.Plan.Inputs = append([]string{}, names...)
	run.Plan.Phases[0].Inputs = append([]string{}, names...)
	run.Plan.Phases[1].Inputs = append([]string{}, names...)
	if owner, err := sealNativeRequestInputs(run); err == nil || owner != nil {
		t.Fatal("over-budget source union admitted")
	}
}

func TestNativeRequestAssertionNonzeroInputsAreOwned(t *testing.T) {
	run := nativeRequestEmptyRun()
	build, source := []byte("BUILD bytes"), []byte("source bytes")
	run.Plan.Inputs = []string{"BUILD", "src"}
	run.Plan.Outputs = []string{"out/a", "out/b"}
	run.Plan.Phases[0].Inputs = []string{"BUILD", "src"}
	run.Plan.Phases[0].Outputs = []string{"out/a", "out/b"}
	run.Plan.Phases[1].Inputs = []string{"BUILD", "src"}
	run.Plan.Phases[1].Outputs = []string{}
	run.Frozen.Source.bytes["p/BUILD"] = build
	run.Frozen.Source.bytes["p/src"] = source
	run.Build.creationModes["BUILD"], run.Build.creationModes["src"] = 0, 4095
	run.Test.creationModes["BUILD"], run.Test.creationModes["src"] = 0o400, 0o755
	owner, err := sealNativeRequestInputs(run)
	if err != nil {
		t.Fatal(err)
	}
	wantBuild := []nativeaction.ExpectedSource{{Path: "BUILD", Identity: nativecapture.IdentityOf(build), Mode: 0}, {Path: "src", Identity: nativecapture.IdentityOf(source), Mode: 4095}}
	wantTest := []nativeaction.ExpectedSource{{Path: "BUILD", Identity: nativecapture.IdentityOf(build), Mode: 0o400}, {Path: "src", Identity: nativecapture.IdentityOf(source), Mode: 0o755}}
	if len(owner.expected.BuildSources) != 2 || len(owner.expected.TestSources) != 2 || owner.expected.BuildSources[0] != wantBuild[0] || owner.expected.BuildSources[1] != wantBuild[1] || owner.expected.TestSources[0] != wantTest[0] || owner.expected.TestSources[1] != wantTest[1] {
		t.Fatalf("source metadata mismatch: %#v", owner.expected)
	}
	if owner.expected.FrozenBuild != nativecapture.IdentityOf(build) || len(owner.outputPaths) != 2 || owner.outputPaths[0] != "out/a" || owner.outputPaths[1] != "out/b" {
		t.Fatalf("frozen/output association mismatch: %#v", owner)
	}
	before := owner.expected.BuildSources[1].Identity
	run.Plan.Inputs[1] = "changed"
	run.Plan.Outputs[0] = "changed"
	run.Plan.Phases[1].Steps[0].Argv[0] = "changed"
	run.Build.Path = "/changed"
	run.Build.creationModes["src"] = 1
	source[0] = 'X'
	if owner.expected.BuildSources[1].Identity != before || owner.expected.BuildSources[1].Mode != 4095 || owner.outputPaths[0] != "out/a" || owner.expected.TestSteps[0].Cwd != nativecapture.IdentityOf([]byte("/test")) {
		t.Fatal("sealed metadata followed mutable caller containers")
	}
}

func TestNativeRequestAssertionProductBoundaries(t *testing.T) {
	valid := func() (*nativeRequestAssertion, []nativeCollectedOutput, *nativeWorkspace) {
		data := []byte("original")
		id := nativecapture.IdentityOf(data)
		return &nativeRequestAssertion{state: nativeRequestInputsSealed, outputPaths: []string{"out/a"}}, []nativeCollectedOutput{{Path: "out/a", Size: id.Size, SHA256: id.SHA256, Bytes: data}}, &nativeWorkspace{creationModes: map[string]uint32{"out/a": 0o600}}
	}
	cases := []struct {
		name   string
		mutate func([]nativeCollectedOutput, *nativeWorkspace)
	}{
		{"negative size", func(p []nativeCollectedOutput, _ *nativeWorkspace) { p[0].Size = -1 }},
		{"size mismatch", func(p []nativeCollectedOutput, _ *nativeWorkspace) { p[0].Size++ }},
		{"uppercase digest", func(p []nativeCollectedOutput, _ *nativeWorkspace) { p[0].SHA256 = "A" + p[0].SHA256[1:] }},
		{"invalid digest", func(p []nativeCollectedOutput, _ *nativeWorkspace) { p[0].SHA256 = "not-a-digest" }},
		{"content changed", func(p []nativeCollectedOutput, _ *nativeWorkspace) { p[0].Bytes[0] = 'X' }},
		{"mode missing", func(_ []nativeCollectedOutput, w *nativeWorkspace) { delete(w.creationModes, "out/a") }},
		{"mode oversized", func(_ []nativeCollectedOutput, w *nativeWorkspace) { w.creationModes["out/a"] = 4096 }},
		{"full path mismatch", func(p []nativeCollectedOutput, _ *nativeWorkspace) { p[0].Path = "a" }},
		{"oversized row", func(p []nativeCollectedOutput, _ *nativeWorkspace) {
			p[0].Bytes = make([]byte, 16<<20+1)
			p[0].Size = int64(len(p[0].Bytes))
		}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			owner, products, workspace := valid()
			tc.mutate(products, workspace)
			if err := owner.sealProducts(products, workspace); err == nil || owner.state != nativeRequestRetired || owner.expected.TestProducts != nil {
				t.Fatal("invalid product was retained")
			}
		})
	}
	owner, products, workspace := valid()
	if err := owner.sealProducts(products, workspace); err != nil {
		t.Fatal(err)
	}
	products[0].Bytes[0] = 'X'
	if owner.expected.TestProducts[0].Identity.SHA256 != nativecapture.IdentityOf([]byte("original")).SHA256 {
		t.Fatal("owner retained mutable payload")
	}
}

func TestNativeRequestAssertionProductAggregateLimit(t *testing.T) {
	shared := make([]byte, 16<<20)
	products := make([]nativeCollectedOutput, 5)
	modes := map[string]uint32{}
	paths := make([]string, 5)
	for i := range products {
		name := string(rune('a' + i))
		paths[i] = name
		products[i] = nativeCollectedOutput{Path: name, Size: int64(len(shared)), SHA256: nativecapture.IdentityOf(shared).SHA256, Bytes: shared}
		modes[name] = 0
	}
	owner := &nativeRequestAssertion{state: nativeRequestInputsSealed, outputPaths: paths}
	if err := owner.sealProducts(products, &nativeWorkspace{creationModes: modes}); err == nil || owner.state != nativeRequestRetired {
		t.Fatal("over-budget product set admitted")
	}
}

func TestNativeRequestAssertionEmptyProductSetSealsExplicitly(t *testing.T) {
	owner := &nativeRequestAssertion{state: nativeRequestInputsSealed, outputPaths: []string{}}
	if err := owner.sealProducts(nil, &nativeWorkspace{creationModes: map[string]uint32{}}); err != nil {
		t.Fatal(err)
	}
	if owner.state != nativeRequestProductsSealed || owner.expected.TestProducts == nil {
		t.Fatalf("empty set not explicitly sealed: %#v", owner)
	}
	if err := owner.sealProducts(nil, &nativeWorkspace{}); err == nil || owner.state != nativeRequestRetired {
		t.Fatal("repeat empty seal did not retire")
	}
}

package nativeaction

import (
	"bytes"
	"fmt"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

// Expected assertions below are stated from the known synthetic fixture inputs.
// They are never derived from Complete, the encoder output, or its snapshot.
func minimalRequest() Request {
	return Request{
		Package: "p", Target: "t",
		ExpandedPlan: nativecapture.Identity{Size: 312, SHA256: "9bf79b72c03881ba9cf28d1dd78a6dd9e8d248104b9a74bdf53bfe533b8d9eef"},
		FrozenBuild:  nativecapture.IdentityOf(nil),
		Runner:       nativecapture.IdentityOf([]byte("r")), RunnerMode: 320,
		BuildSources: []ExpectedSource{}, TestSources: []ExpectedSource{},
		BuildSteps: []ExpectedStep{},
		TestSteps: []ExpectedStep{{Index: 0, Kind: "builtin", Name: "mkdir",
			Argv: nativecapture.Identity{Size: 14, SHA256: "728faf90392fd6948768352b8191c8dedb57a06ec5485e62dcb9029c375d4e0c"},
			Cwd:  nativecapture.IdentityOf([]byte("/example"))}},
		TestProducts: []ExpectedProduct{},
	}
}

func nonemptyRequest() Request {
	r := minimalRequest()
	r.ExpandedPlan = nativecapture.Identity{Size: 348, SHA256: "6ff6b05ec4b7eace16b5bba94cd3c74702499895b1e3110c0fe94a6ccfb502de"}
	r.BuildSources = []ExpectedSource{{Path: "src", Identity: nativecapture.IdentityOf([]byte("s")), Mode: 448}}
	r.TestSources = []ExpectedSource{
		{Path: "src", Identity: nativecapture.IdentityOf([]byte("s")), Mode: 384},
		{Path: "testdata", Identity: nativecapture.IdentityOf([]byte("d")), Mode: 384},
	}
	r.TestSteps[0].Cwd = nativecapture.IdentityOf([]byte("/test"))
	r.TestProducts = []ExpectedProduct{{Path: "out", Identity: nativecapture.IdentityOf([]byte("p")), Mode: 448}}
	return r
}

func TestMakeNativeRequestReceiptNormativeBytes(t *testing.T) {
	for _, nonempty := range []bool{false, true} {
		t.Run(map[bool]string{false: "minimal", true: "nonempty"}[nonempty], func(t *testing.T) {
			prepared, products := requestMinimalFixture()
			expected, golden := minimalRequest(), requestMinimalGolden
			if nonempty {
				prepared, products = contractFixture(1, 1, 448, "/test", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 448)
				expected, golden = nonemptyRequest(), requestNonemptyGolden
			}
			got, err := MakeNativeRequestReceipt(prepared, products, expected)
			if err != nil {
				t.Fatal(err)
			}
			if !bytes.Equal(got, golden) {
				t.Fatalf("receipt differs from complete normative bytes\ngot %q\nwant %q", got, golden)
			}
		})
	}
}

func TestMakeNativeRequestReceiptRejectsNilAndUninitialized(t *testing.T) {
	for _, p := range []*nativecapture.Prepared{nil, {}} {
		if got, err := MakeNativeRequestReceipt(p, nil, minimalRequest()); err == nil || got != nil {
			t.Fatalf("got %q, %v; want nil output and error", got, err)
		}
	}
}

func TestMakeNativeRequestReceiptExpectedMismatches(t *testing.T) {
	tests := []struct {
		name   string
		change func(*Request)
	}{
		{"package", func(r *Request) { r.Package = "other" }},
		{"target", func(r *Request) { r.Target = "other" }},
		{"plan size", func(r *Request) { r.ExpandedPlan.Size++ }},
		{"plan hash", func(r *Request) { r.ExpandedPlan.SHA256 = strings.Repeat("0", 64) }},
		{"build size", func(r *Request) { r.FrozenBuild.Size++ }},
		{"build hash", func(r *Request) { r.FrozenBuild.SHA256 = strings.Repeat("0", 64) }},
		{"runner size", func(r *Request) { r.Runner.Size++ }},
		{"runner hash", func(r *Request) { r.Runner.SHA256 = strings.Repeat("0", 64) }},
		{"runner mode", func(r *Request) { r.RunnerMode = 321 }},
		{"build source path", func(r *Request) { r.BuildSources[0].Path = "other" }},
		{"build source identity", func(r *Request) { r.BuildSources[0].Identity.Size++ }},
		{"build source mode", func(r *Request) { r.BuildSources[0].Mode++ }},
		{"test source path", func(r *Request) { r.TestSources[0].Path = "other" }},
		{"test source identity", func(r *Request) { r.TestSources[0].Identity.SHA256 = strings.Repeat("0", 64) }},
		{"test source mode", func(r *Request) { r.TestSources[0].Mode++ }},
		{"step index", func(r *Request) { r.TestSteps[0].Index++ }},
		{"step kind", func(r *Request) { r.TestSteps[0].Kind = "other" }},
		{"step name", func(r *Request) { r.TestSteps[0].Name = "other" }},
		{"step argv", func(r *Request) { r.TestSteps[0].Argv.Size++ }},
		{"step cwd", func(r *Request) { r.TestSteps[0].Cwd.SHA256 = strings.Repeat("0", 64) }},
		{"product path", func(r *Request) { r.TestProducts[0].Path = "other" }},
		{"product identity", func(r *Request) { r.TestProducts[0].Identity.Size++ }},
		{"product mode", func(r *Request) { r.TestProducts[0].Mode++ }},
		{"missing source", func(r *Request) { r.TestSources = nil }},
		{"extra source", func(r *Request) { r.TestSources = append(r.TestSources, r.TestSources[0]) }},
		{"reordered source", func(r *Request) { r.TestSources[0], r.TestSources[1] = r.TestSources[1], r.TestSources[0] }},
		{"missing product", func(r *Request) { r.TestProducts = nil }},
		{"extra product", func(r *Request) { r.TestProducts = append(r.TestProducts, r.TestProducts[0]) }},
		{"missing step", func(r *Request) { r.TestSteps = nil }},
		{"extra step", func(r *Request) { r.TestSteps = append(r.TestSteps, r.TestSteps[0]) }},
		{"negative size", func(r *Request) { r.Runner.Size = -1 }},
		{"empty runner", func(r *Request) { r.Runner.Size = 0 }},
		{"large build", func(r *Request) { r.FrozenBuild.Size = 1<<20 + 1 }},
		{"large plan", func(r *Request) { r.ExpandedPlan.Size = 16<<20 + 1 }},
		{"large runner", func(r *Request) { r.Runner.Size = 64<<20 + 1 }},
		{"large source", func(r *Request) { r.TestSources[0].Identity.Size = 16<<20 + 1 }},
		{"large product", func(r *Request) { r.TestProducts[0].Identity.Size = 16<<20 + 1 }},
		{"large argv", func(r *Request) { r.TestSteps[0].Argv.Size = 16<<20 + 1 }},
		{"large cwd", func(r *Request) { r.TestSteps[0].Cwd.Size = 4097 }},
		{"large mode", func(r *Request) { r.TestProducts[0].Mode = 4096 }},
		{"large index", func(r *Request) { r.TestSteps[0].Index = 256 }},
		{"uppercase hash", func(r *Request) { r.Runner.SHA256 = strings.Repeat("A", 64) }},
		{"short hash", func(r *Request) { r.Runner.SHA256 = "a" }},
		{"invalid UTF8", func(r *Request) { r.Package = "\xff" }},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			p, products := contractFixture(1, 1, 448, "/test", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 448)
			r := nonemptyRequest()
			tc.change(&r)
			if got, err := MakeNativeRequestReceipt(p, products, r); err == nil || got != nil {
				t.Fatalf("got %q, %v; want nil output and refusal", got, err)
			}
		})
	}
}

func TestMakeNativeRequestReceiptNilEmptyAssertions(t *testing.T) {
	p, products := requestMinimalFixture()
	r := minimalRequest()
	r.BuildSources, r.TestSources, r.BuildSteps, r.TestProducts = nil, nil, nil, nil
	got, err := MakeNativeRequestReceipt(p, products, r)
	if err != nil || !bytes.Equal(got, requestMinimalGolden) {
		t.Fatalf("nil empty sets: %q, %v", got, err)
	}
}

func requestMinimalFixture() (*nativecapture.Prepared, []nativecapture.ProductInput) {
	plan := nativecapture.Plan{Schema: 1, Status: "unresolved-structural", Package: "p", Target: "t",
		Inputs: []string{}, Outputs: []string{}, Tools: []string{}, Phases: []nativecapture.PlanPhase{
			{Name: "build", DependsOn: []string{}, Inputs: []string{}, Outputs: []string{}, Steps: []nativecapture.PlanStep{}},
			{Name: "test", DependsOn: []string{"t:build"}, Inputs: []string{}, Outputs: []string{}, Steps: []nativecapture.PlanStep{{Kind: "builtin", Name: "mkdir", Argv: []string{"x"}}}},
		}}
	facts := nativecapture.PreparedFacts{FrozenBuild: nativecapture.IdentityOf(nil), SourceFiles: []nativecapture.SourceFile{}, Runner: nativecapture.Executable{Identity: nativecapture.IdentityOf([]byte("r")), Mode: 320}, Tools: []nativecapture.Tool{}, Phases: []nativecapture.PhaseCapture{
		{Name: "build", SourceInputs: []nativecapture.SourceInput{}, Steps: []nativecapture.StepCapture{}},
		{Name: "test", SourceInputs: []nativecapture.SourceInput{}, Steps: []nativecapture.StepCapture{{Index: 0, Kind: "builtin", Name: "mkdir", Argv: []string{"mkdir", "x"}, Cwd: "/example", Action: ""}}},
	}}
	prepared, err := nativecapture.Prepare(plan, facts)
	if err != nil {
		panic(err)
	}
	return prepared, nil
}

// Copied verbatim from the committed whole-byte normative vector; not recalculated.
var requestMinimalGolden = []byte("{\"schema\":\"kiln.native-request-audit.v1\",\"profile\":\"linux-amd64-static-owned-snapshot/1\",\"snapshot_sha256\":\"a0a313500ebf33590a32cd6ae1b5f3fe19db8acbafb5478644c8067ab3faafbc\",\"request\":{\"package\":\"p\",\"target\":\"t\",\"expanded_plan\":{\"size\":312,\"sha256\":\"9bf79b72c03881ba9cf28d1dd78a6dd9e8d248104b9a74bdf53bfe533b8d9eef\"},\"frozen_build\":{\"size\":0,\"sha256\":\"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\"},\"runner\":{\"size\":1,\"sha256\":\"454349e422f05297191ead13e21d3db520e5abef52055e4964b82fb213f593a1\"},\"runner_mode\":320,\"build_sources\":[],\"test_sources\":[],\"build_steps\":[],\"test_steps\":[{\"index\":0,\"kind\":\"builtin\",\"name\":\"mkdir\",\"argv\":{\"size\":14,\"sha256\":\"728faf90392fd6948768352b8191c8dedb57a06ec5485e62dcb9029c375d4e0c\"},\"cwd\":{\"size\":8,\"sha256\":\"99d0533064c83d0483dc07145a0aa887cb104311dac8cc2ca57843c6723a5b69\"}}],\"test_products\":[]},\"phases\":[{\"phase\":\"build\",\"snapshot_sha256\":\"a0a313500ebf33590a32cd6ae1b5f3fe19db8acbafb5478644c8067ab3faafbc\",\"source_inputs\":[],\"steps\":[],\"products\":[],\"action_key\":\"35c58c9369187a88b5eb15941ba911f055a821d871a47bb9fa3c3e80c5c47586\"},{\"phase\":\"test\",\"snapshot_sha256\":\"a0a313500ebf33590a32cd6ae1b5f3fe19db8acbafb5478644c8067ab3faafbc\",\"source_inputs\":[],\"steps\":[{\"index\":0,\"kind\":\"builtin\",\"name\":\"mkdir\",\"argv\":{\"size\":14,\"sha256\":\"728faf90392fd6948768352b8191c8dedb57a06ec5485e62dcb9029c375d4e0c\"},\"cwd\":{\"size\":8,\"sha256\":\"99d0533064c83d0483dc07145a0aa887cb104311dac8cc2ca57843c6723a5b69\"}}],\"products\":[],\"action_key\":\"36f5fac90a6e2dc3b5ea06151e2c95ed99ca0271198413c97eee9ef9f6a05159\"}]}\n")

// Copied verbatim from the committed whole-byte normative vector; not recalculated.
var requestNonemptyGolden = []byte("{\"schema\":\"kiln.native-request-audit.v1\",\"profile\":\"linux-amd64-static-owned-snapshot/1\",\"snapshot_sha256\":\"e2d1e844d28a74837de35baa90d9dd6571da3b39d64252163ac1ab951ea55039\",\"request\":{\"package\":\"p\",\"target\":\"t\",\"expanded_plan\":{\"size\":348,\"sha256\":\"6ff6b05ec4b7eace16b5bba94cd3c74702499895b1e3110c0fe94a6ccfb502de\"},\"frozen_build\":{\"size\":0,\"sha256\":\"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\"},\"runner\":{\"size\":1,\"sha256\":\"454349e422f05297191ead13e21d3db520e5abef52055e4964b82fb213f593a1\"},\"runner_mode\":320,\"build_sources\":[{\"path\":\"src\",\"size\":1,\"sha256\":\"043a718774c572bd8a25adbeb1bfcd5c0256ae11cecf9f9c3f925d0e52beaf89\",\"mode\":448}],\"test_sources\":[{\"path\":\"src\",\"size\":1,\"sha256\":\"043a718774c572bd8a25adbeb1bfcd5c0256ae11cecf9f9c3f925d0e52beaf89\",\"mode\":384},{\"path\":\"testdata\",\"size\":1,\"sha256\":\"18ac3e7343f016890c510e93f935261169d9e3f565436429830faf0934f4f8e4\",\"mode\":384}],\"build_steps\":[],\"test_steps\":[{\"index\":0,\"kind\":\"builtin\",\"name\":\"mkdir\",\"argv\":{\"size\":14,\"sha256\":\"728faf90392fd6948768352b8191c8dedb57a06ec5485e62dcb9029c375d4e0c\"},\"cwd\":{\"size\":5,\"sha256\":\"b306d9ff847c120dd7eb00fcebe5f118b9875b09db67ad8f0834aea7a0d8cb8c\"}}],\"test_products\":[{\"path\":\"out\",\"size\":1,\"sha256\":\"148de9c5a7a44d19e56cd9ae1a554bf67847afb0c58f6e12fa29ac7ddfca9940\",\"mode\":448}]},\"phases\":[{\"phase\":\"build\",\"snapshot_sha256\":\"e2d1e844d28a74837de35baa90d9dd6571da3b39d64252163ac1ab951ea55039\",\"source_inputs\":[{\"path\":\"src\",\"size\":1,\"sha256\":\"043a718774c572bd8a25adbeb1bfcd5c0256ae11cecf9f9c3f925d0e52beaf89\",\"mode\":448}],\"steps\":[],\"products\":[],\"action_key\":\"a8d0ed3b83a183bb7cb7bdf948b4f03f03ac6d3a51e131586f3f88dd88fbb911\"},{\"phase\":\"test\",\"snapshot_sha256\":\"e2d1e844d28a74837de35baa90d9dd6571da3b39d64252163ac1ab951ea55039\",\"source_inputs\":[{\"path\":\"src\",\"size\":1,\"sha256\":\"043a718774c572bd8a25adbeb1bfcd5c0256ae11cecf9f9c3f925d0e52beaf89\",\"mode\":384},{\"path\":\"testdata\",\"size\":1,\"sha256\":\"18ac3e7343f016890c510e93f935261169d9e3f565436429830faf0934f4f8e4\",\"mode\":384}],\"steps\":[{\"index\":0,\"kind\":\"builtin\",\"name\":\"mkdir\",\"argv\":{\"size\":14,\"sha256\":\"728faf90392fd6948768352b8191c8dedb57a06ec5485e62dcb9029c375d4e0c\"},\"cwd\":{\"size\":5,\"sha256\":\"b306d9ff847c120dd7eb00fcebe5f118b9875b09db67ad8f0834aea7a0d8cb8c\"}}],\"products\":[{\"path\":\"out\",\"size\":1,\"sha256\":\"148de9c5a7a44d19e56cd9ae1a554bf67847afb0c58f6e12fa29ac7ddfca9940\",\"mode\":448}],\"action_key\":\"185b5def3ab26a5f0a0987b1372681c72e1c3397b2973c8269e36cac8e0eef8c\"}]}\n")

// The following are private counting/aggregate controls, not public Prepared
// admission or native observation. Synthetic metadata is never made Prepared.
func TestRequestPrivateSourceUnionBounds(t *testing.T) {
	id := nativecapture.Identity{Size: 16 << 20, SHA256: strings.Repeat("a", 64)}
	rows := make([]ExpectedSource, 16)
	for i := range rows {
		rows[i] = ExpectedSource{Path: fmt.Sprintf("s%04d", i), Identity: id, Mode: 384}
	}
	if err := validateExpectedSourceUnion(rows, rows); err != nil {
		t.Fatalf("shared exact256MiB union counted twice: %v", err)
	}
	extra := ExpectedSource{Path: "z", Identity: nativecapture.IdentityOf([]byte("x")), Mode: 384}
	if validateExpectedSourceUnion(rows, []ExpectedSource{extra}) == nil {
		t.Fatal("accepted total256MiB+1")
	}
	changed := append([]ExpectedSource(nil), rows...)
	changed[0].Identity.SHA256 = strings.Repeat("b", 64)
	if validateExpectedSourceUnion(rows, changed) == nil {
		t.Fatal("accepted shared-path identity disagreement")
	}
	rows = make([]ExpectedSource, 4096)
	for i := range rows {
		rows[i] = ExpectedSource{Path: fmt.Sprintf("s%04d", i), Identity: nativecapture.IdentityOf(nil)}
	}
	if err := validateExpectedSourceUnion(rows, nil); err != nil {
		t.Fatal(err)
	}
	if validateExpectedSourceUnion(rows, []ExpectedSource{extra}) == nil {
		t.Fatal("accepted union4097")
	}
	if err := validateExpectedSourceUnion(nil, rows); err != nil {
		t.Fatal(err)
	}
}

func TestRequestPrivateOutputAndRecipeBudgets(t *testing.T) {
	p, products := requestMinimalFixture()
	s, _, _, err := p.Complete(products)
	if err != nil {
		t.Fatal(err)
	}
	// The admitted minimal vector has whole output1550 and build recipe503.
	// Enlarging a private owned metadata copy is helper-only size coverage,
	// explicitly outside public package/path admission limits.
	s.Package = strings.Repeat("p", (256<<10)-1550+1)
	if n, err := measureAudit(s); err != nil || n != 256<<10 {
		t.Fatalf("exact output budget %d/%v", n, err)
	}
	s.Package += "p"
	if _, err := measureAudit(s); err == nil {
		t.Fatal("accepted output budget+1")
	}
	s.Package = strings.Repeat("p", maxRecipeBytes-503+1)
	if n, err := measureMappedPhase(s, "build", s.Phases[0]); err != nil || n != maxRecipeBytes {
		t.Fatalf("exact recipe budget %d/%v", n, err)
	}
	s.Package += "p"
	if _, err := measureMappedPhase(s, "build", s.Phases[0]); err == nil {
		t.Fatal("accepted recipe budget+1")
	}
	s.Package = "\xff"
	if _, err := measureAudit(s); err == nil {
		t.Fatal("accepted invalid UTF8 in counting layer")
	}
}

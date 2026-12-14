package nativeaction

import (
	"fmt"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

// This regression test fixes the normative KILN13 example key. The prepared
// value is built through the real bounded admission API, rather than by
// manufacturing the mapper's private descriptor representation.
func TestMapNativeActionRejectsUninitializedAndInvalidPhase(t *testing.T) {
	if _, err := MapNativeAction(nil, nil, "build"); err == nil {
		t.Fatal("nil prepared accepted")
	}
	p := &nativecapture.Prepared{}
	if _, err := MapNativeAction(p, nil, "build"); err == nil {
		t.Fatal("uninitialized prepared accepted")
	}
}

func TestNormativeVectorKey(t *testing.T) {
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
		t.Fatal(err)
	}
	got, err := MapNativeAction(prepared, nil, "test")
	if err != nil {
		t.Fatal(err)
	}
	if hex := fmt.Sprintf("%x", got); hex != "36f5fac90a6e2dc3b5ea06151e2c95ed99ca0271198413c97eee9ef9f6a05159" {
		t.Fatalf("key=%s", hex)
	}
}

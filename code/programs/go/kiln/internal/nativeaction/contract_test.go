package nativeaction

import (
	"encoding/hex"
	"math"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

// These fixtures are synthetic typed producer assertions. They do not run a
// builtin, stage an ELF, or establish truth of any claimed file observation.
func contractFixture(shared, testOnly, buildMode int, testCwd, testArg, productDigest string, productMode int) (*nativecapture.Prepared, []nativecapture.ProductInput) {
	plan := nativecapture.Plan{
		Schema: 1, Status: "unresolved-structural", Package: "p", Target: "t",
		Inputs: []string{"src"}, Outputs: []string{"out"}, Tools: []string{},
		Phases: []nativecapture.PlanPhase{
			{Name: "build", DependsOn: []string{}, Inputs: []string{"src"}, Outputs: []string{"out"}, Steps: []nativecapture.PlanStep{}},
			{Name: "test", DependsOn: []string{"t:build"}, Inputs: []string{"src", "testdata"}, Outputs: []string{}, Steps: []nativecapture.PlanStep{
				{Kind: "builtin", Name: "mkdir", Argv: []string{testArg}},
			}},
		},
	}
	facts := nativecapture.PreparedFacts{
		FrozenBuild: nativecapture.IdentityOf(nil),
		SourceFiles: []nativecapture.SourceFile{
			{Path: "src", Identity: nativecapture.IdentityOf([]byte(strings.Repeat("s", shared)))},
			{Path: "testdata", Identity: nativecapture.IdentityOf([]byte(strings.Repeat("d", testOnly)))},
		},
		Runner: nativecapture.Executable{Identity: nativecapture.IdentityOf([]byte("r")), Mode: 320},
		Tools:  []nativecapture.Tool{},
		Phases: []nativecapture.PhaseCapture{
			{Name: "build", SourceInputs: []nativecapture.SourceInput{{Path: "src", Mode: buildMode}}, Steps: []nativecapture.StepCapture{}},
			{Name: "test", SourceInputs: []nativecapture.SourceInput{{Path: "src", Mode: 384}, {Path: "testdata", Mode: 384}}, Steps: []nativecapture.StepCapture{
				{Index: 0, Kind: "builtin", Name: "mkdir", Argv: []string{"mkdir", testArg}, Cwd: testCwd},
			}},
		},
	}
	prepared, err := nativecapture.Prepare(plan, facts)
	if err != nil {
		panic(err)
	}
	products := []nativecapture.ProductInput{{
		Path: "out", Identity: nativecapture.Identity{Size: 1, SHA256: productDigest}, Mode: productMode,
	}}
	return prepared, products
}

func contractKey(t *testing.T, p *nativecapture.Prepared, products []nativecapture.ProductInput, phase string) [32]byte {
	t.Helper()
	key, err := MapNativeAction(p, products, phase)
	if err != nil {
		t.Fatalf("MapNativeAction(%s): %v", phase, err)
	}
	return key
}

func TestContractProductRowsAffectTestOnly(t *testing.T) {
	p, products := contractFixture(1, 1, 384, "/test", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 384)
	build := contractKey(t, p, products, "build")
	test := contractKey(t, p, products, "test")

	changed := append([]nativecapture.ProductInput(nil), products...)
	changed[0].SHA256 = nativecapture.IdentityOf([]byte("q")).SHA256
	if got := contractKey(t, p, changed, "build"); got != build {
		t.Fatal("build key changed with product digest")
	}
	if got := contractKey(t, p, changed, "test"); got == test {
		t.Fatal("test key ignored product digest")
	}

	changed = append([]nativecapture.ProductInput(nil), products...)
	changed[0].Mode = 416
	if got := contractKey(t, p, changed, "build"); got != build {
		t.Fatal("build key changed with product mode")
	}
	if got := contractKey(t, p, changed, "test"); got == test {
		t.Fatal("test key ignored full product mode with unchanged Exec bit")
	}
}

func TestContractPhaseSpecificInputsAndSteps(t *testing.T) {
	base, products := contractFixture(1, 1, 384, "/test", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 384)
	build := contractKey(t, base, products, "build")
	test := contractKey(t, base, products, "test")

	shared, products := contractFixture(2, 1, 384, "/test", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 384)
	if contractKey(t, shared, products, "build") == build || contractKey(t, shared, products, "test") == test {
		t.Fatal("shared source change did not affect both phase keys")
	}
	testData, products := contractFixture(1, 2, 384, "/test", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 384)
	if contractKey(t, testData, products, "build") != build || contractKey(t, testData, products, "test") == test {
		t.Fatal("test-only source change affected the wrong phase keys")
	}
	buildMode, products := contractFixture(1, 1, 416, "/test", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 384)
	if contractKey(t, buildMode, products, "build") == build || contractKey(t, buildMode, products, "test") != test {
		t.Fatal("full build-source mode with unchanged Exec affected the wrong keys")
	}
	cwd, products := contractFixture(1, 1, 384, "/elsewhere", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 384)
	if contractKey(t, cwd, products, "build") != build || contractKey(t, cwd, products, "test") == test {
		t.Fatal("test cwd affected the wrong phase keys")
	}
	arg, products := contractFixture(1, 1, 384, "/test", "y", nativecapture.IdentityOf([]byte("p")).SHA256, 384)
	if contractKey(t, arg, products, "build") == build || contractKey(t, arg, products, "test") == test {
		t.Fatal("expanded plan argument change did not affect both keys")
	}
}

func TestContractRejectsInvalidPhaseAndProductRows(t *testing.T) {
	p, products := contractFixture(1, 1, 384, "/test", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 384)
	for _, phase := range []string{"", "compile", "fetch", "BUILD"} {
		if _, err := MapNativeAction(p, products, phase); err == nil {
			t.Fatalf("accepted phase %q", phase)
		}
	}
	negative := products[0]
	negative.Size = -1
	for _, bad := range [][]nativecapture.ProductInput{
		nil,
		{},
		{{Path: "wrong", Identity: nativecapture.IdentityOf([]byte("p")), Mode: 384}},
		{products[0], products[0]},
		{negative},
	} {
		if _, err := MapNativeAction(p, bad, "test"); err == nil {
			t.Fatalf("accepted product rows: %#v", bad)
		}
	}
}

func TestContractRejectsToolsInEitherPhase(t *testing.T) {
	for phaseIndex, phaseName := range []string{"build", "test"} {
		plan := nativecapture.Plan{
			Schema: 1, Status: "unresolved-structural", Package: "p", Target: "t",
			Inputs: []string{}, Outputs: []string{}, Tools: []string{"tool"},
			Phases: []nativecapture.PlanPhase{
				{Name: "build", DependsOn: []string{}, Inputs: []string{}, Outputs: []string{}, Steps: []nativecapture.PlanStep{}},
				{Name: "test", DependsOn: []string{"t:build"}, Inputs: []string{}, Outputs: []string{}, Steps: []nativecapture.PlanStep{
					{Kind: "builtin", Name: "mkdir", Argv: []string{"x"}},
				}},
			},
		}
		facts := nativecapture.PreparedFacts{
			FrozenBuild: nativecapture.IdentityOf(nil),
			SourceFiles: []nativecapture.SourceFile{},
			Runner:      nativecapture.Executable{Identity: nativecapture.IdentityOf([]byte("r")), Mode: 320},
			Tools:       []nativecapture.Tool{{Name: "tool", Identity: nativecapture.IdentityOf([]byte("t")), Mode: 320}},
			Phases: []nativecapture.PhaseCapture{
				{Name: "build", SourceInputs: []nativecapture.SourceInput{}, Steps: []nativecapture.StepCapture{}},
				{Name: "test", SourceInputs: []nativecapture.SourceInput{}, Steps: []nativecapture.StepCapture{
					{Index: 0, Kind: "builtin", Name: "mkdir", Argv: []string{"mkdir", "x"}, Cwd: "/"},
				}},
			},
		}
		plan.Phases[phaseIndex].Steps = []nativecapture.PlanStep{{Kind: "tool", Name: "tool", Argv: []string{}}}
		facts.Phases[phaseIndex].Steps = []nativecapture.StepCapture{{
			Index: 0, Kind: "tool", Name: "tool", Argv: []string{"tool"}, Cwd: "/",
			Action: ".", Configuration: &nativecapture.Configuration{Bytes: []byte{}, SHA256: nativecapture.IdentityOf([]byte{}).SHA256},
		}}
		prepared, err := nativecapture.Prepare(plan, facts)
		if err != nil {
			t.Fatalf("fixture for %s: %v", phaseName, err)
		}
		for _, requested := range []string{"build", "test"} {
			if _, err := MapNativeAction(prepared, nil, requested); err == nil {
				t.Fatalf("accepted tool in %s while keying %s", phaseName, requested)
			}
		}
	}
}

func TestContractWriterQuotedClosedEscapes(t *testing.T) {
	cases := []struct{ input, hex string }{
		{"\"\\", "225c225c5c22"},
		{"\b\f\n\r\t", "225c625c665c6e5c725c7422"},
		{"\x00\x1f", "225c75303030305c753030316622"},
		{"\u2028\u2029", "225c75323032385c753230323922"},
		{"<>&é", "223c3e26c3a922"},
	}
	for _, tc := range cases {
		want, err := hex.DecodeString(tc.hex)
		if err != nil {
			t.Fatal(err)
		}
		count := &writer{}
		count.quoted(tc.input)
		emitted := &writer{b: make([]byte, 0, len(want))}
		emitted.quoted(tc.input)
		if count.err != nil || emitted.err != nil || string(emitted.b) != string(want) || count.n != uint64(len(want)) {
			t.Fatalf("quoted(%q): bytes=%x count=%d errors=%v/%v; want %x", tc.input, emitted.b, count.n, count.err, emitted.err, want)
		}
	}
	w := &writer{}
	w.quoted(string([]byte{0xff}))
	if w.err == nil {
		t.Fatal("accepted invalid UTF-8")
	}
}

func TestContractWriterIntegerAndLengthGuards(t *testing.T) {
	w := &writer{b: make([]byte, 0, 3)}
	w.integer(123)
	if string(w.b) != "123" {
		t.Fatalf("integer output %q", w.b)
	}
	w = &writer{}
	w.integer(-1)
	if w.err == nil {
		t.Fatal("accepted negative integer")
	}
	n := uint64(math.MaxUint64)
	if add(&n, 1) {
		t.Fatal("accepted checked-add overflow")
	}
	w = &writer{n: math.MaxUint64}
	w.put([]byte("x"))
	if w.err == nil {
		t.Fatal("accepted writer counter overflow")
	}
	w = &writer{b: make([]byte, 0, 7)}
	w.raw("bounded")
	if w.n != uint64(len(w.b)) {
		t.Fatalf("counter %d differs from encoded length %d", w.n, len(w.b))
	}
}

// These constants were independently hand-framed from the specification, not
// generated with recipe or actionkey.Key. Nonempty rows pin Kind and Exec too.
func TestContractExecutableRowsKnownAnswers(t *testing.T) {
	p, products := contractFixture(1, 1, 448, "/test", "x", nativecapture.IdentityOf([]byte("p")).SHA256, 448)
	for phase, want := range map[string]string{
		"build": "a8d0ed3b83a183bb7cb7bdf948b4f03f03ac6d3a51e131586f3f88dd88fbb911",
		"test":  "185b5def3ab26a5f0a0987b1372681c72e1c3397b2973c8269e36cac8e0eef8c",
	} {
		got := contractKey(t, p, products, phase)
		if hex.EncodeToString(got[:]) != want {
			t.Fatalf("%s executable row key=%x; want %s", phase, got, want)
		}
	}
}

func TestContractIdentityAndStickyWriterErrors(t *testing.T) {
	for _, s := range []string{"", strings.Repeat("a", 63), strings.Repeat("A", 64), strings.Repeat("g", 64)} {
		if lowerID(s) {
			t.Fatalf("accepted malformed lowercase SHA %q", s)
		}
	}
	if !lowerID(strings.Repeat("a", 64)) {
		t.Fatal("refused valid lowercase SHA shape")
	}
	w := &writer{b: make([]byte, 0, 8)}
	w.integer(-1)
	w.raw("ignored")
	if w.err == nil || w.n != 0 || len(w.b) != 0 {
		t.Fatal("writer continued after first error")
	}
}

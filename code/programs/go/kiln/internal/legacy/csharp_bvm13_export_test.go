package legacy

import (
	"encoding/json"
	"slices"
	"sort"
	"testing"
)

// The row below mirrors the candidate's exported csharp/board-vm-protocol
// row (v173 effective publication manifest a0343eab...).  It deliberately
// enters Kiln through its public JSON parser; this fixture does not claim to
// run build-tool's -emit-kiln-graph command.
func csharpBVM13ExportFixture(t *testing.T) *Graph {
	t.Helper()
	// This is the exact nine-path static row in the v173 build-tool test.
	inputs := []string{
		".github/workflows/ci.yml",
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
		"code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj",
		"code/scripts/board_vm_csharp_sdk_selector.py",
		"code/scripts/tests/test_board_vm_csharp_sdk_selector.py",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		"code/specs/BVM13-csharp-board-vm-protocol-foundation.md",
	}
	sort.Strings(inputs)
	globs := []string{
		"code/packages/csharp/test-bootstrap/**/*.cs",
		"code/packages/csharp/test-bootstrap/**/*.cS",
		"code/packages/csharp/test-bootstrap/**/*.Cs",
		"code/packages/csharp/test-bootstrap/**/*.CS",
	}
	sort.Strings(globs)
	protocol := mkpkg("csharp/board-vm-protocol", "code/packages/csharp/board-vm-protocol", "csharp")
	windowsBuild := "BUILD_windows"
	protocol.BuildFiles["windows"] = &windowsBuild
	for _, osName := range OSes {
		protocol.Deps[osName] = []string{}
	}
	protocol.DevDeps = []string{}
	protocol.RepoInputs = inputs
	protocol.RepoInputGlobs = globs
	protocol.ExtraToolchains = []string{"python"}
	base := baseGraph()
	pkgs := append([]Package{protocol}, base.Packages...)
	data, err := json.Marshal(Graph{Schema: GraphSchema, Packages: pkgs})
	if err != nil {
		t.Fatal(err)
	}
	g, err := ParseGraph(data)
	if err != nil {
		t.Fatalf("ParseGraph(candidate C# row): %v", err)
	}
	return g
}

func csharpBVM13PlannerFixture(t *testing.T) (*fixture, *Graph) {
	t.Helper()
	f := newFixture(t)
	// Fixture-only pins mirror candidate BUILD toolchains without claiming
	// this is the final repository SDK policy. Production policy stays separate.
	f.write(ToolchainsPath, `{
  "cc": {"always": true, "pins": {"cc": "image"}, "probes": [["cc", "--version"]], "roots": {"cc": ["/nonexistent/kiln-test-bin"]}},
  "csharp": {"pins": {"dotnet": "10.0.404"}},
  "other": {"pins": {"otool": "image"}},
  "python": {"pins": {"python3": "3.13"}},
  "sh": {"always": true, "pins": {"sh": "image"}},
  "x": {"pins": {"xtool": "1.2.3"}, "probes": [["xtool", "--version"]], "roots": {"xtool": ["/opt/x/bin"]}}
}
`)
	for _, p := range []string{
		".github/workflows/ci.yml",
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
		"code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj",
		"code/scripts/board_vm_csharp_sdk_selector.py",
		"code/scripts/tests/test_board_vm_csharp_sdk_selector.py",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		"code/specs/BVM13-csharp-board-vm-protocol-foundation.md",
		"code/packages/csharp/test-bootstrap/L0/Lower.cs",
		"code/packages/csharp/test-bootstrap/L0/Mixed1.cS",
		"code/packages/csharp/test-bootstrap/L0/Mixed2.Cs",
		"code/packages/csharp/test-bootstrap/L0/Upper.CS",
		"code/packages/csharp/board-vm-protocol/BUILD",
		"code/packages/csharp/board-vm-protocol/BUILD_windows",
		"code/packages/csharp/board-vm-protocol/BoardFrame.cs",
	} {
		f.write(p, "baseline\n")
	}
	return f, csharpBVM13ExportFixture(t)
}

func csharpBVM13Key(t *testing.T, f *fixture, g *Graph) string {
	t.Helper()
	p, err := BuildPlan(g, f.opts("linux"))
	if err != nil {
		t.Fatalf("BuildPlan(C# exported row): %v", err)
	}
	return p.rec(t, "csharp/board-vm-protocol").Key
}

func TestCSharpBVM13ExportedRowParsesAndKeysDeclaredInputs(t *testing.T) {
	_, graph := csharpBVM13PlannerFixture(t)
	row, ok := func() (Package, bool) {
		for _, p := range graph.Packages {
			if p.Name == "csharp/board-vm-protocol" {
				return p, true
			}
		}
		return Package{}, false
	}()
	wantInputs := []string{
		".github/workflows/ci.yml",
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
		"code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj",
		"code/scripts/board_vm_csharp_sdk_selector.py",
		"code/scripts/tests/test_board_vm_csharp_sdk_selector.py",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		"code/specs/BVM13-csharp-board-vm-protocol-foundation.md",
	}
	wantGlobs := []string{
		"code/packages/csharp/test-bootstrap/**/*.CS",
		"code/packages/csharp/test-bootstrap/**/*.Cs",
		"code/packages/csharp/test-bootstrap/**/*.cS",
		"code/packages/csharp/test-bootstrap/**/*.cs",
	}
	if !ok || !slices.Equal(row.RepoInputs, wantInputs) || !slices.Equal(row.RepoInputGlobs, wantGlobs) ||
		!slices.Equal(row.ExtraToolchains, []string{"python"}) || row.RepoInputsUnknown {
		t.Fatalf("parsed C# row = %#v; want exact paths/globs, Python toolchain, known inputs", row)
	}

	for _, input := range append(append([]string(nil), row.RepoInputs...),
		"code/packages/csharp/test-bootstrap/L0/Lower.cs",
		"code/packages/csharp/test-bootstrap/L0/Mixed1.cS",
		"code/packages/csharp/test-bootstrap/L0/Mixed2.Cs",
		"code/packages/csharp/test-bootstrap/L0/Upper.CS",
	) {
		t.Run(input, func(t *testing.T) {
			f, g := csharpBVM13PlannerFixture(t)
			before := csharpBVM13Key(t, f, g)
			f.write(input, "changed\n")
			after := csharpBVM13Key(t, f, g)
			if before == after {
				t.Fatalf("declared external input %q did not move C# target key", input)
			}
		})
	}
}

func TestCSharpBVM13ExportedRowKeysOwnedSourceAndRejectsLookalikes(t *testing.T) {
	f, g := csharpBVM13PlannerFixture(t)
	want := csharpBVM13Key(t, f, g)
	if got := csharpBVM13Key(t, f, g); got != want {
		t.Fatalf("same source snapshot produced different keys: %s then %s", want, got)
	}
	f.write("code/packages/csharp/board-vm-protocol/BoardFrame.cs", "changed\n")
	if got := csharpBVM13Key(t, f, g); got == want {
		t.Fatal("production C# source edit did not move target key")
	}
	f.write("code/packages/csharp/board-vm-protocol/BoardFrame.cs", "baseline\n")
	if got := csharpBVM13Key(t, f, g); got != want {
		t.Fatalf("restored production source did not restore key: got %s want %s", got, want)
	}

	for _, unrelated := range []string{
		"code/packages/python/unrelated.py",
		"code/specs/BVM130-csharp-board-vm-protocol-foundation.md",
		"code/packages/csharp/test-bootstrap/L0/Lower.cs.bak",
		"code/packages/csharp/test-bootstrap/L0/Lower.csx",
	} {
		t.Run(unrelated, func(t *testing.T) {
			f, g := csharpBVM13PlannerFixture(t)
			before := csharpBVM13Key(t, f, g)
			f.write(unrelated, "unrelated\n")
			if after := csharpBVM13Key(t, f, g); after != before {
				t.Fatalf("unrelated/lookalike path %q changed key", unrelated)
			}
		})
	}

	// The exported wildcard is deliberately a conservative Kiln cache input:
	// it may include root tests/cli or SDK-generated .cs paths excluded from
	// the live compiler namespace. The build-tool selector/hash tests own that
	// exact exclusion contract; this planner test must not claim otherwise.
	f, g = csharpBVM13PlannerFixture(t)
	before := csharpBVM13Key(t, f, g)
	f.write("code/packages/csharp/test-bootstrap/tests/Excluded.cs", "conservative over-key\n")
	if after := csharpBVM13Key(t, f, g); after == before {
		t.Fatal("conservative exported .cs glob did not invalidate the Kiln key")
	}
}

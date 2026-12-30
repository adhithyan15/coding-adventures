package cigates

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/globmatch"
)

// realRegistryPath locates the checked-in registry from this package's
// directory: internal/cigates → internal → build-tool → go → programs → code.
const realRegistryPath = "../../../../../specs/data/ci-gates.json"
const neutralFixtureGlob = "../../../../../specs/fixtures/build-tool-v1/cases/ci-gate-selection-*.json"

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

// testRegistry is a two-gate stand-in with one package-only match and one
// path-only match, so each clause can be exercised in isolation.
func testRegistry() *Registry {
	return &Registry{
		SchemaVersion: 1,
		Gates: map[string]Gate{
			"alpha-job": {
				Scope:       ScopeJob,
				Description: "Fires on a package.",
				Packages:    []string{"rust/alpha", "python/alpha"},
				Paths:       []string{"code/fixtures/alpha/**"},
			},
			"beta-job": {
				Scope:       ScopeJob,
				Description: "Fires on a path.",
				Packages:    []string{"ruby/beta"},
				Paths:       []string{"code/grammars/beta/**", "code/scripts/beta.py"},
			},
		},
	}
}

func writeRegistry(t *testing.T, body string) string {
	t.Helper()
	path := filepath.Join(t.TempDir(), "ci-gates.json")
	if err := os.WriteFile(path, []byte(body), 0o644); err != nil {
		t.Fatalf("write fixture registry: %v", err)
	}
	return path
}

func assertAll(t *testing.T, got map[string]bool, want bool, context string) {
	t.Helper()
	for id, v := range got {
		if v != want {
			t.Errorf("%s: gate %q = %t, want %t", context, id, v, want)
		}
	}
}

func mustEvaluate(
	t *testing.T,
	reg *Registry,
	affected map[string]bool,
	changedFiles []string,
	force bool,
) map[string]bool {
	t.Helper()
	got, err := Evaluate(reg, affected, changedFiles, force)
	if err != nil {
		t.Fatalf("Evaluate: %v", err)
	}
	return got
}

// A prerequisite must still be scheduled by BUILD without claiming that its
// own OS suite is impacted. Default gates deliberately keep the old behavior.
func TestPackageMatchScopeSeparatesImpactFromBuildPrerequisites(t *testing.T) {
	reg := &Registry{SchemaVersion: 1, Gates: map[string]Gate{
		"impact-suite":  {Description: "Impact-scoped suite.", Packages: []string{"go/prerequisite"}, Paths: []string{"code/specs/direct.md"}, PackageMatchScope: PackageMatchImpact},
		"default-build": {Description: "Build-scoped gate.", Packages: []string{"go/prerequisite"}},
	}}
	affected := map[string]bool{"go/consumer": true, "go/prerequisite": true}
	impact := map[string]bool{"go/consumer": true}
	check := func(name string, got map[string]bool, err error, suite, defaultGate bool) {
		t.Helper()
		if err != nil || got["impact-suite"] != suite || got["default-build"] != defaultGate {
			t.Fatalf("%s: verdicts=%v error=%v, want suite=%t default=%t", name, got, err, suite, defaultGate)
		}
	}
	got, err := EvaluateWithImpact(reg, affected, impact, []string{"code/specs/docs.md"}, false)
	check("docs-only prerequisite", got, err, false, true)
	impact["go/prerequisite"] = true
	got, err = EvaluateWithImpact(reg, affected, impact, []string{"code/packages/go/prerequisite/source.go"}, false)
	check("real package impact", got, err, true, true)
	delete(impact, "go/prerequisite")
	got, err = EvaluateWithImpact(reg, affected, impact, []string{"code/specs/direct.md"}, false)
	check("direct path", got, err, true, true)
	got, err = EvaluateWithImpact(reg, affected, nil, []string{"code/specs/docs.md"}, false)
	check("unknown impact fails closed", got, err, true, true)
	got, err = EvaluateWithImpact(reg, affected, impact, []string{"code/specs/docs.md"}, true)
	check("force", got, err, true, true)
	got, err = EvaluateWithImpact(reg, affected, impact, nil, false)
	check("missing diff", got, err, true, true)
	got, err = EvaluateWithImpact(reg, affected, impact, []string{RegistryPath}, false)
	check("registry self-change", got, err, true, true)
	got, err = Evaluate(reg, affected, []string{"code/specs/docs.md"}, false)
	check("legacy evaluator keeps affected scope", got, err, true, true)
}

func TestPackageMatchScopeRegistryIsTypedAndLimitedToThreeGates(t *testing.T) {
	reg := loadRealRegistry(t)
	want := map[string]bool{"build-linux-os-suites": true, "build-windows-os-suites": true, "forme-release-platform": true}
	for id, gate := range reg.Gates {
		if got := gate.PackageMatchScope == PackageMatchImpact; got != want[id] {
			t.Errorf("gate %s impact scope=%t, want %t", id, got, want[id])
		}
	}
	for _, scope := range []string{"affected", "source", "prerequisites"} {
		bad := &Registry{SchemaVersion: 1, Gates: map[string]Gate{"bad": {Description: "Invalid scope.", Packages: []string{"go/pkg"}, PackageMatchScope: scope}}}
		if _, err := EvaluateWithImpact(bad, map[string]bool{}, map[string]bool{}, []string{}, false); err == nil {
			t.Errorf("unknown package_match_scope %q accepted", scope)
		}
	}
	bad := &Registry{SchemaVersion: 1, Gates: map[string]Gate{"bad": {Description: "No packages.", Paths: []string{"code/specs/**"}, PackageMatchScope: PackageMatchImpact}}}
	if _, err := EvaluateWithImpact(bad, map[string]bool{}, map[string]bool{}, []string{}, false); err == nil {
		t.Error("impact scope without packages accepted")
	}
}

type neutralGateCase struct {
	ID    string `json:"id"`
	Input struct {
		Options struct {
			Registry struct {
				Gates []struct {
					ID          string   `json:"id"`
					Scope       string   `json:"scope"`
					Description string   `json:"description"`
					Packages    []string `json:"packages"`
					Paths       []string `json:"paths"`
				} `json:"gates"`
			} `json:"registry"`
			AffectedPackages *[]string `json:"affected_packages"`
			ChangedFiles     *[]string `json:"changed_files"`
			Force            bool      `json:"force"`
		} `json:"options"`
	} `json:"input"`
	Expected struct {
		Outcome string `json:"outcome"`
		Result  struct {
			Gates []struct {
				ID         string `json:"id"`
				Required   bool   `json:"required"`
				OutputName string `json:"output_name"`
			} `json:"gates"`
		} `json:"result"`
		Diagnostics []struct {
			Code     string `json:"code"`
			Severity string `json:"severity"`
		} `json:"diagnostics"`
	} `json:"expected"`
}

// TestLanguageNeutralFixtures makes the production Go evaluator consume the
// same process-free oracle future build-tool lanes must implement. The fixture
// boundary intentionally supplies already validated registry data: file I/O,
// Git discovery, graph construction and Actions output remain outside Evaluate.
func TestLanguageNeutralFixtures(t *testing.T) {
	paths, err := filepath.Glob(neutralFixtureGlob)
	if err != nil {
		t.Fatalf("glob neutral fixtures: %v", err)
	}
	if len(paths) == 0 {
		t.Fatal("no language-neutral CI gate fixtures found")
	}
	sort.Strings(paths)
	for _, path := range paths {
		raw, err := os.ReadFile(path)
		if err != nil {
			t.Fatalf("read %s: %v", path, err)
		}
		var fixture neutralGateCase
		if err := json.Unmarshal(raw, &fixture); err != nil {
			t.Fatalf("decode %s: %v", path, err)
		}
		t.Run(fixture.ID, func(t *testing.T) {
			registry := &Registry{SchemaVersion: 1, Gates: map[string]Gate{}}
			for _, gate := range fixture.Input.Options.Registry.Gates {
				registry.Gates[gate.ID] = Gate{
					Scope: gate.Scope, Description: gate.Description,
					Packages: gate.Packages, Paths: gate.Paths,
				}
			}
			var affected map[string]bool
			if fixture.Input.Options.AffectedPackages != nil {
				affected = map[string]bool{}
				for _, name := range *fixture.Input.Options.AffectedPackages {
					affected[name] = true
				}
			}
			var changed []string
			if fixture.Input.Options.ChangedFiles != nil {
				changed = append([]string(nil), (*fixture.Input.Options.ChangedFiles)...)
				if len(changed) == 0 {
					changed = []string{}
				}
			}
			got, evalErr := Evaluate(registry, affected, changed, fixture.Input.Options.Force)
			if fixture.Expected.Outcome == "error" {
				if !errors.Is(evalErr, ErrMatchWorkLimitExceeded) {
					t.Fatalf("Evaluate error = %v, want %v", evalErr, ErrMatchWorkLimitExceeded)
				}
				if len(got) != 0 {
					t.Fatalf("error verdict count = %d, want 0", len(got))
				}
				if len(fixture.Expected.Diagnostics) != 1 ||
					fixture.Expected.Diagnostics[0].Code != ErrMatchWorkLimitExceeded.Error() ||
					fixture.Expected.Diagnostics[0].Severity != "error" {
					t.Fatalf("unexpected error diagnostics: %+v", fixture.Expected.Diagnostics)
				}
				return
			}
			if evalErr != nil {
				t.Fatalf("Evaluate: %v", evalErr)
			}
			if len(got) != len(fixture.Expected.Result.Gates) {
				t.Fatalf("verdict count = %d, want %d", len(got), len(fixture.Expected.Result.Gates))
			}
			for _, want := range fixture.Expected.Result.Gates {
				if got[want.ID] != want.Required {
					t.Errorf("gate %q = %t, want %t", want.ID, got[want.ID], want.Required)
				}
				if name := OutputName(want.ID); name != want.OutputName {
					t.Errorf("OutputName(%q) = %q, want %q", want.ID, name, want.OutputName)
				}
			}
		})
	}
}

func TestMatchWorkPreflightUsesUnicodeScalarsAndRunsBeforeMatching(t *testing.T) {
	patterns := make([]string, 20)
	files := make([]string, 10)
	for index := range patterns {
		patterns[index] = "*" + strings.Repeat(string(rune('a'+index)), 497) + "*"
	}
	patterns[0] = "*😀" + strings.Repeat("a", 496) + "*"
	for index := range files {
		files[index] = strings.Repeat(string(rune('0'+index)), 499)
	}
	files[0] = "🚀" + strings.Repeat("0", 498)
	reg := &Registry{SchemaVersion: 1, Gates: map[string]Gate{
		"bounded-job": {
			Description: "Boundary.",
			Packages:    []string{"rust/affected"},
			Paths:       patterns,
		},
	}}

	calls := 0
	got, err := evaluateWithMatcher(reg, map[string]bool{}, files, false, func(_, _ string) bool {
		calls++
		return false
	})
	if err != nil {
		t.Fatalf("at-limit Evaluate: %v", err)
	}
	if calls != 200 {
		t.Fatalf("matcher calls = %d, want 200", calls)
	}
	if got["bounded-job"] {
		t.Fatal("bounded-job unexpectedly required")
	}

	over := append([]string(nil), files...)
	over[len(over)-1] += "9"
	calls = 0
	got, err = evaluateWithMatcher(reg, map[string]bool{"rust/affected": true}, over, false, func(_, _ string) bool {
		calls++
		return false
	})
	if !errors.Is(err, ErrMatchWorkLimitExceeded) {
		t.Fatalf("over-limit error = %v, want %v", err, ErrMatchWorkLimitExceeded)
	}
	if len(got) != 0 || calls != 0 {
		t.Fatalf("over-limit returned %v after %d matcher calls", got, calls)
	}

	bypasses := []struct {
		name     string
		affected map[string]bool
		changed  []string
		force    bool
	}{
		{name: "force", affected: map[string]bool{}, changed: over, force: true},
		{name: "nil affected", affected: nil, changed: over},
		{name: "nil changed", affected: map[string]bool{}, changed: nil},
		{name: "machinery", affected: map[string]bool{}, changed: []string{CIWorkflowPath}},
	}
	for _, test := range bypasses {
		t.Run(test.name, func(t *testing.T) {
			calls := 0
			got, err := evaluateWithMatcher(reg, test.affected, test.changed, test.force, func(_, _ string) bool {
				calls++
				return false
			})
			if err != nil {
				t.Fatalf("Evaluate bypass: %v", err)
			}
			if !got["bounded-job"] || calls != 0 {
				t.Fatalf("bypass returned %v after %d matcher calls", got, calls)
			}
		})
	}
}

func TestLiteralSegmentBoundsAreSoundForRootGlobstarAndExactPaths(t *testing.T) {
	tests := []struct {
		pattern string
		path    string
		want    bool
	}{
		{pattern: "**/dune-workspace", path: "dune-workspace", want: true},
		{pattern: "**/dune-workspace", path: "nested/dune-workspace", want: true},
		{pattern: "code/packages/*/tool/**", path: "code/packages/rust/tool/src/lib.rs", want: true},
		{pattern: "code/packages/*/tool/**", path: "code/learning/tool/src/lib.rs", want: false},
		{pattern: "code/scripts/exact.py", path: "code/scripts/exact.py", want: true},
		{pattern: "code/scripts/exact.py", path: "code/scripts/exact.py/extra", want: false},
	}
	for _, test := range tests {
		t.Run(test.pattern+"/"+test.path, func(t *testing.T) {
			bounds := makeLiteralSegmentBounds(test.pattern)
			got := bounds.couldMatch(splitPathSegments(test.path))
			if got != test.want {
				t.Fatalf("literal bounds candidate = %t, want %t", got, test.want)
			}
			if globmatch.MatchPath(test.pattern, test.path) && !got {
				t.Fatal("literal bounds rejected a real glob match")
			}
		})
	}
}

// selectiveDiffSize returns floor(0.8 * MaxMatchWork / perFileUnits) for the
// registry's distinct patterns, using the matcher's own literal-segment cost.
func selectiveDiffSize(reg *Registry) int {
	seen := map[string]bool{}
	var perFile uint64
	for _, gate := range reg.Gates {
		for _, pattern := range gate.Paths {
			if !seen[pattern] {
				seen[pattern] = true
				perFile += makeLiteralSegmentBounds(pattern).workUnits
			}
		}
	}
	if perFile == 0 {
		return 1 << 20
	}
	return int(MaxMatchWork / 5 * 4 / perFile)
}

func TestPathShardedLanguageDiffsStaySelective(t *testing.T) {
	reg, err := Load(realRegistryPath)
	if err != nil {
		t.Fatalf("load real registry: %v", err)
	}
	tracks := []string{
		"bengali", "gujarati", "hindi", "kannada", "malayalam", "marathi",
		"marwadi", "punjabi", "sanskrit", "tamil", "telugu", "urdu",
	}
	// The large case is derived, not hard-coded. The match-work ceiling
	// (MaxMatchWork, a normative cross-language constant in ci-gate-registry.md)
	// charges every distinct pattern x changed-file pair the pattern's literal
	// prefix+suffix units, so n unrelated files cost n * perFileUnits, where
	// perFileUnits sums those units over the registry's distinct patterns (the
	// same cost model preflightPathSelection uses). We take
	// n = floor(80% of the ceiling / perFileUnits): as large as possible while
	// keeping 20% headroom for the few package files below. Past that size the
	// ceiling legitimately trips; the 10,751-path test below covers that
	// bounded-failure outcome. If the registry ever grows so much that n < 256,
	// the ceiling itself needs a spec decision.
	large := selectiveDiffSize(reg)
	if large < 256 {
		t.Fatalf("registry too large: only %d unrelated paths fit under MaxMatchWork; the ceiling needs a spec decision", large)
	}
	t.Logf("selective large case: %d paths", large)
	for _, count := range []int{256, large} {
		t.Run(fmt.Sprintf("%d-paths", count), func(t *testing.T) {
			changed := make([]string, 0, count)
			packageFiles := 8
			for index := 0; index < count-packageFiles; index++ {
				track := tracks[index%len(tracks)]
				changed = append(changed, fmt.Sprintf(
					"code/learning/human-languages/%s/curriculum-membership.d/%05d-owner.json",
					track, index,
				))
			}
			for index := 0; index < packageFiles; index++ {
				changed = append(changed, fmt.Sprintf(
					"code/packages/typescript/human-language-data/tests/owners/%02d.test.ts",
					index,
				))
			}

			calls := 0
			got, err := evaluateWithMatcher(reg, map[string]bool{}, changed, false, func(pattern, path string) bool {
				calls++
				return globmatch.MatchPath(pattern, path)
			})
			if err != nil {
				t.Fatalf("Evaluate: %v", err)
			}
			assertAll(t, got, false, "unrelated path-sharded language diff")
			if calls > 100 {
				t.Fatalf("matcher calls = %d, want at most 100 after literal-segment filtering", calls)
			}
		})
	}
}

// At 10,751 paths the registry may have outgrown the work ceiling. That is not
// a bug: the ceiling is a hard planning failure that CI answers with a visible
// run-all fallback (ci.yml, "CI_GATE_MATCH_LIMIT_EXCEEDED"). What must hold is
// that the outcome is exactly one of: selective, or the stable limit error with
// zero matcher calls. Any other error, or a limit error after matcher calls,
// is a regression.
func TestHugePathShardedDiffIsSelectiveOrBoundedFailure(t *testing.T) {
	reg, err := Load(realRegistryPath)
	if err != nil {
		t.Fatalf("load real registry: %v", err)
	}
	changed := make([]string, 0, 10_751)
	for index := 0; index < 10_751; index++ {
		changed = append(changed, fmt.Sprintf(
			"code/learning/human-languages/tamil/curriculum-membership.d/%05d-owner.json", index))
	}
	calls := 0
	got, err := evaluateWithMatcher(reg, map[string]bool{}, changed, false, func(pattern, path string) bool {
		calls++
		return globmatch.MatchPath(pattern, path)
	})
	if err != nil {
		if !errors.Is(err, ErrMatchWorkLimitExceeded) {
			t.Fatalf("Evaluate: unexpected error %v", err)
		}
		if calls != 0 || len(got) != 0 {
			t.Fatalf("limit error must precede every matcher call and return no gates; calls=%d gates=%d", calls, len(got))
		}
		return
	}
	if calls > 100 {
		t.Fatalf("matcher calls = %d, want at most 100 after literal-segment filtering", calls)
	}
}

func TestIdenticalGatePatternsShareOneBoundedMatch(t *testing.T) {
	reg := &Registry{SchemaVersion: 1, Gates: map[string]Gate{
		"alpha": {Description: "First consumer.", Paths: []string{"code/fixtures/**"}},
		"beta":  {Description: "Second consumer.", Paths: []string{"code/fixtures/**"}},
	}}
	calls := 0
	got, err := evaluateWithMatcher(
		reg,
		map[string]bool{},
		[]string{"code/fixtures/example/data.json"},
		false,
		func(pattern, path string) bool {
			calls++
			return globmatch.MatchPath(pattern, path)
		},
	)
	if err != nil {
		t.Fatalf("Evaluate: %v", err)
	}
	assertAll(t, got, true, "shared path pattern")
	if calls != 1 {
		t.Fatalf("matcher calls = %d, want 1 for one distinct pattern/file pair", calls)
	}
}

// ---------------------------------------------------------------------------
// The five "run everything" escapes
// ---------------------------------------------------------------------------

func TestForceRunsEverything(t *testing.T) {
	got := mustEvaluate(t, testRegistry(), map[string]bool{}, []string{"README.md"}, true)
	assertAll(t, got, true, "force")
}

func TestNilAffectedRunsEverything(t *testing.T) {
	// nil affected means "rebuild all" — distinct from an empty map, which
	// means "nothing changed".
	got := mustEvaluate(t, testRegistry(), nil, []string{"README.md"}, false)
	assertAll(t, got, true, "nil affected set")
}

func TestNilChangedFilesRunsEverything(t *testing.T) {
	// Change detection could not produce a file list, so we know nothing.
	got := mustEvaluate(t, testRegistry(), map[string]bool{}, nil, false)
	assertAll(t, got, true, "nil changed files")
}

func TestMainPushRunsEverythingViaForce(t *testing.T) {
	// Main merges are the safety net that makes gating pull requests safe: a
	// gate that is wrong on a PR is still caught on merge. ci.yml passes -force
	// on main, so a main push reaches Evaluate as force=true — there is no
	// separate is-main parameter, which keeps the safety net on the one code
	// path that production actually exercises.
	got := mustEvaluate(t, testRegistry(), map[string]bool{}, []string{"code/learning/x.md"}, true)
	assertAll(t, got, true, "main push (force)")
}

func TestWorkflowChangeSelfTestsEveryGate(t *testing.T) {
	got := mustEvaluate(t, testRegistry(), map[string]bool{}, []string{CIWorkflowPath}, false)
	assertAll(t, got, true, "ci.yml changed")
}

func TestRegistryChangeSelfTestsEveryGate(t *testing.T) {
	got := mustEvaluate(t, testRegistry(), map[string]bool{}, []string{RegistryPath}, false)
	assertAll(t, got, true, "registry changed")
}

// CI compiles the build tool from the pull request's own source, so a change to
// the evaluator changes what decides the verdicts. Without this, one PR could
// make Evaluate return false for everything: every gated job would skip and
// ci-gate, which treats "skipped" as passing, would still report green. The
// gate that would otherwise catch a build-tool change is itself computed by the
// modified evaluator, so that check is circular.
func TestGatingImplementationChangeSelfTestsEveryGate(t *testing.T) {
	for _, file := range []string{
		"code/programs/go/build-tool/internal/cigates/cigates.go",
		"code/programs/go/build-tool/internal/cigates/cigates_test.go",
		"code/programs/go/build-tool/internal/globmatch/globmatch.go",
		// gitdiff PRODUCES changedFiles, so it controls the path clause, the
		// affected closure, and this very sentinel check.
		"code/programs/go/build-tool/internal/gitdiff/gitdiff.go",
		"code/programs/go/build-tool/main.go",
	} {
		t.Run(file, func(t *testing.T) {
			got := mustEvaluate(t, testRegistry(), map[string]bool{}, []string{file}, false)
			assertAll(t, got, true, "gating implementation changed")
		})
	}
}

// The sentinel must not swallow the whole build tool. This pins the deliberate
// boundary: discovery and resolver feed only the PACKAGE clause, and since every
// job gate also carries a directory-glob path clause — filesystem truth — a
// corrupted dependency graph can no longer silence a gate whose files were
// actually touched. So they are not sentinels, and neither is the reporter.
func TestUnrelatedBuildToolChangeIsNotASentinel(t *testing.T) {
	for _, file := range []string{
		"code/programs/go/build-tool/internal/reporter/reporter.go",
		"code/programs/go/build-tool/internal/discovery/discovery.go",
		"code/programs/go/build-tool/internal/resolver/resolver.go",
	} {
		t.Run(file, func(t *testing.T) {
			got := mustEvaluate(t, testRegistry(), map[string]bool{}, []string{file}, false)
			assertAll(t, got, false, "unrelated build-tool change")
		})
	}
}

// ---------------------------------------------------------------------------
// The two clauses
// ---------------------------------------------------------------------------

func TestPackageIntersectionFiresOnlyThatGate(t *testing.T) {
	affected := map[string]bool{"rust/alpha": true}
	got := mustEvaluate(t, testRegistry(), affected, []string{"code/packages/rust/alpha/src/lib.rs"}, false)

	if !got["alpha-job"] {
		t.Error("alpha-job should fire: rust/alpha is in the affected closure")
	}
	if got["beta-job"] {
		t.Error("beta-job should not fire: nothing it declares was touched")
	}
}

func TestPathGlobFiresWithoutAnyAffectedPackage(t *testing.T) {
	// This is the case a package-only registry gets wrong. Files under
	// code/grammars map to ZERO packages, so the affected closure is empty and
	// only the path clause can save the gate.
	got := mustEvaluate(t, testRegistry(), map[string]bool{}, []string{"code/grammars/beta/beta.tokens"}, false)

	if !got["beta-job"] {
		t.Error("beta-job should fire from its path glob even with an empty affected closure")
	}
	if got["alpha-job"] {
		t.Error("alpha-job should not fire")
	}
}

func TestKilnReusableWorkflowSelectsOnlyKilnSandbox(t *testing.T) {
	reg := loadRealRegistry(t)
	changed := ".github/workflows/kiln-sandbox.yml"
	got := mustEvaluate(t, reg, map[string]bool{}, []string{changed}, false)
	for _, id := range SortedGateIDs(reg) {
		want := id == "kiln-sandbox"
		if got[id] != want {
			t.Errorf("gate %q selected for %s = %t, want %t", id, changed, got[id], want)
		}
	}

	nearMiss := mustEvaluate(t, reg, map[string]bool{}, []string{".github/workflows/kiln-sandbox-copy.yml"}, false)
	for id, selected := range nearMiss {
		if selected {
			t.Errorf("gate %q selected for an undeclared near-miss workflow path", id)
		}
	}
}

func TestNativeGoBuildToolResolverGateSelectsItsInputsAndNotSiblingGoPackages(t *testing.T) {
	reg := loadRealRegistry(t)
	const gateID = "go-build-tool-native-resolver"
	cases := []struct {
		name string
		path string
		want bool
	}{
		{name: "resolver implementation", path: "code/programs/go/build-tool/internal/resolver/resolver.go", want: true},
		{name: "resolver regression tests", path: "code/programs/go/build-tool/internal/resolver/test_triggers_round2_test.go", want: true},
		{name: "Go module declaration", path: "code/programs/go/build-tool/go.mod", want: true},
		{name: "Go dependency lock", path: "code/programs/go/build-tool/go.sum", want: true},
		{name: "resolver's external fixture", path: "code/specs/fixtures/build-tool-v1/cases/resolution-go-field-aware.json", want: true},
		{name: "resolver source deletion", path: "code/programs/go/build-tool/internal/resolver/removed.go", want: true},
		{name: "resolver rename destination", path: "code/programs/go/build-tool/internal/resolver/renamed.go", want: true},
		{name: "CI selector and workflow", path: ".github/workflows/ci.yml", want: true},
		{name: "gate registry", path: "code/specs/data/ci-gates.json", want: true},
		{name: "gate contract", path: "code/specs/ci-gate-registry.md", want: true},
		{name: "selector/rollup regression", path: "code/scripts/tests/test_go_build_tool_native_resolver_ci.py", want: true},
		{name: "unrelated Go library", path: "code/packages/go/lexer/go.mod", want: false},
		{name: "unrelated Go program", path: "code/programs/go/kiln/main.go", want: false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Evaluate(reg, map[string]bool{}, []string{tc.path}, false)
			if err != nil {
				t.Fatalf("Evaluate(%q): %v", tc.path, err)
			}
			if got[gateID] != tc.want {
				t.Fatalf("gate %q for %q = %t, want %t", gateID, tc.path, got[gateID], tc.want)
			}
		})
	}

	packageChange := mustEvaluate(
		t,
		reg,
		map[string]bool{"go/programs/build-tool": true},
		[]string{"README.md"},
		false,
	)
	if !packageChange[gateID] {
		t.Fatal("native resolver gate did not select its owning package")
	}

	gate := reg.Gates[gateID]
	for _, pattern := range gate.Paths {
		if pattern == "code/programs/go/**" {
			t.Fatal("native resolver gate must not expand to every Go package")
		}
	}
}

func TestSafeXRustQualificationGateSelectsFixtureAndVerifierInputsAlone(t *testing.T) {
	reg := loadRealRegistry(t)
	const gateID = "safex-rust-qualification"
	cases := []struct {
		name string
		path string
		want bool
	}{
		{name: "source token fixture only", path: "code/specs/fixtures/safex-v0/source_tokens.json", want: true},
		{name: "profile verifier only", path: "code/scripts/safex_rust_qualification.py", want: true},
		{name: "profile verifier controls only", path: "code/scripts/tests/test_safex_rust_qualification.py", want: true},
		{name: "SAFEX05 count authority only", path: "code/specs/SAFEX05-rust-language-evidence.md", want: true},
		{name: "SAFEX18 checked program contract only", path: "code/specs/SAFEX18-rust-emitted-program-validation.md", want: true},
		{name: "unrelated spec only", path: "code/specs/NN52-torch-embedding-autograd.md", want: false},
		{name: "unrelated Rust package only", path: "code/packages/rust/bitset/src/lib.rs", want: false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Evaluate(reg, map[string]bool{}, []string{tc.path}, false)
			if err != nil {
				t.Fatalf("Evaluate(%q): %v", tc.path, err)
			}
			if got[gateID] != tc.want {
				t.Fatalf("gate %q for %q = %t, want %t", gateID, tc.path, got[gateID], tc.want)
			}
		})
	}
}

func TestNativeGoBuildToolResolverGateRunsWhenChangedFilesAreUnavailable(t *testing.T) {
	reg := loadRealRegistry(t)
	got, err := Evaluate(reg, map[string]bool{}, nil, false)
	if err != nil {
		t.Fatalf("Evaluate with unavailable changed-file discovery: %v", err)
	}
	if !got["go-build-tool-native-resolver"] {
		t.Fatalf("unavailable changed-file list silently skipped native resolver: %#v", got)
	}
}

func TestExactPathMatchFires(t *testing.T) {
	got := mustEvaluate(t, testRegistry(), map[string]bool{}, []string{"code/scripts/beta.py"}, false)
	if !got["beta-job"] {
		t.Error("beta-job should fire on its exact declared path")
	}
}

// TestUnrelatedChangeSkipsEveryGate is the load-bearing negative. Without it a
// gate that never fires is indistinguishable from a gate that always passes.
func TestUnrelatedChangeSkipsEveryGate(t *testing.T) {
	affected := map[string]bool{"typescript/human-language-data": true}
	changed := []string{
		"code/learning/human-languages/hindi/lessons/ch01.md",
		"code/packages/typescript/human-language-data/src/index.ts",
	}

	got := mustEvaluate(t, testRegistry(), affected, changed, false)
	assertAll(t, got, false, "unrelated change")
}

func TestNearMissPackageNameDoesNotFire(t *testing.T) {
	// "rust/alpha-core" is not "rust/alpha". Matching must be exact, not prefix.
	affected := map[string]bool{"rust/alpha-core": true}
	got := mustEvaluate(t, testRegistry(), affected, []string{"code/packages/rust/alpha-core/src/lib.rs"}, false)
	if got["alpha-job"] {
		t.Error("alpha-job fired on rust/alpha-core; package matching must be exact")
	}
}

// ---------------------------------------------------------------------------
// Output naming
// ---------------------------------------------------------------------------

func TestOutputName(t *testing.T) {
	cases := map[string]string{
		"d18f-message-conformance": "run_d18f_message_conformance",
		"ruby-grammar-regen-check": "run_ruby_grammar_regen_check",
		"contracts-adj-stdlib":     "run_contracts_adj_stdlib",
		"already_underscored":      "run_already_underscored",
	}
	for id, want := range cases {
		if got := OutputName(id); got != want {
			t.Errorf("OutputName(%q) = %q, want %q", id, got, want)
		}
	}
}

func TestOutputNamesNeverCollideWithToolchainFlags(t *testing.T) {
	// validator.validateCIFullBuildToolchains asserts on "needs_<lang>" flags.
	// A gate output that landed in that namespace would be read as a toolchain
	// flag by the validator.
	reg := loadRealRegistry(t)
	for _, id := range SortedGateIDs(reg) {
		if strings.HasPrefix(OutputName(id), "needs_") {
			t.Errorf("gate %q produces output %q, which collides with the toolchain-flag namespace", id, OutputName(id))
		}
	}
}

// ---------------------------------------------------------------------------
// Load validation
// ---------------------------------------------------------------------------

func TestLoadRejectsFutureSchemaVersion(t *testing.T) {
	path := writeRegistry(t, `{"schema_version": 99, "gates": {"a": {"description": "d", "paths": ["x"]}}}`)
	if _, err := Load(path); err == nil || !strings.Contains(err.Error(), "newer than this build tool") {
		t.Fatalf("want future-version rejection, got %v", err)
	}
}

func TestLoadRejectsEmptyRegistry(t *testing.T) {
	path := writeRegistry(t, `{"schema_version": 1, "gates": {}}`)
	if _, err := Load(path); err == nil || !strings.Contains(err.Error(), "no gates") {
		t.Fatalf("want empty-registry rejection, got %v", err)
	}
}

func TestLoadRejectsGateThatCanNeverFire(t *testing.T) {
	// A gate with neither packages nor paths is dead code that reports "skipped"
	// forever. Silence is the failure mode we are guarding against.
	path := writeRegistry(t, `{"schema_version": 1, "gates": {"a": {"description": "d"}}}`)
	if _, err := Load(path); err == nil || !strings.Contains(err.Error(), "could never fire") {
		t.Fatalf("want never-fires rejection, got %v", err)
	}
}

func TestLoadRejectsUndescribedGate(t *testing.T) {
	path := writeRegistry(t, `{"schema_version": 1, "gates": {"a": {"paths": ["x"]}}}`)
	if _, err := Load(path); err == nil || !strings.Contains(err.Error(), "no description") {
		t.Fatalf("want missing-description rejection, got %v", err)
	}
}

func TestLoadRejectsUnknownScope(t *testing.T) {
	path := writeRegistry(t, `{"schema_version": 1, "gates": {"a": {"scope": "workflow", "description": "d", "paths": ["x"]}}}`)
	if _, err := Load(path); err == nil || !strings.Contains(err.Error(), "unknown scope") {
		t.Fatalf("want unknown-scope rejection, got %v", err)
	}
}

func TestLoadRejectsUppercaseGateID(t *testing.T) {
	path := writeRegistry(t, `{"schema_version": 1, "gates": {"Alpha": {"description": "d", "paths": ["x"]}}}`)
	if _, err := Load(path); err == nil || !strings.Contains(err.Error(), "lowercase") {
		t.Fatalf("want gate-id rejection, got %v", err)
	}
}

func TestLoadRejectsCollidingOutputNames(t *testing.T) {
	path := writeRegistry(t, `{"schema_version": 1, "gates": {"alpha-job": {"description": "d", "paths": ["x"]}, "alpha_job": {"description": "d", "paths": ["y"]}}}`)
	if _, err := Load(path); err == nil || !strings.Contains(err.Error(), "same output name") {
		t.Fatalf("want output-name collision rejection, got %v", err)
	}
}

func TestLoadRejectsInvalidPortableGlob(t *testing.T) {
	path := writeRegistry(t, `{"schema_version": 1, "gates": {"a": {"description": "d", "paths": ["[z-a]"]}}}`)
	if _, err := Load(path); err == nil || !strings.Contains(err.Error(), "invalid path glob") {
		t.Fatalf("want invalid-glob rejection, got %v", err)
	}
}

func TestRegistryValidationEnforcesNeutralSchemaBounds(t *testing.T) {
	t.Run("gate count", func(t *testing.T) {
		reg := &Registry{SchemaVersion: 1, Gates: map[string]Gate{}}
		for index := 0; index <= maxRegistryGates; index++ {
			reg.Gates[fmt.Sprintf("gate-%03d", index)] = Gate{Description: "d", Paths: []string{"x"}}
		}
		if err := validateRegistry(reg); err == nil || !strings.Contains(err.Error(), "maximum") {
			t.Fatalf("want gate-count rejection, got %v", err)
		}
	})

	t.Run("path count", func(t *testing.T) {
		paths := make([]string, maxGateEntries+1)
		for index := range paths {
			paths[index] = fmt.Sprintf("path-%04d", index)
		}
		reg := &Registry{SchemaVersion: 1, Gates: map[string]Gate{
			"bounded": {Description: "d", Paths: paths},
		}}
		if err := validateRegistry(reg); err == nil || !strings.Contains(err.Error(), "entry") {
			t.Fatalf("want path-count rejection, got %v", err)
		}
	})

	t.Run("unique paths", func(t *testing.T) {
		reg := &Registry{SchemaVersion: 1, Gates: map[string]Gate{
			"bounded": {Description: "d", Paths: []string{"x", "x"}},
		}}
		if err := validateRegistry(reg); err == nil || !strings.Contains(err.Error(), "repeats path glob") {
			t.Fatalf("want duplicate-path rejection, got %v", err)
		}
	})

	t.Run("glob length", func(t *testing.T) {
		reg := &Registry{SchemaVersion: 1, Gates: map[string]Gate{
			"bounded": {Description: "d", Paths: []string{strings.Repeat("x", maxGlobRunes+1)}},
		}}
		if err := validateRegistry(reg); err == nil || !strings.Contains(err.Error(), "invalid path glob") {
			t.Fatalf("want glob-length rejection, got %v", err)
		}
	})
}

func TestPortableGlobRejectsEveryNeutralWindowsReservedBasename(t *testing.T) {
	reserved := []string{
		"CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$",
		"COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
		"LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
		"COM¹", "COM²", "COM³", "LPT¹", "LPT²", "LPT³",
	}
	for _, basename := range reserved {
		t.Run(basename, func(t *testing.T) {
			if err := validatePortableGlob("safe/" + strings.ToLower(basename) + ".json"); err == nil ||
				!strings.Contains(err.Error(), "Windows reserved basename") {
				t.Fatalf("validatePortableGlob(%q) = %v, want reserved-basename rejection", basename, err)
			}
		})
	}
}

func TestPortableGlobRejectsEveryNeutralAmbiguousClassForm(t *testing.T) {
	for _, pattern := range []string{"[z-a]", "[a--b]", "[a&&b]", "[a~~b]", "[a||b]"} {
		t.Run(pattern, func(t *testing.T) {
			if err := validatePortableGlob(pattern); err == nil {
				t.Fatalf("validatePortableGlob(%q) = %v, want class rejection", pattern, err)
			}
		})
	}
}

func TestInvalidGlobPrecedesRunAllBypassesAndMatchCeiling(t *testing.T) {
	paths := []string{"[z-a]"}
	for index := 0; index < 20; index++ {
		paths = append(paths, strings.Repeat(string(rune('a'+index)), 499))
	}
	files := make([]string, 10)
	for index := range files {
		files[index] = strings.Repeat(string(rune('0'+index)), 500)
	}
	reg := &Registry{SchemaVersion: 1, Gates: map[string]Gate{
		"bounded": {Description: "d", Paths: paths},
	}}
	tests := []struct {
		name     string
		affected map[string]bool
		changed  []string
		force    bool
	}{
		{name: "force", affected: map[string]bool{}, changed: files, force: true},
		{name: "nil affected", affected: nil, changed: files},
		{name: "nil changed", affected: map[string]bool{}, changed: nil},
		{name: "machinery", affected: map[string]bool{}, changed: []string{CIWorkflowPath}},
		{name: "over limit", affected: map[string]bool{}, changed: files},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			got, err := Evaluate(reg, test.affected, test.changed, test.force)
			if err == nil || errors.Is(err, ErrMatchWorkLimitExceeded) || !strings.Contains(err.Error(), "invalid path glob") {
				t.Fatalf("Evaluate error = %v, want invalid-glob precedence", err)
			}
			if got != nil {
				t.Fatalf("Evaluate returned partial verdicts: %v", got)
			}
		})
	}
}

func TestLoadDefaultsScopeToJob(t *testing.T) {
	path := writeRegistry(t, `{"schema_version": 1, "gates": {"a": {"description": "d", "paths": ["x"]}}}`)
	reg, err := Load(path)
	if err != nil {
		t.Fatalf("Load: %v", err)
	}
	if got := reg.Gates["a"].EffectiveScope(); got != ScopeJob {
		t.Errorf("EffectiveScope() = %q, want %q", got, ScopeJob)
	}
}

func TestSortedGateIDsIsStable(t *testing.T) {
	ids := SortedGateIDs(testRegistry())
	if !sort.StringsAreSorted(ids) {
		t.Errorf("SortedGateIDs returned unsorted ids: %v", ids)
	}
}

// ---------------------------------------------------------------------------
// The real registry, against real-shaped changes
// ---------------------------------------------------------------------------

func loadRealRegistry(t *testing.T) *Registry {
	t.Helper()
	reg, err := Load(realRegistryPath)
	if err != nil {
		t.Fatalf("load checked-in registry: %v", err)
	}
	return reg
}

func jobGates(reg *Registry) []string {
	var ids []string
	for _, id := range SortedGateIDs(reg) {
		if reg.Gates[id].EffectiveScope() == ScopeJob {
			ids = append(ids, id)
		}
	}
	return ids
}

// Native optional build-tool lanes must stay independent from the neutral
// corpus selector. A change to one port runs only that port; shared corpus
// inputs run the neutral validator without waking every optional adapter.
func TestBuildToolPortConformanceSelectorsStayIndependent(t *testing.T) {
	reg := loadRealRegistry(t)
	const neutral = "contracts-build-tool-conformance"
	ports := []string{
		"contracts-build-tool-java-conformance",
		"contracts-build-tool-kotlin-conformance",
		"contracts-build-tool-dart-conformance",
	}

	assertSelection := func(name string, affected map[string]bool, changed []string, wantNeutral bool, wantPorts ...string) {
		t.Helper()
		got := mustEvaluate(t, reg, affected, changed, false)
		if got[neutral] != wantNeutral {
			t.Errorf("%s: neutral conformance = %t, want %t", name, got[neutral], wantNeutral)
		}
		want := map[string]bool{}
		for _, id := range wantPorts {
			want[id] = true
		}
		for _, id := range ports {
			if got[id] != want[id] {
				t.Errorf("%s: %s = %t, want %t", name, id, got[id], want[id])
			}
		}
	}

	assertSelection("unrelated change", map[string]bool{"python/unrelated": true}, []string{"code/packages/python/unrelated/x.py"}, false)
	assertSelection("Java package", map[string]bool{"java/programs/build-tool": true}, []string{"code/programs/java/build-tool/src/Main.java"}, false, ports[0])
	assertSelection("Kotlin package", map[string]bool{"kotlin/programs/build-tool": true}, []string{"code/programs/kotlin/build-tool/src/Main.kt"}, false, ports[1])
	assertSelection("Dart package", map[string]bool{"dart/programs/build-tool": true}, []string{"code/programs/dart/build-tool/lib/build_tool.dart"}, false, ports[2])
	assertSelection("Go remains the primary builder", map[string]bool{"go/programs/build-tool": true}, []string{"code/programs/go/build-tool/internal/plan/plan.go"}, true)
	assertSelection("shared fixture", map[string]bool{}, []string{"code/specs/fixtures/build-tool-v1/cases/graph-empty.json"}, true)
	assertSelection("shared runner", map[string]bool{}, []string{"code/scripts/build_tool_conformance.py"}, true)
	assertSelection("near path", map[string]bool{}, []string{"code/programs/java/build-tooling/src/Main.java"}, false)
}

// TestHumanLanguagesChangeSkipsEveryJobGate is the case that motivated this
// package: a curriculum pull request should not run a Ruby grammar regeneration
// or six-language crypto conformance.
func TestHumanLanguagesChangeSkipsEveryJobGate(t *testing.T) {
	reg := loadRealRegistry(t)
	affected := map[string]bool{
		"typescript/human-language-data":      true,
		"typescript/programs/language-ladder": true,
	}
	changed := []string{
		"code/learning/human-languages/hindi/lessons/ch22.md",
		"code/learning/human-languages/BACKLOG.d/hindi.md",
		"code/packages/typescript/human-language-data/src/hindi.ts",
		"code/packages/typescript/human-language-data/CHANGELOG.d/0042.md",
	}

	got := mustEvaluate(t, reg, affected, changed, false)
	for _, id := range jobGates(reg) {
		if got[id] {
			t.Errorf("gate %q fired on a human-languages change; it should skip", id)
		}
	}
}

func TestGrammarSourceChangeFiresRubyGrammarGate(t *testing.T) {
	reg := loadRealRegistry(t)
	// A .grammar edit maps to no package at all, so only the path clause can
	// fire this gate. That is the whole point of having one.
	got := mustEvaluate(t, reg, map[string]bool{}, []string{"code/grammars/lattice/lattice.grammar"}, false)

	if !got["ruby-grammar-regen-check"] {
		t.Error("ruby-grammar-regen-check must fire on a code/grammars change")
	}
	if got["d18f-message-conformance"] {
		t.Error("d18f-message-conformance should not fire on a grammar change")
	}
}

// MacroOct and Nib are the first Rust grammars reconciled for byte-for-byte
// regeneration. Their sources are outside packages, so path clauses are
// essential; the generator packages must also fire the shared gate.
func TestRustGrammarGateCoversSourcesArtifactsAndGenerator(t *testing.T) {
	reg := loadRealRegistry(t)
	cases := []struct {
		name     string
		affected map[string]bool
		changed  []string
		want     bool
	}{
		{"token source", map[string]bool{}, []string{"code/grammars/macrooct/macrooct.tokens"}, true},
		{"compiled artifact", map[string]bool{}, []string{"code/packages/rust/macrooct-lexer/src/_grammar.rs"}, true},
		{"lexer package", map[string]bool{"rust/macrooct-lexer": true}, nil, true},
		{"Nib token source", map[string]bool{}, []string{"code/grammars/nib/nib.tokens"}, true},
		{"Nib parser source", map[string]bool{}, []string{"code/grammars/nib/nib.grammar"}, true},
		{"Nib lexer artifact", map[string]bool{}, []string{"code/packages/rust/nib-lexer/src/_grammar.rs"}, true},
		{"Nib parser artifact", map[string]bool{}, []string{"code/packages/rust/nib-parser/src/_grammar.rs"}, true},
		{"Nib lexer package", map[string]bool{"rust/nib-lexer": true}, nil, true},
		{"Nib parser package", map[string]bool{"rust/nib-parser": true}, nil, true},
		{"generator library", map[string]bool{"rust/grammar-tools": true}, nil, true},
		{"generator CLI", map[string]bool{"rust/programs/grammar-tools": true}, nil, true},
		{"unrelated grammar", map[string]bool{}, []string{"code/grammars/other/other.tokens"}, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got := mustEvaluate(t, reg, tc.affected, tc.changed, false)
			if got["rust-grammar-regen-check"] != tc.want {
				t.Errorf("Rust grammar gate = %v, want %v", got["rust-grammar-regen-check"], tc.want)
			}
		})
	}
}

// The Swift lexers/parsers embed grammars as generated _Grammar.swift files.
// swift/grammar-tools's BUILD checks them, but a grammar-only edit maps to no
// package and so never scheduled that BUILD on its pull request. Only the path
// clauses can fire this gate for a source edit; the generated files, the
// generator and the covered packages must fire it too.
func TestSwiftGrammarGateCoversSourcesArtifactsAndGenerator(t *testing.T) {
	reg := loadRealRegistry(t)
	cases := []struct {
		name     string
		affected map[string]bool
		changed  []string
		want     bool
	}{
		{"ecmascript token source", map[string]bool{}, []string{"code/grammars/ecmascript/es5.tokens"}, true},
		{"toml token source", map[string]bool{}, []string{"code/grammars/toml/toml.tokens"}, true},
		{"algol parser source", map[string]bool{}, []string{"code/grammars/algol/algol60.grammar"}, true},
		{"generator", map[string]bool{}, []string{"code/packages/swift/grammar-tools/regen-embedded-grammars.sh"}, true},
		{"generator package", map[string]bool{"swift/grammar-tools": true}, nil, true},
		{"generated lexer package", map[string]bool{"swift/ecmascript-es3-lexer": true}, nil, true},
		{"generated parser package", map[string]bool{"swift/algol-parser": true}, nil, true},
		{"grammar the Swift lanes do not embed", map[string]bool{}, []string{"code/grammars/lattice/lattice.grammar"}, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got := mustEvaluate(t, reg, tc.affected, tc.changed, false)
			if got["swift-grammar-regen-check"] != tc.want {
				t.Errorf("Swift grammar gate = %v, want %v", got["swift-grammar-regen-check"], tc.want)
			}
		})
	}
}

func TestD18FManifestChangeFiresOnlyD18F(t *testing.T) {
	reg := loadRealRegistry(t)
	got := mustEvaluate(t, reg, map[string]bool{}, []string{"code/fixtures/chief-of-staff-message/v1/manifest.json"}, false)

	if !got["d18f-message-conformance"] {
		t.Error("d18f-message-conformance must fire on its own manifest")
	}
	// D18F and D18Q declare the SAME six packages; only the fixture path tells
	// them apart. If this ever regresses, both will fire on every crypto change.
	if got["d18q-channel-key-grant-conformance"] {
		t.Error("d18q fired on the D18F manifest; the fixture path is their only discriminator")
	}
	if got["ruby-grammar-regen-check"] {
		t.Error("ruby-grammar-regen-check should not fire on a D18F manifest change")
	}
}

func TestCryptoPackageChangeFiresBothCryptoManifestGates(t *testing.T) {
	reg := loadRealRegistry(t)
	// Both D18F and D18Q run against chief-of-staff-channel-crypto, so a source
	// change in it must fire both. (In a real run the affected closure would
	// also pull in channel-endpoints and channel-store as dependents, firing
	// D18P and D18T too; this test pins the direct-match half.)
	affected := map[string]bool{"rust/chief-of-staff-channel-crypto": true}
	changed := []string{"code/packages/rust/chief-of-staff-channel-crypto/src/message.rs"}

	got := mustEvaluate(t, reg, affected, changed, false)
	for _, id := range []string{"d18f-message-conformance", "d18q-channel-key-grant-conformance"} {
		if !got[id] {
			t.Errorf("gate %q must fire on a chief-of-staff-channel-crypto change", id)
		}
	}
	if got["unicode17-swift-conformance"] {
		t.Error("unicode17-swift-conformance should not fire on a crypto change")
	}
}

func TestUnicodeGeneratorChangeFiresAllSixUnicodeGates(t *testing.T) {
	reg := loadRealRegistry(t)
	// generate_tracked_artifact_unicode17.py renders and --checks EVERY language
	// target regardless of --self-check-runtime, so all five jobs share one
	// condition. Gating them differently would be wrong.
	got := mustEvaluate(t, reg, map[string]bool{}, []string{"code/scripts/generate_tracked_artifact_unicode17.py"}, false)

	for _, lang := range []string{"elixir", "lua", "perl", "haskell", "swift", "dart"} {
		id := "unicode17-" + lang + "-conformance"
		if !got[id] {
			t.Errorf("gate %q must fire when the Unicode 17 generator changes", id)
		}
	}
}

// The Windows build leg runs only on pull requests -- main builds from ubuntu
// shards -- so trimming it has no main-merge safety net. It carries suites
// gated on runner.os alone, with no toolchain flag, and this gate is what keeps
// the leg from disappearing on the very change that touches the code it covers.
// (macOS has no pull-request leg at all: its suites run in the daily cross-OS
// build, so no gate may summon one -- see TestNoGateSummonsAMacOSLeg.)
func TestContainmentChangeKeepsWindowsLeg(t *testing.T) {
	reg := loadRealRegistry(t)
	got := mustEvaluate(t, reg, map[string]bool{}, []string{"code/scripts/adj_stdlib_provenance.py"}, false)

	if !got["build-windows-os-suites"] {
		t.Error("gate build-windows-os-suites must fire when ADJ containment code changes")
	}
}

func TestMSVCBootstrapChangeKeepsWindowsLeg(t *testing.T) {
	reg := loadRealRegistry(t)
	got := mustEvaluate(t, reg, map[string]bool{}, []string{"code/scripts/setup_msvc_dev_cmd.py"}, false)

	if !got["build-windows-os-suites"] {
		t.Error("build-windows-os-suites must fire when the MSVC bootstrap changes")
	}
}

// Windows pull-request legs skip the generic package build unless a gate or a
// native toolchain flag fires, so a BUILD_windows fix used to be provable only
// by the next daily cross-OS build. A changed Windows recipe must schedule the
// Windows build of the packages it affects, and an ordinary BUILD (Unix) change
// must not, or every pull request would pay for a Windows leg.
func TestWindowsRecipeChangeSchedulesWindowsBuild(t *testing.T) {
	reg := loadRealRegistry(t)
	tests := []struct {
		name  string
		files []string
		want  bool
	}{
		{"package recipe", []string{"code/packages/haskell/sha1/BUILD_windows"}, true},
		{"program recipe", []string{"code/programs/rust/build-tool/BUILD_windows"}, true},
		{"nested package recipe", []string{"code/packages/typescript/forme/sandbox/BUILD_windows"}, true},
		{"unix recipe only", []string{"code/packages/haskell/sha1/BUILD"}, false},
		{"mac and linux recipe only", []string{"code/packages/rust/tcp-reactor/BUILD_mac_and_linux"}, false},
		{"source file only", []string{"code/packages/haskell/sha1/src/Sha1.hs"}, false},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			got := mustEvaluate(t, reg, map[string]bool{}, tc.files, false)
			if got["build-windows-recipes"] != tc.want {
				t.Errorf("build-windows-recipes = %v, want %v for %v", got["build-windows-recipes"], tc.want, tc.files)
			}
		})
	}
}

// A Windows job can be green while its general Rust test step is skipped.
// Exercise the checked-in gate, rather than a stand-in registry, so Closure's
// native ACL tests remain selected after compiler or dependency changes.
func TestClosureCompilerChangeRunsNativeWindowsTests(t *testing.T) {
	reg := loadRealRegistry(t)
	tests := []struct {
		name     string
		affected map[string]bool
		changed  []string
		want     bool
	}{
		{
			name:     "affected compiler including dependency closure",
			affected: map[string]bool{"rust/programs/closurec": true},
			changed:  []string{},
			want:     true,
		},
		{
			name:     "native acceptance specification",
			affected: map[string]bool{},
			changed:  []string{"code/specs/CV02-checked-bounded-provenance-graphs.md"},
			want:     true,
		},
		{
			name:     "unrelated Rust package",
			affected: map[string]bool{"rust/logic-gates": true},
			changed:  []string{"code/packages/rust/logic-gates/src/lib.rs"},
			want:     false,
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got := mustEvaluate(t, reg, tt.affected, tt.changed, false)
			if got["build-windows-os-suites"] != tt.want {
				t.Errorf("native Windows compiler test gate = %t, want %t", got["build-windows-os-suites"], tt.want)
			}
		})
	}
}

func TestCapabilitySchemaChangeFiresCapabilityCageGate(t *testing.T) {
	reg := loadRealRegistry(t)
	// test_capability_taxonomy.py validates all three capability schemas; it is
	// what proves the capability model is closed. code/specs maps to no package,
	// so only the path clause can see a schema being widened.
	for _, schema := range []string{
		"code/specs/schemas/capability_taxonomy.schema.json",
		"code/specs/schemas/required_capabilities.schema.json",
		"code/specs/schemas/agent_manifest.schema.json",
	} {
		t.Run(schema, func(t *testing.T) {
			got := mustEvaluate(t, reg, map[string]bool{}, []string{schema}, false)
			if !got["contracts-capability-cage"] {
				t.Errorf("contracts-capability-cage must fire when %s changes", schema)
			}
		})
	}
}

func TestOCamlBuildToolChangeFiresBuildToolConformanceGate(t *testing.T) {
	reg := loadRealRegistry(t)
	tests := []struct {
		name     string
		affected map[string]bool
		changed  []string
	}{
		{
			name:     "package clause",
			affected: map[string]bool{"ocaml/programs/build-tool": true},
		},
		{
			name:    "path clause",
			changed: []string{"code/programs/ocaml/build-tool/src/coding_adventures_build_tool.ml"},
		},
	}

	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			got := mustEvaluate(t, reg, test.affected, test.changed, false)
			if !got["contracts-build-tool-conformance"] {
				t.Fatal("OCaml build-tool change must require build-tool conformance")
			}
		})
	}
}

// The package clause depends on the BUILD dependency graph being complete, and
// this repo has documented cases of missing deps= edges leaving dependents dark.
// A directory glob is filesystem truth and cannot be defeated that way.
func TestCryptoSourceChangeFiresWithoutAnyGraphEdge(t *testing.T) {
	reg := loadRealRegistry(t)
	got := mustEvaluate(t,
		reg,
		map[string]bool{}, // empty closure: pretend every graph edge is missing
		[]string{"code/packages/elixir/chief-of-staff-channel-crypto/lib/crypto.ex"},
		false,
	)
	for _, id := range []string{"d18f-message-conformance", "d18q-channel-key-grant-conformance"} {
		if !got[id] {
			t.Errorf("gate %q must fire from its path clause even with an empty affected closure", id)
		}
	}
}

// A blog or products post maps to no build-tool package, and the full
// build-tool conformance job is far too heavy to run per post. The registry
// coverage gate must still fire for content-only diffs (add, remove, rename),
// otherwise an unregistered file merges green and breaks every later PR that
// does select the conformance job.
func TestContentOnlyDiffFiresSourceRegistryGateButNotFullConformance(t *testing.T) {
	reg := loadRealRegistry(t)
	for _, changed := range [][]string{
		{
			"code/sites/blog/data/2026-12-09-hamurabi-on-a-pdp-8.md",
			"code/sites/blog/data/.2026-12-09-hamurabi-on-a-pdp-8.md.id.json",
		},
		{"code/sites/blog/data/2026-12-09-renamed.md"},
		{"code/sites/products/data/example.product", "code/sites/products/data/.example.product.id.json"},
		{"code/sites/products/data/pages/example.page"},
		{"code/sites/landing-page/data/index.landing"},
	} {
		got := mustEvaluate(t, reg, map[string]bool{}, changed, false)
		if !got["contracts-build-tool-source-registry"] {
			t.Errorf("%v must select the source-input registry gate", changed)
		}
		if got["contracts-build-tool-conformance"] {
			t.Errorf("%v must not select the full build-tool conformance job", changed)
		}
	}
}

func TestSourceRegistryGateFailsOpenWhenDiffUnavailable(t *testing.T) {
	reg := loadRealRegistry(t)
	got := mustEvaluate(t, reg, nil, nil, true)
	if !got["contracts-build-tool-source-registry"] {
		t.Fatal("force/unknown-diff mode must select the source-input registry gate")
	}
}

func TestADJStdlibDirectInputsFireWithoutAnyAffectedPackage(t *testing.T) {
	reg := loadRealRegistry(t)
	// These files are read directly by the ADJ report/manifest/provenance
	// commands or by Cargo itself. They can map to no build-tool package, so
	// the path clause must select the gate even when the affected closure is
	// empty.
	for _, path := range []string{
		"code/specs/data/adj-stdlib-provenance/cas/objects/sha256/example.json",
		"code/specs/data/adj-stdlib-coverage/manifest.json",
		"code/packages/rust/Cargo.toml",
		"code/packages/rust/Cargo.lock",
		".cargo/config.toml",
	} {
		t.Run(path, func(t *testing.T) {
			got := mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)
			if !got["contracts-adj-stdlib"] {
				t.Errorf("contracts-adj-stdlib must fire for direct input %s with an empty affected closure", path)
			}
		})
	}
}

func TestADJStdlibContiguityScreenFiresGate(t *testing.T) {
	reg := loadRealRegistry(t)
	for _, path := range []string{
		"code/scripts/adj_stdlib_contiguity_screen.py",
		"code/scripts/tests/test_adj_stdlib_contiguity_screen.py",
	} {
		t.Run(path, func(t *testing.T) {
			got := mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)
			if !got["contracts-adj-stdlib"] {
				t.Errorf("contracts-adj-stdlib must fire for %s", path)
			}
		})
	}
}

func TestADJStdlibNearMissDoesNotFire(t *testing.T) {
	reg := loadRealRegistry(t)
	got := mustEvaluate(t, reg, map[string]bool{}, []string{
		"code/specs/data/adj-stdlib-provenance-notes/README.md",
	}, false)
	if got["contracts-adj-stdlib"] {
		t.Fatal("ADJ stdlib gate fired for a sibling path outside its declared inputs")
	}
}

func TestADJStdlibTestSelectionUsesDirectInputs(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "contracts-adj-stdlib"
	for _, path := range []string{
		"code/scripts/tests/test_adj_stdlib_report.py",
		"code/scripts/tests/test_adj_stdlib_manifest.py",
		"code/scripts/tests/test_adj_stdlib_provenance.py",
		"code/scripts/tests/test_adj_stdlib_contiguity_screen.py",
		"code/scripts/adj_stdlib_report.py",
		"code/scripts/adj_stdlib_manifest.py",
		"code/scripts/adj_stdlib_provenance.py",
		"code/scripts/adj_stdlib_contiguity_screen.py",
		"code/specs/data/adj-facts-stdlib/example.json",
		"code/specs/data/adj-formula-stdlib/example.json",
		"code/specs/data/adj-stdlib-coverage/manifest.json",
		"code/specs/data/adj-stdlib-provenance/cas/index.json",
		"code/specs/data/mycin-2026/example.json",
	} {
		t.Run(path, func(t *testing.T) {
			if !mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
				t.Fatal("direct ADJ input omitted its contract gate")
			}
		})
	}
	for _, path := range []string{
		"code/scripts/tests/test_ts_file_consumer_guard.py",
		"code/scripts/tests/test_changelog_shard_policy.py",
		"code/scripts/tests/test_adj_stdlib_report.py.bak",
	} {
		t.Run("unrelated/"+path, func(t *testing.T) {
			if mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
				t.Fatal("unrelated test selected ADJ contract gate")
			}
		})
	}
	for _, pkg := range []string{
		"rust/adj-lang-cli", "rust/adj-lang", "rust/logic-engine", "rust/adj-constraint-solver",
	} {
		if !mustEvaluate(t, reg, map[string]bool{pkg: true}, []string{}, false)[gate] {
			t.Errorf("affected package %s omitted ADJ contract gate", pkg)
		}
	}
	for _, tc := range []struct {
		name     string
		affected map[string]bool
		changed  []string
		force    bool
	}{
		{name: "registry self-change", affected: map[string]bool{}, changed: []string{DefaultRegistryPath}},
		{name: "force", affected: map[string]bool{}, changed: []string{}, force: true},
		{name: "unavailable affected", changed: []string{}},
		{name: "unavailable paths", affected: map[string]bool{}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if !mustEvaluate(t, reg, tc.affected, tc.changed, tc.force)[gate] {
				t.Fatal("fail-open ADJ contract gate was omitted")
			}
		})
	}
}

func TestRealRegistryDeclaresBothClausesForEveryJobGate(t *testing.T) {
	// A job gate with no path clause cannot see fixture, grammar, spec or script
	// edits, because those map to zero packages. Enforce the invariant rather
	// than trusting review to catch it.
	reg := loadRealRegistry(t)
	for _, id := range jobGates(reg) {
		gate := reg.Gates[id]
		if len(gate.Packages) == 0 {
			t.Errorf("job gate %q declares no packages", id)
		}
		if len(gate.Paths) == 0 {
			t.Errorf("job gate %q declares no paths; it cannot see fixture or script edits", id)
		}
	}
}

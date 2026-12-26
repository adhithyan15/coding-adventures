package main

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

// rust/ca-assurance-report's tests read files all over the repository. These
// tests pin one changed path per family to the reporter (#22678; the A5 change
// to the ingot4 proposal ran no reporter tests and left main stale).
func TestCaAssuranceExternalReadsSelectTheReporter(t *testing.T) {
	const reporter = "rust/ca-assurance-report"
	// Every registered consumer is "discovered", so a path shared with another
	// consumer does not fail closed for want of that package.
	var packages []discovery.Package
	for _, consumer := range repositoryInputConsumers {
		packages = append(packages, discovery.Package{Name: consumer.name, Language: consumer.language})
	}
	selects := func(path string) bool {
		t.Helper()
		selected, err := repositoryInputConsumersForChange([]string{path}, packages, "rust")
		if err != nil {
			t.Fatalf("%q: %v", path, err)
		}
		return selected[reporter]
	}
	for _, path := range []string{
		// The A5 incident itself, then the signed catalogue and sidecars.
		"code/assumptions/ingot4-ids.proposed.json",
		"code/assumptions/catalogue-v1.json",
		"code/assumptions/evidence-kinds.json",
		"code/assumptions/non-claims.json",
		// Hardware claim manifest and pinned receipts.
		"code/programs/rust/ingot4-proofs/evidence/hw-claims.json",
		"code/programs/rust/ingot4-proofs/receipts/blocks.txt",
		"code/programs/rust/ingot4-proofs/receipts/cpu.txt",
		// Adopter crates loaded as data.
		"code/packages/rust/gf256/evidence/test-manifest.json",
		"code/packages/rust/ct-compare/evidence/proofs/new.cnf",
		"code/packages/rust/lzw/src/lib.rs",
		"code/packages/rust/arithmetic/assurance_report.json",
		"code/packages/rust/logic-gates/assurance-profile.json",
		"code/packages/rust/wasm-leb128/evidence.bindings",
		"code/specs/gf256.warrant",
		"code/specs/wasm-leb128.warrant",
		// Polyglot lanes and their runners.
		"code/packages/go/ct-compare/evidence/test-manifest.json",
		"code/packages/go/warrant-corpus/runner.go",
		"code/packages/python/ct-compare/tests/warrant_evidence.py",
		"code/packages/python/warrant-corpus/pyproject.toml",
		"code/packages/typescript/ct-compare/BUILD_windows",
		"code/packages/typescript/warrant-corpus/src/index.ts",
		// Spec table and containment cases.
		"code/specs/VER04i-polyglot-warrant-evidence.md",
		"code/specs/fixtures/warrant-corpus-conformance-v1/containment.json",
	} {
		if !selects(path) {
			t.Errorf("%q does not select %s", path, reporter)
		}
	}
	// Unrelated files and lookalike names stay unselected.
	for _, path := range []string{
		"README.md",
		"code/assumptions-old/ingot4-ids.proposed.json",
		"code/programs/rust/ingot4-proofs/receipts/mutation.txt",
		"code/packages/rust/gf256/README.md",
		"code/packages/rust/sha1/src/lib.rs",
		"code/packages/go/ct-compare-v2/BUILD",
		"code/specs/gf256.warrant.draft",
		"code/specs/VER04-warrant-language.md",
		`code\assumptions\catalogue-v1.json`,
	} {
		if selects(path) {
			t.Errorf("unrelated %q selects %s", path, reporter)
		}
	}
}

// The hasher fails closed on a declared input that is missing or linked, so the
// real checkout must satisfy the whole declaration. A rename or deletion of
// one of these files has to update the registry, and this says so directly.
func TestCaAssuranceDeclaredInputsHashInThisRepository(t *testing.T) {
	root := toolchainFixtureRepoRoot(t)
	for _, input := range caAssuranceReporterRepositoryInputs() {
		if _, err := os.Stat(filepath.Join(root, filepath.FromSlash(input))); err != nil {
			t.Errorf("declared input %q: %v", input, err)
		}
	}
	pkg := discovery.Package{
		Name: "rust/ca-assurance-report", Language: "rust",
		Path: filepath.Join(root, "code/packages/rust/ca-assurance-report"),
	}
	if _, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage); err != nil {
		t.Fatalf("hash with declared inputs: %v", err)
	}
}

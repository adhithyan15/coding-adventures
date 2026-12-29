package validator

import (
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"regexp"
	"strings"
	"testing"
)

// metadataPatternReferencesScanReference preserves the pre-prefilter scanner
// as a small differential oracle. The fast path may avoid regex work, but it
// must return exactly the same references in the same order.
func metadataPatternReferencesScanReference(text string, patterns ...*regexp.Regexp) []string {
	var found []string
	for _, line := range strings.Split(text, "\n") {
		trimmed := strings.TrimSpace(line)
		if strings.HasPrefix(trimmed, "#") && !strings.HasPrefix(trimmed, "#[") && !strings.HasPrefix(trimmed, "#!") {
			continue
		}
		if strings.HasPrefix(trimmed, "//") {
			continue
		}
		for _, pattern := range patterns {
			for _, match := range pattern.FindAllStringSubmatch(line, -1) {
				if IsMetadataClassPath(match[1]) {
					found = append(found, match[1])
				}
			}
		}
	}
	return found
}

func TestMetadataPatternReferencesMatchHistoricalScan(t *testing.T) {
	cargoPatterns := []*regexp.Regexp{metadataExecCargoPath}
	rustPatterns := []*regexp.Regexp{metadataExecRustPath, metadataExecRustInclude}
	cases := []struct {
		name     string
		patterns []*regexp.Regexp
		text     string
		want     []string
	}{
		{
			name:     "four basename markers",
			patterns: cargoPatterns,
			text:     "path = \"CHANGELOG.md\"\nbuild='required_capabilities.json'\npath = \"effect_certificate.json\"\nbuild = \"assurance_report.json\"\n",
			want:     []string{"CHANGELOG.md", "required_capabilities.json", "effect_certificate.json", "assurance_report.json"},
		},
		{
			name:     "two directory markers",
			patterns: cargoPatterns,
			text:     "path = \"pkg/CHANGELOG.d/review.md\"\nbuild = 'pkg/evidence/check.json'\n",
			want:     []string{"pkg/CHANGELOG.d/review.md", "pkg/evidence/check.json"},
		},
		{
			name:     "Rust paths with CRLF backslashes and Unicode",
			patterns: rustPatterns,
			text:     "#[path = \"..\\\\evidence\\\\é.rs\"]\r\ninclude!('..\\\\CHANGELOG.d\\\\généré.rs');\r\n",
			want:     []string{"..\\\\evidence\\\\é.rs", "..\\\\CHANGELOG.d\\\\généré.rs"},
		},
		{
			name:     "multihit and surrounding quotes",
			patterns: rustPatterns,
			text:     "#[path = '../effect_certificate.json'] include!(\"../assurance_report.json\");",
			want:     []string{"../effect_certificate.json", "../assurance_report.json"},
		},
		{
			name:     "comments and similar names are not references",
			patterns: cargoPatterns,
			text:     "# path = \"evidence/x.json\"\npath = \"evidence.bindings\"\nbuild = \"CHANGELOG.md.bak\"\npath = \"pkg/CHANGELOG.draft/file.md\"\n",
			want:     nil,
		},
		{
			name:     "Rust comments and nearby literal text",
			patterns: rustPatterns,
			text:     "// #[path = \"../evidence/comment.rs\"]\nconst TEXT: &str = \"evidence.bindings CHANGELOG.md.bak\";\n#[path = \"ordinary/module.rs\"]\nmod ordinary;\n",
			want:     nil,
		},
		{
			name:     "no marker preserves nil result",
			patterns: cargoPatterns,
			text:     "[package]\nname = \"unrelated\"\n",
			want:     nil,
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got := metadataPatternReferences(tc.text, tc.patterns...)
			baseline := metadataPatternReferencesScanReference(tc.text, tc.patterns...)
			if !reflect.DeepEqual(got, baseline) {
				t.Errorf("fast path = %#v, historical scanner = %#v", got, baseline)
			}
			if !reflect.DeepEqual(got, tc.want) {
				t.Errorf("references = %#v, want %#v", got, tc.want)
			}
		})
	}
}

func TestIsMetadataClassPath(t *testing.T) {
	for _, tc := range []struct {
		path string
		want bool
	}{
		{"evidence/run.sh", true},
		{"evidence/proofs/x.drat", true},
		{"./CHANGELOG.d/x.md", true},
		{"CHANGELOG.d/tool.py", true},
		{`..\pkg\CHANGELOG.md`, true},
		{"../dep/required_capabilities.json", true},
		{"effect_certificate.json", true},
		{"assurance_report.json", true},
		{"src/lib.rs", false},
		{"tools/run.sh", false},
		{"evidence", false},
		{"CHANGELOG.d", false},
		{"evidence.bindings", false},
		{"README.md", false},
		{"", false},
	} {
		if got := IsMetadataClassPath(tc.path); got != tc.want {
			t.Errorf("IsMetadataClassPath(%q) = %t, want %t", tc.path, got, tc.want)
		}
	}
}

func TestMetadataPatternLineScreenUsesOnlyClassifierMarkers(t *testing.T) {
	for marker := range metadataExecBasenames {
		if !metadataPatternLineMayContainClassPath(marker) {
			t.Errorf("basename marker %q was screened out", marker)
		}
	}
	for marker := range metadataExecDirectories {
		if !metadataPatternLineMayContainClassPath(marker) {
			t.Errorf("directory marker %q was screened out", marker)
		}
	}
	for _, line := range []string{"plain path = src/lib.rs", "unrelated README.md", "CHANGLEOG.d/x.md"} {
		if metadataPatternLineMayContainClassPath(line) {
			t.Errorf("marker-free line %q was kept for regex matching", line)
		}
	}
	// A marker substring need not itself be an accepted path. This guard only
	// removes lines the final classifier cannot accept.
	if !metadataPatternLineMayContainClassPath("evidence.bindings") {
		t.Fatal("similar-name line was incorrectly screened out")
	}
	if IsMetadataClassPath("evidence.bindings") {
		t.Fatal("similar-name control unexpectedly became metadata-class")
	}
}

// Each positive line is a way a BUILD or script could execute a metadata
// location; each negative line is a real data-only use from the repository.
func TestMetadataExecutionReferencesInCommands(t *testing.T) {
	for _, tc := range []struct {
		line string
		want []string
	}{
		{"sh evidence/run.sh", []string{"evidence/run.sh"}},
		{"bash -e ./CHANGELOG.d/hook.sh", []string{"./CHANGELOG.d/hook.sh"}},
		{". evidence/env.sh", []string{"evidence/env.sh"}},
		{"source CHANGELOG.d/x.md", []string{"CHANGELOG.d/x.md"}},
		{"python3 evidence/gen.py --out x", []string{"evidence/gen.py"}},
		{"FOO=1 node evidence/x.js", []string{"evidence/x.js"}},
		{"./evidence/run.sh", []string{"./evidence/run.sh"}},
		{"cargo test && sh evidence/run.sh", []string{"evidence/run.sh"}},
		{`powershell -File evidence\run.ps1`, []string{`evidence\run.ps1`}},
		{`call evidence\run.cmd`, []string{`evidence\run.cmd`}},
		{"& .\\evidence\\run.ps1", []string{`.\evidence\run.ps1`}},

		{"cargo run -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json", nil},
		{"WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test -q -p gf256 --test warrant_evidence", nil},
		{"set WARRANT_EVIDENCE_OUT=evidence/test-manifest.json&& cargo test -q -p gf256", nil},
		{"cargo run -p coding_adventures_ca_assurance_report -- --check assurance_report.json --allow-unverified", nil},
		{"cargo run -p required-capabilities-compiler -- --input ../weather-agent-e2e/required_capabilities.json", nil},
		{"# sh evidence/run.sh", nil},
		{"cargo test # sh evidence/run.sh", nil},
		{"echo see CHANGELOG.d/x.md", nil},
		{"sh tools/run.sh", nil},
	} {
		if got := MetadataExecutionReferences("code/packages/x/a/BUILD", tc.line); !reflect.DeepEqual(got, tc.want) {
			t.Errorf("%q → %v, want %v", tc.line, got, tc.want)
		}
	}
}

func TestMetadataExecutionReferencesInCargoAndRust(t *testing.T) {
	manifest := "[lib]\npath = \"evidence/lib.rs\"\n[[bin]]\nname = \"x\"\npath = \"CHANGELOG.d/main.rs\"\n" +
		"[package]\nbuild = \"evidence/build.rs\"\n[dependencies]\nok = { path = \"../ok\" }\n# path = \"evidence/commented.rs\"\n"
	if got, want := MetadataExecutionReferences("code/packages/rust/a/Cargo.toml", manifest), []string{"evidence/lib.rs", "CHANGELOG.d/main.rs", "evidence/build.rs"}; !reflect.DeepEqual(got, want) {
		t.Errorf("Cargo.toml → %v, want %v", got, want)
	}
	source := "#[path = \"../evidence/x.rs\"]\nmod x;\ninclude!(\"../CHANGELOG.d/gen.rs\");\n" +
		"const M: &str = include_str!(\"../required_capabilities.json\");\n" +
		"const B: &[u8] = include_bytes!(\"../evidence/test-manifest.json\");\n" +
		"// include!(\"../evidence/commented.rs\");\n#[path = \"imp/unix.rs\"]\nmod imp;\n"
	if got, want := MetadataExecutionReferences("code/packages/rust/a/src/lib.rs", source), []string{"../evidence/x.rs", "../CHANGELOG.d/gen.rs"}; !reflect.DeepEqual(got, want) {
		t.Errorf("lib.rs → %v, want %v", got, want)
	}
	if got := MetadataExecutionReferences("code/packages/rust/a/notes.txt", "sh evidence/run.sh"); got != nil {
		t.Errorf("an unscanned file type returned %v", got)
	}
}

// A real Git index: one violating BUILD, one data-only BUILD.
func TestValidateNoExecutedMetadataUsesTheIndex(t *testing.T) {
	root := t.TempDir()
	write := func(rel, text string) {
		t.Helper()
		full := filepath.Join(root, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	git := func(args ...string) {
		t.Helper()
		cmd := exec.Command("git", args...)
		cmd.Dir = root
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v: %s", args, err, out)
		}
	}
	git("init", "-q")
	write("code/packages/rust/ok/BUILD", "cargo run -- --check assurance_report.json\n")
	git("add", ".")
	if err := ValidateNoExecutedMetadata(hostGit(t, root), root, DiskFiles(root)); err != nil {
		t.Fatalf("data-only BUILD rejected: %v", err)
	}
	write("code/packages/rust/bad/BUILD", "sh evidence/run.sh\n")
	write("code/packages/rust/untracked/BUILD", "sh evidence/run.sh\n")
	git("add", "code/packages/rust/bad/BUILD")
	err := ValidateNoExecutedMetadata(hostGit(t, root), root, DiskFiles(root))
	if err == nil || !strings.Contains(err.Error(), "code/packages/rust/bad/BUILD") || strings.Contains(err.Error(), "untracked") {
		t.Fatalf("error = %v", err)
	}
}

// The checked-in repository must pass.
func TestRepositoryExecutesNoMetadata(t *testing.T) {
	// internal/validator → build-tool → go → programs → code → repository.
	root, err := filepath.Abs(filepath.Join("..", "..", "..", "..", "..", ".."))
	if err != nil {
		t.Fatal(err)
	}
	if _, statErr := os.Stat(filepath.Join(root, "code", "specs", "12-build-system.md")); statErr != nil {
		t.Fatalf("repository root not found at %s", root)
	}
	if err := ValidateNoExecutedMetadata(hostGit(t, root), root, DiskFiles(root)); err != nil {
		t.Fatal(err)
	}
}

package resolver

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// Each case builds one ADJ package from a deps= line and a manifest, beside
// the two packages it may legitimately name.
func TestAdjDependenciesFailClosed(t *testing.T) {
	const good = "# build-tool: deps=rust/adj-lang-cli,adj/facts/mathematics\n"
	const manifest = `{"dependencies":{"facts/mathematics":"0.1"}}`
	for _, test := range []struct{ name, build, manifest, entry string }{
		{"valid", good, manifest, ""},
		{"misspelled entry", "# build-tool: deps=rust/adj-lang-cli,adj/facts/mathmatics\n", `{}`, "adj/facts/mathmatics"},
		{"misspelled tool", "# build-tool: deps=rust/adj-lang-cl\n", `{}`, "rust/adj-lang-cl"},
		{"no directive", "echo ok\n", `{}`, "rust/adj-lang-cli"},
		{"misspelled directive", "# build-tool: dep=rust/adj-lang-cli\n", `{}`, "# build-tool: dep=rust/adj-lang-cli"},
		{"manifest dependency missing from deps", "# build-tool: deps=rust/adj-lang-cli\n", manifest, "adj/facts/mathematics"},
		{"manifest dependency unknown", good, `{"dependencies":{"facts/chemistry":"0.1"}}`, "adj/facts/chemistry"},
		{"manifest names itself", good, `{"dependencies":{"facts/anatomy":"0.1"}}`, "adj/facts/anatomy"},
		{"misspelled second directive", good + "# build-tool: dep=rust/adj-lang-cli\n", manifest, "# build-tool: dep=rust/adj-lang-cli"},
		{"underscore keyword", good + "# build_tool: deps=rust/nope\n", manifest, "# build_tool: deps=rust/nope"},
		{"keyword without colon", good + "# build-tool deps=rust/nope\n", manifest, "# build-tool deps=rust/nope"},
		{"capitalised keyword", good + "# Build-Tool: deps=rust/nope\n", manifest, "# Build-Tool: deps=rust/nope"},
		{"plural keyword", good + "# build-tools: deps=rust/nope\n", manifest, "# build-tools: deps=rust/nope"},
		{"prose about the build tool", good + "# The build tool runs this.\n", manifest, ""},
		{"starlark BUILD", good + "def f():\n    pass\n_targets = []\n", manifest, "BUILD"},
		{"duplicate dependencies", good, `{"dependencies":{"facts/chemistry":"1"},"dependencies":{}}`, "adj-package.json"},
	} {
		t.Run(test.name, func(t *testing.T) {
			dir := t.TempDir()
			if err := os.WriteFile(filepath.Join(dir, "adj-package.json"), []byte(test.manifest), 0o644); err != nil {
				t.Fatal(err)
			}
			packages := []discovery.Package{
				{Name: "rust/adj-lang-cli", Path: t.TempDir(), Language: "rust"},
				{Name: "adj/facts/mathematics", Path: t.TempDir(), Language: "adj", BuildContent: "# build-tool: deps=rust/adj-lang-cli\n"},
				{Name: "adj/facts/anatomy", Path: dir, Language: "adj", BuildContent: test.build},
			}
			_, err := ResolveDependencies(packages)
			if test.entry == "" {
				if err != nil {
					t.Fatal(err)
				}
				return
			}
			var invalid *AdjDependencyError
			if !errors.As(err, &invalid) || invalid.Package != "adj/facts/anatomy" || invalid.Entry != test.entry {
				t.Fatalf("err = %v, want %s naming %s", err, adjDependencyCode, test.entry)
			}
		})
	}
}

package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// The build tools whose own tests read the shared command fixture.
var typescriptRuleCommandReaders = []struct{ name, language string }{
	{"elixir/programs/build-tool", "elixir"},
	{"go/programs/build-tool", "go"},
	{"perl/programs/build-tool", "perl"},
	{"python/programs/build-tool", "python"},
	{"ruby/programs/build-tool", "ruby"},
	{"rust/programs/build-tool", "rust"},
	{"swift/programs/build-tool", "swift"},
	{"typescript/programs/build-tool", "typescript"},
}

func TestTypeScriptRuleCommandInputsSelectTheirReaders(t *testing.T) {
	packages := make([]discovery.Package, 0, len(typescriptRuleCommandReaders))
	all := map[string]bool{}
	for _, reader := range typescriptRuleCommandReaders {
		packages = append(packages, discovery.Package{Name: reader.name, Language: reader.language})
		all[reader.name] = true
	}
	goOnly := map[string]bool{"go/programs/build-tool": true}
	for path, want := range map[string]map[string]bool{
		typescriptRuleCommandFixturePath:                                 all,
		"code/packages/starlark/library-rules/typescript_library.star":   goOnly,
		"code/packages/starlark/program-rules/typescript_binary.star":    goOnly,
		"code/specs/fixtures/typescript-rule-commands-v1/commands.json~": {},
	} {
		got, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(got, want) {
			t.Errorf("%s selects %v, want %v", path, got, want)
		}
	}
	// A registered path that does not exist would never select anything.
	for _, path := range typescriptRuleCommandGoPaths {
		if _, err := os.Stat(filepath.Join("../../../..", filepath.FromSlash(path))); err != nil {
			t.Error(err)
		}
	}
}

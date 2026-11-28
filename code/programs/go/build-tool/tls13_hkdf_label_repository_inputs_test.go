package main

import (
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func tls13HkdfLabelInputPackages(root string) []discovery.Package {
	return []discovery.Package{
		{Name: "rust/tls13-hkdf-label", Path: filepath.Join(root, "code/packages/rust/tls13-hkdf-label"), Language: "rust"},
		{Name: "python/tls13-hkdf-label", Path: filepath.Join(root, "code/packages/python/tls13-hkdf-label"), Language: "python"},
	}
}

func TestTls13HkdfLabelCorpusSelectsPythonReplayAndRegistersInputs(t *testing.T) {
	root := t.TempDir()
	packages := tls13HkdfLabelInputPackages(root)
	want := map[string]bool{"python/tls13-hkdf-label": true}
	for _, input := range []string{tls13HkdfLabelCasesPath, tls13HkdfLabelOraclePath} {
		roots, _, err := selectPackageRoots([]string{input}, nil, packages, root, "linux", "all")
		if err != nil || !reflect.DeepEqual(roots, map[string]bool{"rust/tls13-hkdf-label": true}) {
			t.Fatalf("ordinary package selection for %s got %v/%v", input, roots, err)
		}
		for _, language := range []string{"all", "python", "rust"} {
			got, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			selected := map[string]bool{}
			if language == "all" || language == "python" {
				selected = want
			}
			if err != nil || !reflect.DeepEqual(got, selected) {
				t.Fatalf("%s/%s got %v/%v, want %v", input, language, got, err, selected)
			}
		}
	}
	if got := repositoryInputsForPackage("python/tls13-hkdf-label"); !reflect.DeepEqual(got, []string{tls13HkdfLabelCasesPath, tls13HkdfLabelOraclePath}) {
		t.Fatalf("fallback cache inputs %v", got)
	}
	for _, lookalike := range []string{
		tls13HkdfLabelCasesPath + ".bak",
		filepath.ToSlash(filepath.Join(filepath.Dir(tls13HkdfLabelCasesPath), "nested", "cases.json")),
	} {
		got, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Fatalf("lookalike %s selected %v/%v", lookalike, got, err)
		}
	}
}

package hasher

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime"
	"sort"
	"strings"
	"testing"
	"time"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

type sourceCollectionFixture struct {
	Input struct {
		Options struct {
			Language       string   `json:"language"`
			PackageRoot    string   `json:"package_root"`
			Mode           string   `json:"mode"`
			RegistrySHA256 string   `json:"registry_sha256"`
			DeclaredSrcs   []string `json:"declared_srcs"`
			Candidates     []struct {
				Path       string `json:"path"`
				Kind       string `json:"kind"`
				ContentHex string `json:"content_hex"`
			} `json:"candidates"`
		} `json:"options"`
	} `json:"input"`
	Expected struct {
		Result struct {
			Files []struct {
				Path   string `json:"path"`
				Digest string `json:"digest"`
			} `json:"files"`
		} `json:"result"`
	} `json:"expected"`
}

type windowsReparseFileInfo struct{ attributes uint32 }

func (windowsReparseFileInfo) Name() string       { return "reparse" }
func (windowsReparseFileInfo) Size() int64        { return 0 }
func (windowsReparseFileInfo) Mode() os.FileMode  { return 0 }
func (windowsReparseFileInfo) ModTime() time.Time { return time.Time{} }
func (windowsReparseFileInfo) IsDir() bool        { return false }
func (f windowsReparseFileInfo) Sys() any         { return struct{ FileAttributes uint32 }{f.attributes} }

func TestWindowsReparsePointAttributeIsRecognized(t *testing.T) {
	if !hasWindowsReparsePoint(windowsReparseFileInfo{attributes: 0x400}) {
		t.Fatal("FILE_ATTRIBUTE_REPARSE_POINT was not recognized")
	}
	if hasWindowsReparsePoint(windowsReparseFileInfo{attributes: 0x20}) {
		t.Fatal("ordinary Windows file attribute was treated as a reparse point")
	}
}

type hashingCacheFixture struct {
	Input struct {
		Options struct {
			Package      string   `json:"package"`
			IncludePaths []string `json:"include_paths"`
		} `json:"options"`
	} `json:"input"`
	Expected struct {
		Result struct {
			PackageDigest string `json:"package_digest"`
		} `json:"result"`
	} `json:"expected"`
}

func fixturePath(t *testing.T, name string) string {
	t.Helper()
	_, filename, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("cannot locate hasher fixture directory")
	}
	return filepath.Clean(filepath.Join(
		filepath.Dir(filename), "..", "..", "..", "..", "..", "specs", "fixtures", "build-tool-v1", "cases", name,
	))
}

func readJSONFixture[T any](t *testing.T, name string) T {
	t.Helper()
	contents, err := os.ReadFile(fixturePath(t, name))
	if err != nil {
		t.Fatal(err)
	}
	var fixture T
	if err := json.Unmarshal(contents, &fixture); err != nil {
		t.Fatal(err)
	}
	return fixture
}

func materializeSourceFixture(t *testing.T, fixture sourceCollectionFixture) string {
	t.Helper()
	repositoryRoot := t.TempDir()
	if err := os.Mkdir(filepath.Join(repositoryRoot, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	root := filepath.Join(repositoryRoot, filepath.FromSlash(fixture.Input.Options.PackageRoot))
	if err := os.MkdirAll(root, 0o755); err != nil {
		t.Fatal(err)
	}
	linkTargets := map[string]string{}
	for _, candidate := range fixture.Input.Options.Candidates {
		if candidate.Kind == "symlink" || candidate.Kind == "reparse_point" {
			linkTargets[candidate.Path] = t.TempDir()
		}
	}
	for _, candidate := range fixture.Input.Options.Candidates {
		if candidate.Kind != "file" {
			continue
		}
		skipped := false
		for linkPath, target := range linkTargets {
			prefix := linkPath + "/"
			if strings.HasPrefix(candidate.Path, prefix) {
				path := filepath.Join(target, filepath.FromSlash(strings.TrimPrefix(candidate.Path, prefix)))
				if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
					t.Fatal(err)
				}
				contents, err := hex.DecodeString(candidate.ContentHex)
				if err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(path, contents, 0o644); err != nil {
					t.Fatal(err)
				}
				skipped = true
				break
			}
		}
		if skipped {
			continue
		}
		path := filepath.Join(root, filepath.FromSlash(candidate.Path))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		contents, err := hex.DecodeString(candidate.ContentHex)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, contents, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for linkPath, target := range linkTargets {
		path := filepath.Join(root, filepath.FromSlash(linkPath))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		createDirectoryLink(t, target, path)
	}
	return root
}

func createDirectoryLink(t *testing.T, target, path string) {
	t.Helper()
	if runtime.GOOS == "windows" {
		output, err := exec.Command("cmd", "/c", "mklink", "/J", path, target).CombinedOutput()
		if err != nil {
			t.Fatalf("create NTFS junction: %v: %s", err, output)
		}
		return
	}
	if err := os.Symlink(target, path); err != nil {
		t.Fatalf("create directory symlink: %v", err)
	}
}

func relativePaths(t *testing.T, root string, files []string) []string {
	t.Helper()
	paths := make([]string, 0, len(files))
	for _, file := range files {
		rel, err := filepath.Rel(root, file)
		if err != nil {
			t.Fatal(err)
		}
		paths = append(paths, filepath.ToSlash(rel))
	}
	return paths
}

func hashingV1Digest(t *testing.T, files map[string][]byte) string {
	t.Helper()
	paths := make([]string, 0, len(files))
	for path := range files {
		paths = append(paths, path)
	}
	sort.Strings(paths)
	hash := sha256.New()
	for _, path := range paths {
		pathBytes := []byte(path)
		if err := binary.Write(hash, binary.BigEndian, uint64(len(pathBytes))); err != nil {
			t.Fatal(err)
		}
		if _, err := hash.Write(pathBytes); err != nil {
			t.Fatal(err)
		}
		contents := files[path]
		if err := binary.Write(hash, binary.BigEndian, uint64(len(contents))); err != nil {
			t.Fatal(err)
		}
		if _, err := hash.Write(contents); err != nil {
			t.Fatal(err)
		}
	}
	return hex.EncodeToString(hash.Sum(nil))
}

// makeFixture creates a temporary directory tree for testing.
func makeFixture(t *testing.T, tree map[string]string) string {
	t.Helper()
	root := t.TempDir()
	for relPath, content := range tree {
		absPath := filepath.Join(root, filepath.FromSlash(relPath))
		if err := os.MkdirAll(filepath.Dir(absPath), 0755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(absPath, []byte(content), 0644); err != nil {
			t.Fatal(err)
		}
	}
	return root
}

// emptyHash is the SHA256 hash of the empty string — used as the default
// when there are no files or no dependencies.
func emptyHash() string {
	h := sha256.Sum256([]byte(""))
	return hex.EncodeToString(h[:])
}

func mustHashPackage(t *testing.T, pkg discovery.Package) string {
	t.Helper()
	digest, err := HashPackage(pkg)
	if err != nil {
		t.Fatalf("HashPackage(%s): %v", pkg.Name, err)
	}
	return digest
}

// ---------------------------------------------------------------------------
// Tests for collectSourceFiles
// ---------------------------------------------------------------------------

func TestCollectSourceFilesPython(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":            "echo build",
		"pkg/pyproject.toml":   "[project]\nname = \"test\"\n",
		"pkg/src/main.py":      "print('hello')\n",
		"pkg/src/helper.py":    "pass\n",
		"pkg/README.md":        "docs",             // should be excluded
		"pkg/data/config.json": `{"key": "value"}`, // should be excluded
	})

	pkg := discovery.Package{
		Name:     "python/pkg",
		Path:     filepath.Join(root, "pkg"),
		Language: "python",
	}

	files := collectSourceFiles(pkg)
	// Expected: BUILD, pyproject.toml, helper.py, main.py (sorted by relative path)
	if len(files) != 4 {
		names := make([]string, len(files))
		for i, f := range files {
			names[i] = filepath.Base(f)
		}
		t.Fatalf("expected 4 files, got %d: %v", len(files), names)
	}
}

func TestCollectSourceFilesGo(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":        "go build .",
		"pkg/go.mod":       "module test\n",
		"pkg/go.sum":       "hash\n",
		"pkg/main.go":      "package main\n",
		"pkg/main_test.go": "package main\n",
		"pkg/README.md":    "docs",
	})

	pkg := discovery.Package{
		Name:     "go/pkg",
		Path:     filepath.Join(root, "pkg"),
		Language: "go",
	}

	files := collectSourceFiles(pkg)
	// Expected: BUILD, go.mod, go.sum, main.go, main_test.go
	if len(files) != 5 {
		names := make([]string, len(files))
		for i, f := range files {
			names[i] = filepath.Base(f)
		}
		t.Fatalf("expected 5 files, got %d: %v", len(files), names)
	}
}

func TestCollectSourceFilesRuby(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":       "bundle exec rake",
		"pkg/Gemfile":     "source 'https://rubygems.org'\n",
		"pkg/Rakefile":    "task :default\n",
		"pkg/lib.gemspec": "spec\n",
		"pkg/lib/main.rb": "puts 'hi'\n",
		"pkg/README.md":   "docs",
	})

	pkg := discovery.Package{
		Name:     "ruby/pkg",
		Path:     filepath.Join(root, "pkg"),
		Language: "ruby",
	}

	files := collectSourceFiles(pkg)
	// Expected: BUILD, Gemfile, Rakefile, lib.gemspec, main.rb
	if len(files) != 5 {
		names := make([]string, len(files))
		for i, f := range files {
			names[i] = filepath.Base(f)
		}
		t.Fatalf("expected 5 files, got %d: %v", len(files), names)
	}
}

func TestCollectSourceFilesDart(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":                 "dart run bin/hello_world.dart",
		"pkg/pubspec.yaml":          "name: hello_world\n",
		"pkg/pubspec.lock":          "packages:\n",
		"pkg/analysis_options.yaml": "include: package:lints/recommended.yaml\n",
		"pkg/bin/hello_world.dart":  "void main() => print('hi');\n",
		"pkg/README.md":             "docs",
	})

	pkg := discovery.Package{
		Name:     "dart/pkg",
		Path:     filepath.Join(root, "pkg"),
		Language: "dart",
	}

	files := collectSourceFiles(pkg)
	if len(files) != 5 {
		names := make([]string, len(files))
		for i, f := range files {
			names[i] = filepath.Base(f)
		}
		t.Fatalf("expected 5 files, got %d: %v", len(files), names)
	}
}

func TestCollectSourceFilesGradleLanguages(t *testing.T) {
	for _, tc := range []struct {
		language   string
		sourceName string
	}{
		{language: "java", sourceName: "Main.java"},
		{language: "kotlin", sourceName: "Main.kt"},
	} {
		t.Run(tc.language, func(t *testing.T) {
			root := makeFixture(t, map[string]string{
				"pkg/BUILD":                     "gradle test",
				"pkg/settings.gradle.kts":       "includeBuild(\"../dependency\")\n",
				"pkg/build.gradle.kts":          "plugins {}\n",
				"pkg/src/main/" + tc.sourceName: "class Main\n",
				"pkg/README.md":                 "docs",
			})
			pkg := discovery.Package{
				Name:     tc.language + "/pkg",
				Path:     filepath.Join(root, "pkg"),
				Language: tc.language,
			}

			files := collectSourceFiles(pkg)
			if len(files) != 4 {
				names := make([]string, len(files))
				for index, file := range files {
					names[index] = filepath.Base(file)
				}
				t.Fatalf("expected 4 Gradle inputs, got %d: %v", len(files), names)
			}
		})
	}
}

func TestCollectSourceFilesOCaml(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":                       "opam exec -- dune build\n",
		"pkg/BUILD_windows":               "opam exec -- dune build\n",
		"pkg/.ocamlformat":                "version=0.27.0\n",
		"pkg/coding-adventures-pkg.opam":  "opam-version: \"2.0\"\n",
		"pkg/dune-project":                "(lang dune 3.16)\n",
		"pkg/src/dune":                    "(library (name pkg))\n",
		"pkg/src/pkg.ml":                  "let value = 1\n",
		"pkg/src/pkg.mli":                 "val value : int\n",
		"pkg/README.md":                   "docs\n",
		"pkg/_build/default/generated.ml": "let generated = true\n",
	})
	pkg := discovery.Package{Name: "ocaml/pkg", Path: filepath.Join(root, "pkg"), Language: "ocaml"}

	files := collectSourceFiles(pkg)
	got := make(map[string]bool, len(files))
	for _, file := range files {
		rel, err := filepath.Rel(pkg.Path, file)
		if err != nil {
			t.Fatal(err)
		}
		got[filepath.ToSlash(rel)] = true
	}
	for _, want := range []string{
		"BUILD", "BUILD_windows", ".ocamlformat", "coding-adventures-pkg.opam",
		"dune-project", "src/dune", "src/pkg.ml", "src/pkg.mli",
	} {
		if !got[want] {
			t.Errorf("missing OCaml hash input %q: %v", want, got)
		}
	}
	for _, excluded := range []string{"README.md", "_build/default/generated.ml"} {
		if got[excluded] {
			t.Errorf("unexpected OCaml hash input %q", excluded)
		}
	}
}

func TestNeutralSourceCollectionFixtures(t *testing.T) {
	for _, name := range []string{
		"source-collection-extension.json",
		"source-collection-declared.json",
		"source-collection-registry-roles.json",
		"source-collection-engram-wasm-exact-inputs.json",
		"source-collection-typescript-blog-exact-inputs.json",
		"source-collection-typescript-landing-page-exact-inputs.json",
		"source-collection-typescript-site-foreign-package.json",
	} {
		t.Run(name, func(t *testing.T) {
			fixture := readJSONFixture[sourceCollectionFixture](t, name)
			if fixture.Input.Options.RegistrySHA256 != languageSourceInputRegistryDigest {
				t.Fatalf("fixture registry digest %q does not match production %q", fixture.Input.Options.RegistrySHA256, languageSourceInputRegistryDigest)
			}
			root := materializeSourceFixture(t, fixture)
			packageLanguage := fixture.Input.Options.Language
			if strings.HasPrefix(fixture.Input.Options.PackageRoot, "code/sites/") {
				packageLanguage = "unknown"
			}
			pkg := discovery.Package{
				Name:         fixture.Input.Options.Language + "/demo",
				Path:         root,
				Language:     packageLanguage,
				DeclaredSrcs: fixture.Input.Options.DeclaredSrcs,
			}

			var files []string
			if fixture.Input.Options.Mode == "declared_sources" {
				files = resolveDeclaredSrcs(pkg)
			} else {
				files = collectSourceFiles(pkg)
			}
			got := relativePaths(t, root, files)
			want := make([]string, 0, len(fixture.Expected.Result.Files))
			for _, expected := range fixture.Expected.Result.Files {
				want = append(want, expected.Path)
				contents, err := os.ReadFile(filepath.Join(root, filepath.FromSlash(expected.Path)))
				if err != nil {
					t.Fatal(err)
				}
				digest := sha256.Sum256(contents)
				if hex.EncodeToString(digest[:]) != expected.Digest {
					t.Fatalf("unexpected digest for %s", expected.Path)
				}
			}
			if strings.Join(got, "\n") != strings.Join(want, "\n") {
				t.Fatalf("source fixture mismatch\n got: %v\nwant: %v", got, want)
			}
		})
	}
}

func TestCollectSourceFilesIncludesOnlyExactBuildFronts(t *testing.T) {
	tree := map[string]string{}
	for _, name := range []string{"BUILD", "BUILD_mac", "BUILD_linux", "BUILD_windows", "BUILD_mac_and_linux", "BUILD_preview"} {
		tree["pkg/"+name] = "echo build\n"
	}
	root := makeFixture(t, tree)
	pkgPath := filepath.Join(root, "pkg")
	got := relativePaths(t, pkgPath, collectSourceFiles(discovery.Package{Name: "go/demo", Path: pkgPath, Language: "go"}))
	want := []string{"BUILD", "BUILD_linux", "BUILD_mac", "BUILD_mac_and_linux", "BUILD_windows"}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("BUILD-front mismatch: got %v, want %v", got, want)
	}
}

func TestResolveDeclaredSrcsRetainsRootManifestOnly(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":            "go_library(name='demo')\n",
		"pkg/demo.opam":        "opam-version: \"2.0\"\n",
		"pkg/nested/demo.opam": "opam-version: \"2.0\"\n",
		"pkg/src/main.ml":      "let main = ()\n",
	})
	pkgPath := filepath.Join(root, "pkg")
	pkg := discovery.Package{Name: "ocaml/demo", Path: pkgPath, Language: "ocaml", DeclaredSrcs: []string{"src/**/*.ml"}}
	got := relativePaths(t, pkgPath, resolveDeclaredSrcs(pkg))
	want := []string{"BUILD", "demo.opam", "src/main.ml"}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("declared manifest mismatch: got %v, want %v", got, want)
	}

	pkg.DeclaredSrcs = append(pkg.DeclaredSrcs, "nested/*.opam")
	got = relativePaths(t, pkgPath, resolveDeclaredSrcs(pkg))
	want = []string{"BUILD", "demo.opam", "nested/demo.opam", "src/main.ml"}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("explicit nested manifest mismatch: got %v, want %v", got, want)
	}
}

func TestCollectorsDoNotFollowDirectoryLinks(t *testing.T) {
	root := t.TempDir()
	pkgPath := filepath.Join(root, "pkg")
	if err := os.MkdirAll(pkgPath, 0o755); err != nil {
		t.Fatal(err)
	}
	external := t.TempDir()
	if err := os.WriteFile(filepath.Join(external, "external.ml"), []byte("let external = true\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	createDirectoryLink(t, external, filepath.Join(pkgPath, "linked"))
	pkg := discovery.Package{Name: "ocaml/demo", Path: pkgPath, Language: "ocaml"}
	if got := collectSourceFiles(pkg); len(got) != 0 {
		t.Fatalf("extension collector crossed directory link: %v", got)
	}
	pkg.DeclaredSrcs = []string{"**/*.ml"}
	if got := resolveDeclaredSrcs(pkg); len(got) != 0 {
		t.Fatalf("declared collector crossed directory link: %v", got)
	}
}

func TestCollectorsRejectPackageRootLink(t *testing.T) {
	target := makeFixture(t, map[string]string{"main.ml": "let main = ()\n"})
	container := t.TempDir()
	linkedRoot := filepath.Join(container, "pkg")
	createDirectoryLink(t, target, linkedRoot)
	pkg := discovery.Package{Name: "ocaml/demo", Path: linkedRoot, Language: "ocaml"}
	if _, err := collectSourceFilesChecked(pkg); err == nil {
		t.Fatal("extension collector must reject a linked package root")
	}
	pkg.DeclaredSrcs = []string{"**/*.ml"}
	if _, err := resolveDeclaredSrcsChecked(pkg); err == nil {
		t.Fatal("declared collector must reject a linked package root")
	}
	if _, err := HashPackage(pkg); err == nil {
		t.Fatal("package hashing must fail closed for a linked package root")
	}
}

func TestCollectSourceFilesEmpty(t *testing.T) {
	for _, root := range []string{t.TempDir(), filepath.Join(t.TempDir(), "missing")} {
		pkg := discovery.Package{Name: "unknown/empty", Path: root, Language: "unknown"}
		if _, err := collectSourceFilesChecked(pkg); err == nil || err.Error() != "unsupported source language" {
			t.Fatalf("unknown language must fail before walking %q: %v", root, err)
		}
	}
}

func TestGeneratedDirectoryRegistryIsExactAndComplete(t *testing.T) {
	want := append([]string(nil), languageSourceInputRegistry.UniversalInputs.GeneratedDirectoryComponents...)
	got := append([]string(nil), generatedDirectoryComponents()...)
	sort.Strings(want)
	sort.Strings(got)
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("generated-directory registry mismatch: got %v, want %v", got, want)
	}
}

func TestProductionLanguageSourceInputRegistryExactlyMatchesNeutralRegistry(t *testing.T) {
	contents, err := os.ReadFile(filepath.Clean(filepath.Join(fixturePath(t, "unused"), "..", "..", "language-source-input-registry.json")))
	if err != nil {
		t.Fatal(err)
	}
	checked, err := decodeLanguageSourceInputRegistry(contents)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(checked, languageSourceInputRegistry) {
		t.Fatal("generated production registry differs from checked neutral registry")
	}
	var canonical any
	if err := json.Unmarshal(contents, &canonical); err != nil {
		t.Fatal(err)
	}
	canonicalBytes, err := json.Marshal(canonical)
	if err != nil {
		t.Fatal(err)
	}
	digest := sha256.New()
	_, _ = digest.Write([]byte("coding-adventures/build-tool-language-source-input-registry/v1\x00"))
	var length [8]byte
	binary.BigEndian.PutUint64(length[:], uint64(len(canonicalBytes)))
	_, _ = digest.Write(length[:])
	_, _ = digest.Write(canonicalBytes)
	if got := hex.EncodeToString(digest.Sum(nil)); got != languageSourceInputRegistryDigest {
		t.Fatalf("registry digest mismatch: got %s, want %s", got, languageSourceInputRegistryDigest)
	}
	if len(checked.Languages) != 24 {
		t.Fatalf("expected 24 languages, got %d", len(checked.Languages))
	}
	seen := make(map[string]bool, len(checked.Languages))
	for _, language := range checked.Languages {
		if seen[language.Language] {
			t.Fatalf("duplicate language %q", language.Language)
		}
		seen[language.Language] = true
	}
	missing := checked
	missing.UniversalInputs.RootExactBasenames = nil
	if reflect.DeepEqual(missing, languageSourceInputRegistry) {
		t.Fatal("missing selector must not equal production")
	}
	extra := checked
	extra.UniversalInputs.RootExactBasenames = append(append([]string(nil), checked.UniversalInputs.RootExactBasenames...), "undeclared.extra")
	if reflect.DeepEqual(extra, languageSourceInputRegistry) {
		t.Fatal("undeclared selector must not equal production")
	}
}

func cloneLanguageSourceInputRegistry(t *testing.T) languageSourceInputRegistryDocument {
	t.Helper()
	encoded, err := json.Marshal(languageSourceInputRegistry)
	if err != nil {
		t.Fatal(err)
	}
	var clone languageSourceInputRegistryDocument
	if err := json.Unmarshal(encoded, &clone); err != nil {
		t.Fatal(err)
	}
	return clone
}

func TestLanguageSourceInputRegistryRejectsUnsafeSelectorsAndBounds(t *testing.T) {
	tests := []struct {
		name   string
		mutate func(*languageSourceInputRegistryDocument)
	}{
		{
			name: "empty suffix",
			mutate: func(registry *languageSourceInputRegistryDocument) {
				registry.Languages[0].RecursiveSuffixes[0] = ""
			},
		},
		{
			name: "unsafe relative path",
			mutate: func(registry *languageSourceInputRegistryDocument) {
				registry.Languages[0].RootExactRelativePaths = []string{"../secret"}
			},
		},
		{
			name: "duplicate cross role selector",
			mutate: func(registry *languageSourceInputRegistryDocument) {
				registry.Languages[0].RootExactBasenames = []string{registry.Languages[0].RecursiveExactBasenames[0]}
			},
		},
		{
			name: "oversized universal role",
			mutate: func(registry *languageSourceInputRegistryDocument) {
				registry.UniversalInputs.RootExactBasenames = make([]string, 257)
				for index := range registry.UniversalInputs.RootExactBasenames {
					registry.UniversalInputs.RootExactBasenames[index] = fmt.Sprintf("input-%03d", index)
				}
			},
		},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			registry := cloneLanguageSourceInputRegistry(t)
			test.mutate(&registry)
			if err := validateLanguageSourceInputRegistry(registry); err == nil {
				t.Fatal("malformed registry must fail closed")
			}
		})
	}

	tooLarge := bytes.Repeat([]byte{' '}, maxLanguageSourceInputRegistryBytes+1)
	if _, err := decodeLanguageSourceInputRegistry(tooLarge); err == nil {
		t.Fatal("oversized registry must fail before decoding")
	}
}

func TestLanguageSourceInputRegistryRejectsOverlapAndSensitivePaths(t *testing.T) {
	registry := cloneLanguageSourceInputRegistry(t)
	for index := range registry.Languages {
		if registry.Languages[index].Language == "go" {
			registry.Languages[index].ScopedInputs[0].Suffixes = []string{".go"}
			break
		}
	}
	if err := validateLanguageSourceInputRegistry(registry); err == nil {
		t.Fatal("scoped selector overlapping a global suffix must fail closed")
	}

	registry = cloneLanguageSourceInputRegistry(t)
	for index := range registry.Languages {
		if registry.Languages[index].Language == "rust" {
			registry.Languages[index].PackageExactInputs[0].Paths = []string{".env"}
			break
		}
	}
	if err := validateLanguageSourceInputRegistry(registry); err == nil {
		t.Fatal("sensitive exact package path must fail closed")
	}

	tests := []struct {
		name   string
		mutate func(*languageSourceInputRegistryDocument)
	}{
		{
			name: "root exact path enters generated component",
			mutate: func(registry *languageSourceInputRegistryDocument) {
				registry.Languages[0].RootExactRelativePaths = []string{"build/input"}
			},
		},
		{
			name: "root and package exact paths prefix collide",
			mutate: func(registry *languageSourceInputRegistryDocument) {
				for index := range registry.Languages {
					if len(registry.Languages[index].PackageExactInputs) > 0 {
						registry.Languages[index].RootExactRelativePaths = []string{"foo"}
						registry.Languages[index].PackageExactInputs[0].Paths = []string{"foo/bar"}
						return
					}
				}
			},
		},
		{
			name: "package exact basename and global suffix case-fold overlap",
			mutate: func(registry *languageSourceInputRegistryDocument) {
				for index := range registry.Languages {
					if registry.Languages[index].Language == "rust" {
						registry.Languages[index].PackageExactInputs[0].Paths = []string{"foo.RS"}
						return
					}
				}
			},
		},
		{
			name: "scoped basename and suffix overlap",
			mutate: func(registry *languageSourceInputRegistryDocument) {
				for index := range registry.Languages {
					if len(registry.Languages[index].ScopedInputs) > 0 {
						registry.Languages[index].ScopedInputs[0].Suffixes = []string{".html"}
						registry.Languages[index].ScopedInputs[0].ExactBasenames = []string{"index.html"}
						return
					}
				}
			},
		},
		{
			name: "case-folded root scoped and global selectors overlap",
			mutate: func(registry *languageSourceInputRegistryDocument) {
				for index := range registry.Languages {
					if registry.Languages[index].Language == "go" {
						registry.Languages[index].ScopedInputs = append(registry.Languages[index].ScopedInputs, scopedSourceInput{
							ID:             "root-go-mod-overlap",
							Role:           "resource",
							Scope:          "root",
							ExactBasenames: []string{"GO.MOD"},
							Decision:       "include",
							Owner:          "build-tool parity",
							Reason:         "prove full case-fold overlap rejection",
						})
						return
					}
				}
			},
		},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			registry := cloneLanguageSourceInputRegistry(t)
			test.mutate(&registry)
			if err := validateLanguageSourceInputRegistry(registry); err == nil {
				t.Fatal("overlapping registry selectors must fail closed")
			}
		})
	}
}

func TestLanguageSourceInputRegistryAllowsBoundedFutureLaneAndNFCText(t *testing.T) {
	registry := cloneLanguageSourceInputRegistry(t)
	registry.Languages = append(registry.Languages, languageSourceInputSelectors{Language: "zz-future"})
	if err := validateLanguageSourceInputRegistry(registry); err != nil {
		t.Fatalf("bounded future lane rejected: %v", err)
	}
	if err := validateRegistryText("caf\u00e9"); err != nil {
		t.Fatalf("NFC UTF-8 text rejected: %v", err)
	}
	if err := validateRegistryText("cafe\u0301"); err == nil {
		t.Fatal("non-NFC text must fail closed")
	}
}

func TestLanguageSourceInputRegistryRejectsDuplicateKeysAndDepth(t *testing.T) {
	duplicate := []byte(`{"schema_version":1,"schema_version":1}`)
	if _, err := decodeLanguageSourceInputRegistry(duplicate); err == nil {
		t.Fatal("duplicate object keys must fail closed")
	}
	deep := []byte(strings.Repeat("[", maxLanguageSourceInputRegistryDepth+1) + strings.Repeat("]", maxLanguageSourceInputRegistryDepth+1))
	if _, err := decodeLanguageSourceInputRegistry(deep); err == nil {
		t.Fatal("over-deep registry must fail before typed decoding")
	}
}

func TestPackageExactInputsDoNotWidenToSiblingRoots(t *testing.T) {
	root := filepath.Join(t.TempDir(), "code", "packages", "rust", "not-engram-wasm")
	for _, relative := range []string{"BUILD", "js/engram-mosaic-host-wasm.mjs", "js/smoke.mjs", "pkg/engram_engine.wasm"} {
		path := filepath.Join(root, filepath.FromSlash(relative))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("source\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/not-engram-wasm", Path: root, Language: "rust"}
	got := relativePaths(t, root, collectSourceFiles(pkg))
	want := []string{"BUILD"}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("package-exact inputs widened to sibling: got %v, want %v", got, want)
	}
}

func TestPackageExactInputsRequireCanonicalDiscoveredPath(t *testing.T) {
	root := t.TempDir()
	for _, relative := range []string{"BUILD", "js/smoke.mjs"} {
		path := filepath.Join(root, filepath.FromSlash(relative))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("source\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/engram-wasm", Path: root, Language: "rust"}
	got, err := collectSourceFilesChecked(pkg)
	if err != nil {
		t.Fatal(err)
	}
	if paths := relativePaths(t, root, got); strings.Join(paths, "\n") != "BUILD" {
		t.Fatalf("caller-supplied identity activated exact package inputs: %v", paths)
	}
}

func TestLanguageSourceInputRegistryGeneratorRoundTrip(t *testing.T) {
	commandName := "pwsh"
	if _, err := exec.LookPath(commandName); err != nil {
		t.Fatalf("registry generator requires PowerShell Core (pwsh): %v", err)
	}
	output := filepath.Join(t.TempDir(), "language_source_input_registry_generated.go")
	command := exec.Command(commandName, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", filepath.Join("..", "..", "tools", "generate-language-source-input-registry.ps1"), "-OutputPath", output)
	if combined, err := command.CombinedOutput(); err != nil {
		t.Fatalf("registry generator failed: %v: %s", err, combined)
	}
	generated, err := os.ReadFile(output)
	if err != nil {
		t.Fatal(err)
	}
	checked, err := os.ReadFile("language_source_input_registry_generated.go")
	if err != nil {
		t.Fatal(err)
	}
	if string(generated) != string(checked) {
		t.Fatal("generated registry source is stale")
	}

	registry := cloneLanguageSourceInputRegistry(t)
	// The mutation needs a language that declares scoped inputs. Languages are
	// ordered by name and not all of them have any (adj, the first, has none).
	scopedIndex := -1
	for index, language := range registry.Languages {
		if len(language.ScopedInputs) > 0 {
			scopedIndex = index
			break
		}
	}
	if scopedIndex < 0 {
		t.Fatal("registry has no language with scoped inputs to mutate")
	}
	registry.Languages[scopedIndex].ScopedInputs[0].Reason += " reviewed A & B < C > D"
	mutated, err := json.Marshal(registry)
	if err != nil {
		t.Fatal(err)
	}
	registryPath := filepath.Join(t.TempDir(), "registry.json")
	if err := os.WriteFile(registryPath, mutated, 0o644); err != nil {
		t.Fatal(err)
	}
	mutatedOutput := filepath.Join(t.TempDir(), "generated.go")
	command = exec.Command(commandName, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", filepath.Join("..", "..", "tools", "generate-language-source-input-registry.ps1"), "-RegistryPath", registryPath, "-OutputPath", mutatedOutput)
	if combined, err := command.CombinedOutput(); err != nil {
		t.Fatalf("registry generator failed for valid mutation: %v: %s", err, combined)
	}
	mutatedGenerated, err := os.ReadFile(mutatedOutput)
	if err != nil {
		t.Fatal(err)
	}
	digestPattern := regexp.MustCompile(`languageSourceInputRegistryDigest = "([0-9a-f]{64})"`)
	match := digestPattern.FindSubmatch(mutatedGenerated)
	if len(match) != 2 || string(match[1]) == languageSourceInputRegistryDigest {
		t.Fatal("generator must derive a new digest from changed registry content")
	}
	goDigest, err := languageSourceInputRegistryDigestForJSON(mutated)
	if err != nil {
		t.Fatal(err)
	}
	if string(match[1]) != goDigest {
		t.Fatalf("generator and Go canonical digests differ: got %s, want %s", match[1], goDigest)
	}

	for _, malformed := range []struct {
		name    string
		content []byte
	}{
		{name: "oversized", content: bytes.Repeat([]byte{' '}, maxLanguageSourceInputRegistryBytes+1)},
		{name: "too deep", content: []byte(strings.Repeat("[", maxLanguageSourceInputRegistryDepth+1) + strings.Repeat("]", maxLanguageSourceInputRegistryDepth+1))},
		{name: "invalid UTF-8", content: []byte{0xff}},
		{name: "duplicate key", content: []byte(`{"schema_version":1,"schema_version":1}`)},
	} {
		t.Run(malformed.name, func(t *testing.T) {
			input := filepath.Join(t.TempDir(), "registry.json")
			if err := os.WriteFile(input, malformed.content, 0o644); err != nil {
				t.Fatal(err)
			}
			output := filepath.Join(t.TempDir(), "generated.go")
			command := exec.Command(commandName, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", filepath.Join("..", "..", "tools", "generate-language-source-input-registry.ps1"), "-RegistryPath", input, "-OutputPath", output)
			if combined, err := command.CombinedOutput(); err == nil {
				t.Fatalf("generator accepted malformed registry: %s", combined)
			}
		})
	}
}

func TestRepositoryRelativePackagePath(t *testing.T) {
	canonical := discovery.Package{
		Name: "ignored/name",
		Path: filepath.Join(t.TempDir(), "code", "programs", "go", "demo"),
	}
	if got, err := repositoryRelativePackagePath(canonical); err != nil || got != "code/programs/go/demo" {
		t.Fatalf("canonical program path: got %q, err %v", got, err)
	}
	site := discovery.Package{
		Name:     "unknown/blog",
		Path:     filepath.Join(t.TempDir(), "code", "sites", "blog"),
		Language: "unknown",
	}
	if got, err := repositoryRelativePackagePath(site); err != nil || got != "code/sites/blog" {
		t.Fatalf("canonical site path: got %q, err %v", got, err)
	}
	for _, tc := range []struct {
		name string
		want string
	}{
		{name: "python/demo", want: "code/packages/python/demo"},
		{name: "go/programs/demo", want: "code/programs/go/demo"},
	} {
		got, err := repositoryRelativePackagePath(discovery.Package{Name: tc.name, Path: t.TempDir()})
		if err != nil || got != tc.want {
			t.Fatalf("identity %q: got %q, err %v", tc.name, got, err)
		}
	}
	if _, err := repositoryRelativePackagePath(discovery.Package{Name: "invalid", Path: t.TempDir()}); err == nil {
		t.Fatal("invalid package identity must fail closed")
	}
}

func TestTypeScriptSiteSourceInputs(t *testing.T) {
	repositoryRoot := t.TempDir()
	if err := os.Mkdir(filepath.Join(repositoryRoot, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	root := filepath.Join(repositoryRoot, "code", "sites", "blog")
	for _, relative := range []string{"BUILD", "forme.config.ts", "package.json", "data/post.md", "data/diagram.svg", "dist/generated.js", "fixtures/responsive/dark-only-overflow/site/index.html", "fixtures/responsive/dark-only-overflow/route.json", "fixtures/responsive/missing-css/site/absent-styles.css"} {
		path := filepath.Join(root, filepath.FromSlash(relative))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("source\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "unknown/blog", Path: root, Language: "unknown"}
	got, err := collectSourceFilesChecked(pkg)
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"BUILD", "fixtures/responsive/dark-only-overflow/route.json", "fixtures/responsive/dark-only-overflow/site/index.html", "fixtures/responsive/missing-css/site/absent-styles.css", "forme.config.ts", "package.json"}
	if paths := relativePaths(t, root, got); strings.Join(paths, "\n") != strings.Join(want, "\n") {
		t.Fatalf("site source inputs: got %v, want %v", paths, want)
	}
	unreviewedRoot := filepath.Join(repositoryRoot, "code", "sites", "unreviewed")
	if err := os.MkdirAll(unreviewedRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if _, err := collectSourceFilesChecked(discovery.Package{Name: "unknown/unreviewed", Path: unreviewedRoot, Language: "unknown"}); err == nil {
		t.Fatal("an unregistered site root must fail before source traversal")
	}
	for _, invalidRoot := range []string{
		filepath.Join(repositoryRoot, "code", "misc", "code", "sites", "blog"),
		filepath.Join(repositoryRoot, "code", "sites", "Blog"),
		filepath.Join(t.TempDir(), "code", "sites", "blog"),
	} {
		if err := os.MkdirAll(invalidRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if _, err := collectSourceFilesChecked(discovery.Package{Name: "unknown/blog", Path: invalidRoot, Language: "unknown"}); err == nil {
			t.Fatalf("invalid site root %q must fail before source traversal", invalidRoot)
		}
	}
}

func TestBlogResponsiveFixtureChangesPackageHash(t *testing.T) {
	repositoryRoot := t.TempDir()
	if err := os.Mkdir(filepath.Join(repositoryRoot, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	root := filepath.Join(repositoryRoot, "code", "sites", "blog")
	fixture := filepath.Join(root, "fixtures", "responsive", "dark-only-overflow", "site", "index.html")
	for path, content := range map[string]string{
		filepath.Join(root, "BUILD"):           "echo build\n",
		filepath.Join(root, "forme.config.ts"): "export default {};\n",
		filepath.Join(root, "package.json"):    "{}\n",
		fixture:                                "<title>Dark only overflow control</title>\n",
	} {
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "unknown/blog", Path: root, Language: "unknown"}
	before := mustHashPackage(t, pkg)
	changed := "<title>Dark only overflow changed</title>\n"
	if err := os.WriteFile(fixture, []byte(changed), 0o644); err != nil {
		t.Fatal(err)
	}
	after := mustHashPackage(t, pkg)
	if before == after {
		t.Fatalf("responsive fixture mutation did not change Blog package hash: %s", before)
	}
	if err := os.WriteFile(fixture, []byte("<title>Dark only overflow control</title>\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if restored := mustHashPackage(t, pkg); restored != before {
		t.Fatalf("restoring fixture did not restore package hash: got %s, want %s", restored, before)
	}
	missingStylesheet := filepath.Join(root, "fixtures", "responsive", "missing-css", "site", "absent-styles.css")
	if err := os.MkdirAll(filepath.Dir(missingStylesheet), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(missingStylesheet, []byte("body{color:#000}\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if added := mustHashPackage(t, pkg); added == before {
		t.Fatal("adding the absent stylesheet did not change the Blog package hash")
	}
	if err := os.Remove(missingStylesheet); err != nil {
		t.Fatal(err)
	}
	if restored := mustHashPackage(t, pkg); restored != before {
		t.Fatalf("removing the absent stylesheet did not restore package hash: got %s, want %s", restored, before)
	}
}

func TestPortablePathValidation(t *testing.T) {
	for _, path := range []string{"", "/absolute", "a//b", "a/./b", "a/../b", "a\\b", "a\x00b"} {
		if err := validateRepositoryPath(path); err == nil {
			t.Errorf("expected %q to be rejected", path)
		}
	}
	if err := validateRepositoryPath("code/packages/go/\U0001f600"); err != nil {
		t.Fatalf("portable UTF-8 path rejected: %v", err)
	}
	if runtime.GOOS != "windows" {
		root := t.TempDir()
		path := filepath.Join(root, "literal\\name.go")
		if err := os.WriteFile(path, []byte("package demo\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		if _, err := portableRelativePath(root, path); err == nil {
			t.Fatal("POSIX backslash filename must not alias a portable nested path")
		}
	}
}

// ---------------------------------------------------------------------------
// Tests for HashPackage
// ---------------------------------------------------------------------------

func TestHashPackageDeterministic(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":       "echo build",
		"pkg/src/main.py": "print('hello')\n",
	})

	pkg := discovery.Package{
		Name:     "python/pkg",
		Path:     filepath.Join(root, "pkg"),
		Language: "python",
	}

	hash1 := mustHashPackage(t, pkg)
	hash2 := mustHashPackage(t, pkg)

	if hash1 != hash2 {
		t.Fatal("hash should be deterministic")
	}
	if len(hash1) != 64 {
		t.Fatalf("expected 64-char hex hash, got %d chars", len(hash1))
	}
}

func TestHashPackageTracksRustTypeScriptFixtureInputs(t *testing.T) {
	start, err := filepath.Abs(".")
	if err != nil {
		t.Fatal(err)
	}
	repositoryRoot, found, err := findRepositoryRoot(start)
	if err != nil || !found {
		t.Fatalf("find repository root: found=%v err=%v", found, err)
	}
	tempPackage, err := os.MkdirTemp(filepath.Join(repositoryRoot, "code", "packages", "rust"), ".cache-hasher-typescript-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(tempPackage) })
	for relPath, content := range map[string]string{
		"BUILD":                     "rust_library(name = \"fixture\")\n",
		"src/lib.rs":                "pub fn stable() -> u8 { 1 }\n",
		"tests/fixtures/digital.ts": "export const proof = \"A\";\n",
	} {
		absPath := filepath.Join(tempPackage, filepath.FromSlash(relPath))
		if err := os.MkdirAll(filepath.Dir(absPath), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(absPath, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{
		Name:     "rust/typescript-warrant-fixture",
		Path:     tempPackage,
		Language: "rust",
	}
	initial := mustHashPackage(t, pkg)
	tsPath := filepath.Join(tempPackage, "tests", "fixtures", "digital.ts")
	if err := os.WriteFile(tsPath, []byte("export const proof = \"B\";\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	changed := mustHashPackage(t, pkg)
	if changed == initial {
		t.Fatal("same-length TypeScript fixture mutation must invalidate the Rust package hash")
	}
	if err := os.WriteFile(tsPath, []byte("export const proof = \"A\";\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if restored := mustHashPackage(t, pkg); restored != initial {
		t.Fatalf("restoring TypeScript fixture must restore package hash: got %s, want %s", restored, initial)
	}
	rsPath := filepath.Join(tempPackage, "src", "lib.rs")
	if err := os.WriteFile(rsPath, []byte("pub fn stable() -> u8 { 2 }\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if control := mustHashPackage(t, pkg); control == initial {
		t.Fatal("Rust source mutation control must change the package hash")
	}
}

func TestHashPackageMatchesHashingV1Oracle(t *testing.T) {
	fixture := readJSONFixture[hashingCacheFixture](t, "hashing-cache-missing.json")
	root := makeFixture(t, map[string]string{"pkg/src/data.bin": "abc"})
	pkgPath := filepath.Join(root, "pkg")
	pkg := discovery.Package{
		Name:         fixture.Input.Options.Package,
		Path:         pkgPath,
		Language:     strings.Split(fixture.Input.Options.Package, "/")[0],
		DeclaredSrcs: []string{"src/data.bin"},
	}
	if got := mustHashPackage(t, pkg); got != fixture.Expected.Result.PackageDigest {
		t.Fatalf("hashing-v1 oracle mismatch: got %s, want %s", got, fixture.Expected.Result.PackageDigest)
	}
}

func TestHashPackageFramesRepositoryPathAndRawContent(t *testing.T) {
	root := t.TempDir()
	pkgPath := filepath.Join(root, "demo")
	if err := os.MkdirAll(filepath.Join(pkgPath, "src"), 0o755); err != nil {
		t.Fatal(err)
	}
	contents := []byte{0x00, 0xff, '\r', '\n', 'a'}
	if err := os.WriteFile(filepath.Join(pkgPath, "src", "\U0001f600.bin"), contents, 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "go/demo", Path: pkgPath, Language: "go", DeclaredSrcs: []string{"src/*.bin"}}
	want := hashingV1Digest(t, map[string][]byte{"code/packages/go/demo/src/\U0001f600.bin": contents})
	if got := mustHashPackage(t, pkg); got != want {
		t.Fatalf("raw package frame mismatch: got %s, want %s", got, want)
	}
}

func TestHashPackageWithRepositoryTreeInputsTracksFilesystemTreeAndRejectsLinks(t *testing.T) {
	root := t.TempDir()
	pkgPath := filepath.Join(root, "code/packages/rust/warrant-ir")
	for path, contents := range map[string]string{
		filepath.Join(pkgPath, "Cargo.toml"):                             "[package]\nname = \"warrant-ir\"\nversion = \"0.1.0\"\n",
		filepath.Join(pkgPath, "BUILD"):                                  "echo tree-input-test\n",
		filepath.Join(pkgPath, "src/lib.rs"):                             "pub fn local() -> u8 { 1 }\n",
		filepath.Join(root, "code/packages/rust/fixed-point/src/lib.rs"): "pub fn external() -> u8 { 1 }\n",
	} {
		absolute := path
		if err := os.MkdirAll(filepath.Dir(absolute), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(absolute, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/warrant-ir", Language: "rust", Path: pkgPath}
	inputs := []string{"code/packages/rust/fixed-point/src"}
	hash := func() string {
		t.Helper()
		value, err := HashPackageWithRepositoryInputsAndTrees(pkg, root, nil, inputs)
		if err != nil {
			t.Fatalf("hash repository tree: %v", err)
		}
		return value
	}
	baseline := hash()
	newFile := filepath.Join(root, "code/packages/rust/fixed-point/src/untracked.rs")
	if err := os.WriteFile(newFile, []byte("pub fn untracked() -> u8 { 1 }\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	added := hash()
	if added == baseline {
		t.Fatal("new untracked file under a consumed tree did not change its cache identity")
	}
	if err := os.Remove(newFile); err != nil {
		t.Fatal(err)
	}
	if restored := hash(); restored != baseline {
		t.Fatalf("removing the new file did not restore tree identity: got %s want %s", restored, baseline)
	}
	if runtime.GOOS != "windows" {
		if err := os.Symlink(filepath.Join(root, "code/packages/rust/fixed-point/src/lib.rs"), newFile); err != nil {
			t.Fatal(err)
		}
		if _, err := HashPackageWithRepositoryInputsAndTrees(pkg, root, nil, inputs); err == nil {
			t.Fatal("a symlink under a consumed tree was hashed")
		}
	}
}

func TestRepositoryInputKindIsExplicitAndRejectsSubstitution(t *testing.T) {
	root := t.TempDir()
	pkgPath := filepath.Join(root, "code/packages/rust/demo")
	if err := os.MkdirAll(filepath.Join(pkgPath, "src"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(pkgPath, "Cargo.toml"), []byte("[package]\nname='demo'\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(pkgPath, "BUILD"), []byte("echo test\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(pkgPath, "src/lib.rs"), []byte("pub fn f() {}\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "rust/demo", Language: "rust", Path: pkgPath}
	input := "code/packages/rust/external"
	inputPath := filepath.Join(root, filepath.FromSlash(input))
	if err := os.MkdirAll(inputPath, 0o755); err != nil {
		t.Fatal(err)
	}
	if _, err := HashPackageWithRepositoryInputs(pkg, root, []string{input}); err == nil {
		t.Fatal("file registration accepted a directory")
	}
	if err := os.Remove(inputPath); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(inputPath, []byte("ordinary file"), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, err := HashPackageWithRepositoryInputsAndTrees(pkg, root, nil, []string{input}); err == nil {
		t.Fatal("tree registration accepted a regular file")
	}
}

func TestBoundedRepositoryFileInputEnforcesRegisteredSizeLimit(t *testing.T) {
	root := t.TempDir()
	pkgPath := filepath.Join(root, "code/packages/rust/demo")
	if err := os.MkdirAll(filepath.Join(pkgPath, "src"), 0o755); err != nil {
		t.Fatal(err)
	}
	for name, contents := range map[string]string{
		"Cargo.toml": "[package]\nname='demo'\n",
		"BUILD":      "echo test\n",
		"src/lib.rs": "pub fn f() {}\n",
	} {
		path := filepath.Join(pkgPath, filepath.FromSlash(name))
		if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/demo", Language: "rust", Path: pkgPath}
	input := "code/packages/rust/optional.toml"
	path := filepath.Join(root, filepath.FromSlash(input))
	if err := os.WriteFile(path, []byte("abc"), 0o644); err != nil {
		t.Fatal(err)
	}
	limits := map[string]int64{input: 3}
	if _, err := HashPackageWithRepositoryInputsBounded(pkg, root, []string{input}, limits); err != nil {
		t.Fatalf("exact-limit regular file rejected: %v", err)
	}
	if err := os.WriteFile(path, []byte("abcd"), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, err := HashPackageWithRepositoryInputsBounded(pkg, root, []string{input}, limits); err == nil {
		t.Fatal("oversized optional repository input was accepted")
	}
}

func TestBoundedMemoryRepositoryFileUsesAdmittedBytesAndLimit(t *testing.T) {
	root := t.TempDir()
	pkgPath := filepath.Join(root, "code/packages/rust/demo")
	if err := os.MkdirAll(filepath.Join(pkgPath, "src"), 0o755); err != nil {
		t.Fatal(err)
	}
	for name, contents := range map[string]string{
		"Cargo.toml": "[package]\nname='demo'\n",
		"BUILD":      "echo test\n",
		"src/lib.rs": "pub fn f() {}\n",
	} {
		if err := os.WriteFile(filepath.Join(pkgPath, filepath.FromSlash(name)), []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	input := "code/packages/rust/optional.toml"
	path := filepath.Join(root, filepath.FromSlash(input))
	if err := os.WriteFile(path, []byte("admitted A"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "rust/demo", Language: "rust", Path: pkgPath}
	inputs := []string{input}
	limits := map[string]int64{input: 16}
	hashAdmitted := func(content string) (string, error) {
		return HashPackageWithRepositoryInputsBoundedAndMemoryFiles(
			pkg, root, inputs, limits, map[string][]byte{input: []byte(content)},
		)
	}
	baseline, err := hashAdmitted("admitted A")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte("replacement B"), 0o644); err != nil {
		t.Fatal(err)
	}
	stillAdmitted, err := hashAdmitted("admitted A")
	if err != nil {
		t.Fatal(err)
	}
	if stillAdmitted != baseline {
		t.Fatal("memory-framed repository input changed when the live path changed")
	}
	replacement, err := hashAdmitted("replacement B")
	if err != nil {
		t.Fatal(err)
	}
	if replacement == baseline {
		t.Fatal("different admitted bytes did not change the package hash")
	}
	if _, err := hashAdmitted(strings.Repeat("x", 17)); err == nil {
		t.Fatal("oversized immutable repository input was accepted")
	}
}

func TestBoundedRepositoryFilesPreserveFramesAndEnforceBudget(t *testing.T) {
	root := t.TempDir()
	pkgRoot := filepath.Join(root, "code", "packages", "rust", "demo")
	repositoryRoot := filepath.Join(root, "external")
	if err := os.MkdirAll(filepath.Join(pkgRoot, "src"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(filepath.Join(repositoryRoot, "code", "specs"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(pkgRoot, "src", "lib.rs"), []byte("pub fn demo() {}\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	external := filepath.Join(repositoryRoot, "code", "specs", "demo.warrant")
	if err := os.WriteFile(external, []byte("bounded input\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "rust/demo", Language: "rust", Path: pkgRoot}
	ordinary, err := HashPackageWithRepositoryInputsAndTrees(pkg, repositoryRoot, []string{"code/specs/demo.warrant"}, nil)
	if err != nil {
		t.Fatal(err)
	}
	info, err := os.Lstat(external)
	if err != nil {
		t.Fatal(err)
	}
	boundedFiles := []BoundedRepositoryFile{{Path: "code/specs/demo.warrant", Info: info}}
	bounded, err := HashPackageWithRepositoryInputsAndTreesAndBoundedFiles(pkg, repositoryRoot, nil, boundedFiles, nil)
	if err != nil {
		t.Fatal(err)
	}
	if bounded != ordinary {
		t.Fatalf("bounded file changed the existing hash frames: bounded=%s ordinary=%s", bounded, ordinary)
	}
	replacement := filepath.Join(filepath.Dir(external), "replacement.warrant")
	if err := os.WriteFile(replacement, []byte("bounded input\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(external); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(replacement, external); err != nil {
		t.Fatal(err)
	}
	if _, err := HashPackageWithRepositoryInputsAndTreesAndBoundedFiles(pkg, repositoryRoot, nil, boundedFiles, nil); err == nil {
		t.Fatal("same-content replacement after discovery was accepted by bounded input hashing")
	}
	if err := os.Truncate(external, defaultRepositoryTreeLimits.maxFileBytes+1); err != nil {
		t.Fatal(err)
	}
	tooLarge, err := os.Lstat(external)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := HashPackageWithRepositoryInputsAndTreesAndBoundedFiles(pkg, repositoryRoot, nil,
		[]BoundedRepositoryFile{{Path: "code/specs/demo.warrant", Info: tooLarge}}, nil); err == nil {
		t.Fatal("oversize bounded repository file was accepted")
	}
}

func TestRepositoryTreeRejectsSymlinkedAncestorsForEmptyTree(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("symlink creation may require elevated privileges on Windows")
	}
	base := t.TempDir()
	actualRepo := filepath.Join(base, "actual")
	if err := os.MkdirAll(filepath.Join(actualRepo, "code/packages/rust/demo/src"), 0o755); err != nil {
		t.Fatal(err)
	}
	linkRepo := filepath.Join(base, "linked")
	if err := os.Symlink(actualRepo, linkRepo); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "rust/demo", Language: "rust", Path: filepath.Join(actualRepo, "code/packages/rust/demo")}
	if _, err := HashPackageWithRepositoryInputsAndTrees(pkg, linkRepo, nil, []string{"code/packages/rust/demo/src"}); err == nil {
		t.Fatal("empty tree under linked repository ancestor was accepted")
	}
}

func TestRepositoryTreeInventoryChargesPagedEntriesBeforeRetaining(t *testing.T) {
	root := t.TempDir()
	tree := filepath.Join(root, "code/packages/rust/large/src")
	if err := os.MkdirAll(tree, 0o755); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"a.rs", "b.rs", "c.rs", "d.rs"} {
		if err := os.WriteFile(filepath.Join(tree, name), []byte("x"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	limits := defaultRepositoryTreeLimits
	limits.maxEntries = 3 // registered root plus at most two retained entries
	if _, err := collectRepositoryTreeSnapshot(root, "code/packages/rust/large/src", limits); err == nil {
		t.Fatal("inventory accepted entries beyond its charged page budget")
	}
}

func TestRepositoryTreeCanonicalPathBudgetUsesOneRepositoryRelativePath(t *testing.T) {
	root := t.TempDir()
	tree := filepath.Join(root, "code/packages/rust/demo/src")
	if err := os.MkdirAll(tree, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(tree, "x.rs"), []byte("x"), 0o644); err != nil {
		t.Fatal(err)
	}
	limits := defaultRepositoryTreeLimits
	limits.maxPathBytes = len("code/packages/rust/demo/src/x.rs")
	if _, err := collectRepositoryTreeSnapshot(root, "code/packages/rust/demo/src", limits); err != nil {
		t.Fatalf("canonical near-limit path was rejected: %v", err)
	}
	limits.maxPathBytes--
	if _, err := collectRepositoryTreeSnapshot(root, "code/packages/rust/demo/src", limits); err == nil {
		t.Fatal("path over the canonical byte limit was accepted")
	}
}

func TestRepositoryTreeAggregateByteLimitIsPerTree(t *testing.T) {
	root := t.TempDir()
	trees := []string{"code/packages/rust/one/src", "code/packages/rust/two/src"}
	for _, tree := range trees {
		directory := filepath.Join(root, filepath.FromSlash(tree))
		if err := os.MkdirAll(directory, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(directory, "input.bin"), []byte("12345678"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	limits := defaultRepositoryTreeLimits
	limits.maxFileBytes = 8
	limits.maxTotalBytes = 8
	if err := hashRepositoryTreeInputs(sha256.New(), "rust/consumer", root, trees, limits); err != nil {
		t.Fatalf("two separately legal trees exceeded a shared byte budget: %v", err)
	}
}

func TestStableContentFrameRejectsAtomicReplacementAndGrowth(t *testing.T) {
	t.Run("replacement", func(t *testing.T) {
		if runtime.GOOS == "windows" {
			t.Skip("Windows rename does not atomically replace an existing file")
		}
		root := t.TempDir()
		path := filepath.Join(root, "source.bin")
		if err := os.WriteFile(path, []byte("same size"), 0o644); err != nil {
			t.Fatal(err)
		}
		hash := sha256.New()
		err := writeStableContentFrameBoundedWithHook(hash, root, path, nil, 64, nil, 0, func() error {
			replacement := filepath.Join(root, "replacement.bin")
			if err := os.WriteFile(replacement, []byte("same size"), 0o644); err != nil {
				return err
			}
			info, err := os.Stat(path)
			if err != nil {
				return err
			}
			if err := os.Chtimes(replacement, info.ModTime(), info.ModTime()); err != nil {
				return err
			}
			return os.Rename(replacement, path)
		})
		if err == nil {
			t.Fatal("same-name atomic replacement after open was accepted")
		}
	})
	t.Run("growth", func(t *testing.T) {
		root := t.TempDir()
		path := filepath.Join(root, "source.bin")
		if err := os.WriteFile(path, []byte("short"), 0o644); err != nil {
			t.Fatal(err)
		}
		hash := sha256.New()
		err := writeStableContentFrameBoundedWithHook(hash, root, path, nil, 64, nil, 0, func() error {
			file, err := os.OpenFile(path, os.O_APPEND|os.O_WRONLY, 0)
			if err != nil {
				return err
			}
			_, writeErr := file.Write([]byte(" grew"))
			closeErr := file.Close()
			if writeErr != nil {
				return writeErr
			}
			return closeErr
		})
		if err == nil {
			t.Fatal("file growth after open was accepted")
		}
	})
}

type boundedFrameCountingWriter struct {
	writes       int
	contentBytes int
}

func (w *boundedFrameCountingWriter) Write(p []byte) (int, error) {
	if w.writes == 0 {
		if len(p) != 8 {
			return 0, fmt.Errorf("first frame write had %d bytes, want 8-byte length", len(p))
		}
	} else {
		w.contentBytes += len(p)
	}
	w.writes++
	return len(p), nil
}

func TestStableContentFrameGrowthBoundLimitsBytesActuallyWritten(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "source.bin")
	if err := os.WriteFile(path, []byte("tiny"), 0o644); err != nil {
		t.Fatal(err)
	}
	writer := &boundedFrameCountingWriter{}
	err := writeStableContentFrameBoundedWithHook(writer, root, path, nil, 8, nil, 8, func() error {
		file, err := os.OpenFile(path, os.O_APPEND|os.O_WRONLY, 0)
		if err != nil {
			return err
		}
		_, writeErr := file.Write(bytes.Repeat([]byte{'x'}, 128*1024))
		closeErr := file.Close()
		if writeErr != nil {
			return writeErr
		}
		return closeErr
	})
	if err == nil {
		t.Fatal("file growth after open was accepted")
	}
	if writer.contentBytes > 9 {
		t.Fatalf("bounded read wrote %d content bytes, want at most 9 (8-byte limit plus sentinel byte)", writer.contentBytes)
	}
	if writer.contentBytes != 9 {
		t.Fatalf("bounded read wrote %d content bytes, want 9 including the overflow sentinel", writer.contentBytes)
	}
}

func TestHashPackageFramesAndSortsMultipleFilesByUTF8Bytes(t *testing.T) {
	root := t.TempDir()
	pkgPath := filepath.Join(root, "demo")
	if err := os.MkdirAll(filepath.Join(pkgPath, "src"), 0o755); err != nil {
		t.Fatal(err)
	}
	// Create the astral filename first so directory enumeration order cannot
	// accidentally satisfy the required raw UTF-8 byte ordering.
	files := map[string][]byte{
		"src/\U0001f600.bin": []byte("bc"),
		"src/\ue000.bin":     []byte("a"),
	}
	for _, name := range []string{"src/\U0001f600.bin", "src/\ue000.bin"} {
		if err := os.WriteFile(filepath.Join(pkgPath, filepath.FromSlash(name)), files[name], 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "go/demo", Path: pkgPath, Language: "go", DeclaredSrcs: []string{"src/*.bin"}}
	want := hashingV1Digest(t, map[string][]byte{
		"code/packages/go/demo/src/\U0001f600.bin": files["src/\U0001f600.bin"],
		"code/packages/go/demo/src/\ue000.bin":     files["src/\ue000.bin"],
	})
	if got := mustHashPackage(t, pkg); got != want {
		t.Fatalf("multi-file hashing-v1 mismatch: got %s, want %s", got, want)
	}
}

func TestHashPackageChangesWhenSameContentFileIsRenamed(t *testing.T) {
	root := makeFixture(t, map[string]string{"pkg/src/a.py": "same\n"})
	pkgPath := filepath.Join(root, "pkg")
	pkg := discovery.Package{Name: "python/demo", Path: pkgPath, Language: "python"}
	before := mustHashPackage(t, pkg)
	if err := os.Rename(filepath.Join(pkgPath, "src", "a.py"), filepath.Join(pkgPath, "src", "b.py")); err != nil {
		t.Fatal(err)
	}
	after := mustHashPackage(t, pkg)
	if before == after {
		t.Fatal("same-content rename must change the package digest")
	}
}

func TestHashPackageChangesOnModification(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":       "echo build",
		"pkg/src/main.py": "print('hello')\n",
	})

	pkg := discovery.Package{
		Name:     "python/pkg",
		Path:     filepath.Join(root, "pkg"),
		Language: "python",
	}

	hash1 := mustHashPackage(t, pkg)

	// Modify the file.
	os.WriteFile(filepath.Join(root, "pkg/src/main.py"), []byte("print('world')\n"), 0644)

	hash2 := mustHashPackage(t, pkg)
	if hash1 == hash2 {
		t.Fatal("hash should change when file is modified")
	}
}

func TestHashPackageEmptyPackage(t *testing.T) {
	root := t.TempDir()
	pkg := discovery.Package{
		Name:     "go/empty",
		Path:     root,
		Language: "go",
	}

	hash := mustHashPackage(t, pkg)
	if hash != emptyHash() {
		t.Fatalf("expected empty hash, got %s", hash)
	}
}

// ---------------------------------------------------------------------------
// Tests for HashDeps
// ---------------------------------------------------------------------------

func TestHashDepsNoDeps(t *testing.T) {
	graph := directedgraph.New()
	graph.AddNode("python/pkg-a")

	hashes := map[string]string{
		"python/pkg-a": "abc123",
	}

	hash, err := HashDeps("python/pkg-a", graph, hashes)
	if err != nil {
		t.Fatal(err)
	}
	if hash != emptyHash() {
		t.Fatalf("expected empty hash for no deps, got %s", hash)
	}
}

func TestHashDepsWithDeps(t *testing.T) {
	graph := directedgraph.New()
	graph.AddNode("python/pkg-a")
	graph.AddNode("python/pkg-b")
	graph.AddEdge("python/pkg-b", "python/pkg-a") // pkg-a depends on pkg-b

	hashes := map[string]string{
		"python/pkg-a": "hash-a",
		"python/pkg-b": "hash-b",
	}

	hash, err := HashDeps("python/pkg-a", graph, hashes)
	if err != nil {
		t.Fatal(err)
	}
	if hash == emptyHash() {
		t.Fatal("expected non-empty hash when deps exist")
	}

	// The hash should be deterministic.
	hash2, err := HashDeps("python/pkg-a", graph, hashes)
	if err != nil {
		t.Fatal(err)
	}
	if hash != hash2 {
		t.Fatal("hash should be deterministic")
	}
}

func TestHashDepsChangesWhenDepChanges(t *testing.T) {
	graph := directedgraph.New()
	graph.AddNode("python/pkg-a")
	graph.AddNode("python/pkg-b")
	graph.AddEdge("python/pkg-b", "python/pkg-a")

	hashes1 := map[string]string{
		"python/pkg-a": "hash-a",
		"python/pkg-b": "hash-b-v1",
	}

	hashes2 := map[string]string{
		"python/pkg-a": "hash-a",
		"python/pkg-b": "hash-b-v2",
	}

	h1, err := HashDeps("python/pkg-a", graph, hashes1)
	if err != nil {
		t.Fatal(err)
	}
	h2, err := HashDeps("python/pkg-a", graph, hashes2)
	if err != nil {
		t.Fatal(err)
	}

	if h1 == h2 {
		t.Fatal("deps hash should change when a dependency's hash changes")
	}
}

func TestHashDepsNodeNotInGraph(t *testing.T) {
	graph := directedgraph.New()
	hash, err := HashDeps("nonexistent", graph, map[string]string{})
	if err != nil {
		t.Fatal(err)
	}
	if hash != emptyHash() {
		t.Fatalf("expected empty hash for missing node, got %s", hash)
	}
}

func TestHashDepsFailsWhenAProviderHashIsMissing(t *testing.T) {
	graph := directedgraph.New()
	graph.AddNode("rust/provider")
	graph.AddNode("typescript/consumer")
	graph.AddEdge("rust/provider", "typescript/consumer")
	if _, err := HashDeps("typescript/consumer", graph, map[string]string{}); err == nil {
		t.Fatal("missing provider hash must fail instead of becoming an empty dependency contribution")
	}
}

func TestHashDepsTransitive(t *testing.T) {
	// Chain: C depends on B depends on A.
	// pkg-c's deps hash should include both A and B.
	graph := directedgraph.New()
	graph.AddNode("python/pkg-a")
	graph.AddNode("python/pkg-b")
	graph.AddNode("python/pkg-c")
	graph.AddEdge("python/pkg-a", "python/pkg-b") // B depends on A
	graph.AddEdge("python/pkg-b", "python/pkg-c") // C depends on B

	hashes := map[string]string{
		"python/pkg-a": "hash-a",
		"python/pkg-b": "hash-b",
		"python/pkg-c": "hash-c",
	}

	hashC, err := HashDeps("python/pkg-c", graph, hashes)
	if err != nil {
		t.Fatal(err)
	}
	if hashC == emptyHash() {
		t.Fatal("pkg-c should have deps hash (depends on both A and B)")
	}

	// Changing A should change C's deps hash.
	hashes2 := map[string]string{
		"python/pkg-a": "hash-a-CHANGED",
		"python/pkg-b": "hash-b",
		"python/pkg-c": "hash-c",
	}
	hashC2, err := HashDeps("python/pkg-c", graph, hashes2)
	if err != nil {
		t.Fatal(err)
	}
	if hashC == hashC2 {
		t.Fatal("changing transitive dep A should change C's deps hash")
	}
}

// HASH_PACKAGE_FAILED regression: a Kiln plugin unit must hash, and be framed
// under its real directory, although it is outside code/packages and
// code/programs.
func TestKilnPluginUnitHashes(t *testing.T) {
	root := filepath.Join(t.TempDir(), "code", "kiln", "plugins", "npm")
	if err := os.MkdirAll(root, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "npm.go"), []byte("package npm\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "go/kiln-plugins/npm", Path: root, Language: "go"}
	if _, err := HashPackage(pkg); err != nil {
		t.Fatalf("plugin unit did not hash: %v", err)
	}
	got, err := repositoryRelativePackagePath(pkg)
	if err != nil || got != "code/kiln/plugins/npm" {
		t.Fatalf("root = %q, %v", got, err)
	}
}

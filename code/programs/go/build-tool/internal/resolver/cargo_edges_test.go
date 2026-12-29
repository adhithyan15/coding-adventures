package resolver

import (
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// A miniature repository:
//
//	packages/rust/{alpha,beta,gamma}   Rust crates; gamma's Cargo name is gamma-renamed
//	packages/lua/native                a package of another language under test
type edgeFixture struct {
	t    *testing.T
	root string
	rust []discovery.Package
}

func newEdgeFixture(t *testing.T) *edgeFixture {
	t.Helper()
	f := &edgeFixture{t: t, root: t.TempDir()}
	for _, crate := range []string{"alpha", "beta", "gamma"} {
		name := crate
		if crate == "gamma" {
			name = "gamma-renamed"
		}
		f.write("packages/rust/"+crate+"/Cargo.toml", "[package]\nname = \""+name+"\"\n")
		f.rust = append(f.rust, discovery.Package{
			Name: "rust/" + crate, Language: "rust",
			Path: filepath.Join(f.root, "packages", "rust", crate),
		})
	}
	return f
}

func (f *edgeFixture) write(rel, text string) {
	f.t.Helper()
	path := filepath.Join(f.root, filepath.FromSlash(rel))
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		f.t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		f.t.Fatal(err)
	}
}

func (f *edgeFixture) lua(commands ...string) discovery.Package {
	dir := filepath.Join(f.root, "packages", "lua", "native")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		f.t.Fatal(err)
	}
	return discovery.Package{Name: "lua/native", Language: "lua", Path: dir, BuildCommands: commands}
}

func (f *edgeFixture) infer(pkg discovery.Package, extra ...discovery.Package) []string {
	f.t.Helper()
	all := append(append([]discovery.Package{pkg}, f.rust...), extra...)
	deps, err := InferRustDeps(pkg, all)
	if err != nil {
		f.t.Fatal(err)
	}
	return deps
}

func expectDeps(t *testing.T, got []string, want ...string) {
	t.Helper()
	if len(got) == 0 && len(want) == 0 {
		return
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
}

func TestInferRustDepsFromOwnCargoManifests(t *testing.T) {
	for name, manifest := range map[string]string{
		"inline":     "[dependencies]\nalpha = { path = \"../../rust/alpha\" }\n",
		"sub-table":  "[dependencies.alpha]\npath = \"../../rust/alpha\"\n",
		"dotted":     "[dependencies]\nalpha.path = '../../rust/alpha'\n",
		"renamed":    "[dependencies]\nother = { package = \"alpha\", path = \"../../rust/alpha\" }\n",
		"target-cfg": "[target.'cfg(unix)'.dependencies]\nalpha = { path = \"../../rust/alpha\" }\n",
	} {
		t.Run(name, func(t *testing.T) {
			f := newEdgeFixture(t)
			pkg := f.lua()
			f.write("packages/lua/native/Cargo.toml", manifest)
			expectDeps(t, f.infer(pkg), "rust/alpha")
		})
	}
	t.Run("nested manifest", func(t *testing.T) {
		f := newEdgeFixture(t)
		pkg := f.lua()
		f.write("packages/lua/native/ext/x/Cargo.toml",
			"[dependencies]\nbeta = { path = \"../../../../rust/beta\" }\n")
		expectDeps(t, f.infer(pkg), "rust/beta")
	})
}

// A root manifest's dev-dependencies stay test triggers; a nested manifest's,
// which nothing else reads, are edges.
func TestInferRustDepsAndDevDependencies(t *testing.T) {
	for _, manifest := range []string{
		"[dev-dependencies]\nalpha = { path = \"../../rust/alpha\" }\n",
		"[dev-dependencies.alpha]\npath = \"../../rust/alpha\"\n",
		"[target.'cfg(unix)'.dev-dependencies]\nalpha = { path = \"../../rust/alpha\" }\n",
		"dev-dependencies.alpha.path = \"../../rust/alpha\"\n",
	} {
		f := newEdgeFixture(t)
		pkg := f.lua()
		f.write("packages/lua/native/Cargo.toml", manifest)
		expectDeps(t, f.infer(pkg))
	}
	f := newEdgeFixture(t)
	pkg := f.lua()
	f.write("packages/lua/native/ext/x/Cargo.toml",
		"[dev-dependencies]\nalpha = { path = \"../../../../rust/alpha\" }\n")
	expectDeps(t, f.infer(pkg), "rust/alpha")
}

// The negative controls of the manifest rule: nothing that is not this
// package's own path to a Rust package makes an edge.
func TestInferRustDepsManifestNegativeControls(t *testing.T) {
	f := newEdgeFixture(t)
	pkg := f.lua()
	f.write("packages/lua/native/Cargo.toml", strings.Join([]string{
		"[package]", "name = \"native\"",
		"[lib]", "path = \"src/lib.rs\"",
		"[dependencies]",
		"# alpha = { path = \"../../rust/alpha\" }",
		"serde = \"1\"",
		"beta = { version = \"1\" }",
		"gone = { path = \"../../rust/no-such-crate\" }",
	}, "\n"))
	// Build output and another package's manifest are not this package's.
	f.write("packages/lua/native/target/x/Cargo.toml",
		"[dependencies]\nalpha = { path = \"../../../../../rust/alpha\" }\n")
	child := discovery.Package{Name: "lua/child", Language: "lua",
		Path: filepath.Join(pkg.Path, "child")}
	f.write("packages/lua/native/child/Cargo.toml",
		"[dependencies]\nalpha = { path = \"../../../rust/alpha\" }\n")
	expectDeps(t, f.infer(pkg, child))
}

func TestInferRustDepsFromCargoCommands(t *testing.T) {
	for command, want := range map[string][]string{
		"cargo build --manifest-path ../../rust/Cargo.toml -p alpha":                                      {"rust/alpha"},
		"cargo build --manifest-path=../../rust/Cargo.toml --package=beta -p alpha":                       {"rust/alpha", "rust/beta"},
		"cargo build --manifest-path ../../rust/Cargo.toml -p gamma-renamed":                              {"rust/gamma"},
		"cargo test --manifest-path ../../rust/beta/Cargo.toml":                                           {"rust/beta"},
		"cd ../../rust && cargo build --release -p alpha":                                                 {"rust/alpha"},
		"(cd ../../rust/beta && cargo build)":                                                             {"rust/beta"},
		"CARGO_TARGET_DIR=t cargo +1.100.0 build --manifest-path \"$PWD/../../rust/Cargo.toml\" -p alpha": {"rust/alpha"},
		`cargo build --manifest-path ..\..\rust\Cargo.toml -p alpha`:                                      {"rust/alpha"},
		"cargo run --manifest-path ../../rust/Cargo.toml -p alpha -- -p beta":                             {"rust/alpha"},
	} {
		t.Run(command, func(t *testing.T) {
			f := newEdgeFixture(t)
			expectDeps(t, f.infer(f.lua(command)), want...)
		})
	}
}

func TestInferRustDepsCommandNegativeControls(t *testing.T) {
	for _, command := range []string{
		"# cargo build --manifest-path ../../rust/Cargo.toml -p alpha",
		"echo cargo-less -p alpha",
		"cargo build -p alpha", // runs here, not in the workspace
		"cargo build --manifest-path ../../rust/Cargo.toml -p no-such-crate",
		"cargo build --manifest-path ../../rust/Cargo.toml",
		"cargo build --manifest-path $ELSEWHERE/Cargo.toml -p alpha",
		"mkdir -p alpha && cargo --version",
	} {
		t.Run(command, func(t *testing.T) {
			f := newEdgeFixture(t)
			expectDeps(t, f.infer(f.lua(command)))
		})
	}
}

// Rust packages are read by the Cargo parser, which keeps dev-dependencies
// out of the graph; path inference must not add them back.
func TestInferRustDepsLeavesRustPackagesAlone(t *testing.T) {
	f := newEdgeFixture(t)
	f.write("packages/rust/alpha/Cargo.toml",
		"[package]\nname = \"alpha\"\n[dev-dependencies]\nbeta = { path = \"../beta\" }\n")
	expectDeps(t, f.infer(f.rust[0]))
}

func TestResolveAddsInferredRustEdges(t *testing.T) {
	f := newEdgeFixture(t)
	pkg := f.lua("cargo build --manifest-path ../../rust/Cargo.toml -p alpha")
	graph, err := ResolveDependencies(append([]discovery.Package{pkg}, f.rust...))
	if err != nil {
		t.Fatal(err)
	}
	preds, err := graph.Predecessors("lua/native")
	if err != nil || !reflect.DeepEqual(preds, []string{"rust/alpha"}) {
		t.Fatalf("predecessors %v, %v", preds, err)
	}
}

func TestCheckBuildToolDeps(t *testing.T) {
	f := newEdgeFixture(t)
	check := func(front, content string) error {
		pkg := f.lua()
		f.write("packages/lua/native/"+front, content)
		t.Cleanup(func() { os.Remove(filepath.Join(pkg.Path, front)) })
		return CheckBuildToolDeps(append([]discovery.Package{pkg}, f.rust...))
	}
	// Negative controls: real names, an empty directive followed by a command
	// (whose words are not names), and the package's own name.
	for _, ok := range []string{
		"# build-tool: deps=rust/alpha,rust/beta lua/native\n",
		"# build-tool: deps=\nsh tools/run.sh\n",
		"# build-tool: deps=rust/alpha\r\necho done\r\n",
	} {
		if err := check("BUILD", ok); err != nil {
			t.Fatalf("%q: %v", ok, err)
		}
	}
	// A renamed or unprefixed name is refused, in a platform front too.
	for _, front := range []string{"BUILD", "BUILD_windows"} {
		err := check(front, "# build-tool: deps=rust/alpha rust/old-name beta\n")
		var unresolved *UnresolvedBuildToolDepsError
		if !errors.As(err, &unresolved) {
			t.Fatalf("%s: got %v", front, err)
		}
		expectDeps(t, unresolved.Problems,
			"lua/native ("+front+"): beta", "lua/native ("+front+"): rust/old-name")
		os.Remove(filepath.Join(f.root, "packages", "lua", "native", front))
	}
}

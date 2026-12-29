package resolver

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// refused runs the inference and requires an UnresolvedCargoError naming want,
// in exactly one problem.
func (f *edgeFixture) refused(pkg discovery.Package, want string) {
	f.t.Helper()
	deps, err := InferRustDeps(pkg, append([]discovery.Package{pkg}, f.rust...))
	var unresolved *UnresolvedCargoError
	if !errors.As(err, &unresolved) {
		f.t.Fatalf("got %v, %v; want a refusal naming %q", deps, err, want)
	}
	if len(unresolved.Problems) != 1 || !strings.Contains(unresolved.Problems[0], want) {
		f.t.Fatalf("problems %q; want one naming %q", unresolved.Problems, want)
	}
}

func link(t *testing.T, target, at string) {
	t.Helper()
	if err := os.Symlink(target, at); err != nil {
		t.Skipf("symlinks are unavailable: %v", err)
	}
}

// Two links to itself made the walk visit a/b/a/b/... until ELOOP.
func TestSelfLinkedCrateDirectoriesAreRefused(t *testing.T) {
	f := newEdgeFixture(t)
	f.write("packages/bridge/Cargo.toml", "[package]\nname = \"bridge\"\n"+
		"[dependencies]\na = { path = \"a\" }\nb = { path = \"b\" }\n")
	bridge := filepath.Join(f.root, "packages", "bridge")
	link(t, ".", filepath.Join(bridge, "a"))
	link(t, ".", filepath.Join(bridge, "b"))
	_, err := InferRustDeps(f.lua("cargo build --manifest-path ../../bridge/Cargo.toml"),
		append([]discovery.Package{f.lua()}, f.rust...))
	var unresolved *UnresolvedCargoError
	if !errors.As(err, &unresolved) {
		t.Fatalf("got %v; want a refusal", err)
	}
	if len(unresolved.Problems) != 2 || !strings.Contains(unresolved.Problems[0], "symbolic link") {
		t.Fatalf("problems %q; want the two links", unresolved.Problems)
	}
}

// A link anywhere on the way, not only at the end.
func TestLinkedParentOfACrateIsRefused(t *testing.T) {
	f := newEdgeFixture(t)
	f.write("real/bridge/Cargo.toml", "[package]\nname = \"bridge\"\n")
	pkg := f.lua("cargo build --manifest-path ../../alias/bridge/Cargo.toml")
	link(t, "../real", filepath.Join(f.root, "packages", "alias"))
	f.refused(pkg, "symbolic link")
}

func TestCratesOutsideTheRepositoryAreRefused(t *testing.T) {
	outside := t.TempDir()
	if err := os.WriteFile(filepath.Join(outside, "Cargo.toml"), []byte("[package]\nname = \"far\"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	t.Run("manifest-path", func(t *testing.T) {
		f := newEdgeFixture(t)
		f.refused(f.lua("cargo build --manifest-path ../../../../../far/Cargo.toml"), "outside the repository")
	})
	for name, value := range map[string]string{
		"relative path dependency": "../../../../../far",
		"absolute path dependency": filepath.ToSlash(outside),
	} {
		t.Run(name, func(t *testing.T) {
			f := newEdgeFixture(t)
			pkg := f.lua()
			f.write("packages/lua/native/Cargo.toml", "[dependencies]\nfar = { path = '"+value+"' }\n")
			f.refused(pkg, "outside the repository")
		})
	}
}

// `..` after a variable must not clean the variable away.
func TestVariablesAreSeenBeforeThePathIsCleaned(t *testing.T) {
	for _, command := range []string{
		"cargo build --manifest-path ../../rust/$CRATE/../alpha/Cargo.toml",
		"cargo build --manifest-path $REPO_ROOT/code/packages/rust/$CRATE/../alpha/Cargo.toml",
		"cargo build --manifest-path %CRATE%/../Cargo.toml",
		"cd ../../rust/$CRATE/.. && cargo build -p alpha",
		"cd $CRATE && cd ../.. && cargo build -p alpha",
		"cd $CRATE && cargo build --manifest-path ../../rust/Cargo.toml -p alpha",
		"cd $CRATE && cargo build --manifest-path $(pwd)/../Cargo.toml",
	} {
		t.Run(command, func(t *testing.T) {
			f := newEdgeFixture(t)
			f.refused(f.lua(command), "unresolved directory or manifest")
		})
	}
	// Control: leaving an unknown directory by an absolute path is known again.
	f := newEdgeFixture(t)
	expectDeps(t, f.infer(f.lua("cd $CRATE && cd $REPO_ROOT/code/packages/rust && cargo build -p alpha")), "rust/alpha")
}

// Spellings whose crate cannot be read are refused, naming the line.
func TestCargoSpellingsThatCannotBeReadAreRefused(t *testing.T) {
	for command, want := range map[string]string{
		"cargo install --path ../../rust/alpha":          "cargo --path or -C",
		"cargo install --path=../../rust/alpha":          "cargo --path or -C",
		"cargo -C ../../rust/alpha build":                "cargo --path or -C",
		"cargo -C../../rust/alpha build":                 "cargo --path or -C",
		`"${CARGO:-cargo}" build -p alpha`:               "named by a variable",
		"$CARGO build -p alpha":                          "named by a variable",
		"${CARGO} test":                                  "named by a variable",
		"%CARGO% build":                                  "named by a variable",
		"${TOOL:-$HOME/.cargo/bin/cargo} +nightly build": "named by a variable",
	} {
		t.Run(command, func(t *testing.T) {
			f := newEdgeFixture(t)
			f.refused(f.lua(command), want)
			f.refused(f.lua(command), command[strings.LastIndex(command, " ")+1:])
		})
	}
	// Controls: asking about the variable builds nothing, and words after
	// `--` belong to the program.
	f := newEdgeFixture(t)
	expectDeps(t, f.infer(f.lua(`[ -n "$CARGO" ] && command -v "$CARGO" && echo $CARGO build`)))
	expectDeps(t, f.infer(f.lua("cd $REPO_ROOT/code/packages/rust && cargo rustc -p alpha -- -C opt-level=3 --path x")), "rust/alpha")
}

// A program that may be cargo, building a named crate, is refused: these gave
// no edge and no word of it.
func TestCargoUnderAnotherNameIsRefused(t *testing.T) {
	for _, command := range []string{
		"$CARGO_BIN build -p alpha",
		`"$MY_CARGO" build -p alpha`,
		"${RUST_TOOL} build -p alpha",
		"$CARGO zigbuild -p alpha",
		"cross build -p alpha",
		"%BUILDER% +nightly test --manifest-path=../../rust/Cargo.toml",
	} {
		t.Run(command, func(t *testing.T) {
			f := newEdgeFixture(t)
			f.refused(f.lua(command), "no word recognised as cargo")
		})
	}
	// Controls.
	f := newEdgeFixture(t)
	for _, command := range []string{
		"go test -p 4 ./...",
		"$SUDO mkdir -p build",
		"cp -p $SRC build",
		"$PYTHON test.py -p x",
		"cross --version",
		"$TOOL build",
		"$TOOL run -- -p alpha",
	} {
		expectDeps(t, f.infer(f.lua(command)))
	}
}

func TestLinkedOrOversizedBuildFilesAreRefused(t *testing.T) {
	for name, prepare := range map[string]func(t *testing.T, front string){
		"linked": func(t *testing.T, front string) {
			target := filepath.Join(t.TempDir(), "elsewhere")
			if err := os.WriteFile(target, []byte("# build-tool: deps=rust/alpha\n"), 0o644); err != nil {
				t.Fatal(err)
			}
			link(t, target, front)
		},
		"oversized": func(t *testing.T, front string) {
			if err := os.WriteFile(front, []byte(strings.Repeat("#", discovery.MaxBuildFileBytes+1)), 0o644); err != nil {
				t.Fatal(err)
			}
		},
	} {
		t.Run(name, func(t *testing.T) {
			f := newEdgeFixture(t)
			pkg := f.lua()
			prepare(t, filepath.Join(pkg.Path, "BUILD_windows"))
			all := append([]discovery.Package{pkg}, f.rust...)
			var pathErr *os.PathError
			if _, err := InferRustDeps(pkg, all); !errors.As(err, &pathErr) {
				t.Fatalf("InferRustDeps = %v; want a refusal of BUILD_windows", err)
			}
			if err := CheckBuildToolDeps(all); !errors.As(err, &pathErr) {
				t.Fatalf("CheckBuildToolDeps = %v; want a refusal of BUILD_windows", err)
			}
		})
	}
}

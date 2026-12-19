package cigates

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

// The model validator reads the Warrant and its validator/spec inputs directly;
// those paths need their own required gate even though Python is not source-bound.
func TestNN59WarrantModelSelection(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "torch-embedding-warrant-model"
	for _, path := range []string{
		"code/programs/python/scalar-affine-vm-experiment/scalar-affine-vm-experiment.warrant",
		"code/programs/python/scalar-affine-vm-experiment/tests/validate_warrant.mjs",
		"code/specs/NN59-scalar-affine-vm-experiment.md",
		"code/programs/python/scalar-affine-vm-experiment/tests/warrant_admission.mjs",
		"code/programs/python/scalar-affine-vm-experiment/tests/test_warrant_admission.mjs",
		"code/programs/python/scalar-affine-vm-experiment/release-descriptor.warrant",
		"code/programs/python/scalar-affine-vm-experiment/tests/validate_release_warrant.mjs",
		"code/programs/python/scalar-affine-vm-experiment/tests/release_warrant_admission.mjs",
		"code/programs/python/scalar-affine-vm-experiment/tests/test_release_warrant_admission.mjs",
		"code/scripts/tests/test_nn59_warrant_ci_gate.py",
		"code/scripts/portfolio_checks.d/nn59-warrant-ci-guard.json",
		"code/scripts/tests/test_portfolio_checks.py",
		"code/scripts/portfolio_checks.py",
		"code/scripts/tests/test_ci_metadata_consumer_split.py",
		"code/programs/go/build-tool/internal/cigates/nn59_warrant_test.go",
		"code/specs/NN57-torch-embedding-warrant-model-ci-gate.md",
		"code/specs/ct-compare.warrant",
		"code/specs/fixtures/warrant-syntax-v1/cases.json",
		"code/packages/typescript/tsconfig.base.json",
		"code/scripts/validate_torch_embedding_warrant.mjs",
		"code/scripts/tests/test_torch_embedding_warrant_ci_gate.py",
		"code/specs/data/ci-gates.json",
		".github/workflows/ci.yml",
		"code/programs/go/build-tool/internal/cigates/torch_embedding_warrant_test.go",
	} {
		t.Run(path, func(t *testing.T) {
			if !mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
				t.Fatal("model or gate-contract input omitted required Warrant check")
			}
		})
	}
	// A deleted model still appears under its old path in Git's changed-file
	// list; a rename's new path must likewise select whenever it remains a
	// valid Warrant model input.
	for _, path := range []string{
		"code/programs/python/scalar-affine-vm-experiment/scalar-affine-vm-experiment.warrant",
	} {
		if !mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
			t.Fatalf("deleted or renamed Warrant path %s omitted the model check", path)
		}
	}
	for _, path := range []string{
		"README.md",
		"code/programs/python/scalar-affine-vm-experiment/scalar-affine-vm-experiment.warrant.bak",
		"code/programs/python/scalar-affine-vm-experiment/tests/warrant_admission.mjs.draft",
		"code/programs/python/scalar-affine-vm-experiment/tests/test_warrant_admission.mjs.bak",
		"code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/producer_qualification.py",
		"code/programs/python/scalar-affine-vm-experiment/graph.json",
		"code/programs/python/scalar-affine-vm-experiment/run-config.json",
		"code/datasets/scalar-threshold-v1/rows.jsonl",
		"code/packages/typescript/neural-framework/src/other.ts",
		"code/packages/python/ml-framework-torch/models/embedding.warrant.draft",
		"code/packages/python/ml-framework-torch/models/embedding.warrant.bak",
	} {
		t.Run(path, func(t *testing.T) {
			if mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
				t.Fatal("unrelated source, draft, backup, or documentation selected model check")
			}
		})
	}
	if !mustEvaluate(t, reg, map[string]bool{"typescript/warrant-compiler": true}, nil, false)[gate] {
		t.Fatal("affected Warrant compiler package omitted model check")
	}
	if !mustEvaluate(t, reg, map[string]bool{}, nil, true)[gate] {
		t.Fatal("forced main build omitted model check")
	}
}

func TestNN59WarrantSelectionUsesDeletedAndRenamedGitPaths(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "torch-embedding-warrant-model"
	const oldPath = "code/programs/python/scalar-affine-vm-experiment/scalar-affine-vm-experiment.warrant"

	newRepo := func(t *testing.T) (string, string) {
		t.Helper()
		root := t.TempDir()
		git := func(args ...string) string {
			t.Helper()
			cmd := exec.Command("git", args...)
			cmd.Dir = root
			output, err := cmd.CombinedOutput()
			if err != nil {
				t.Fatalf("git %v: %v\n%s", args, err, output)
			}
			return string(output)
		}
		git("init", "--quiet")
		git("config", "user.name", "NN57 selector test")
		git("config", "user.email", "nn57-selector@example.invalid")
		model := filepath.Join(root, filepath.FromSlash(oldPath))
		if err := os.MkdirAll(filepath.Dir(model), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(model, []byte("warrant model\n"), 0o600); err != nil {
			t.Fatal(err)
		}
		git("add", oldPath)
		git("commit", "--quiet", "-m", "baseline model")
		base := git("rev-parse", "HEAD")
		return root, base[:len(base)-1]
	}
	changedPaths := func(t *testing.T, root, base string) ([]string, map[string]byte) {
		t.Helper()
		// Match production gitdiff.GetChangedFilesWithStatus exactly: with
		// --no-renames Git reports a rename as D for its source plus A for its
		// destination, so selectors see either side of model movement.
		cmd := exec.Command("git", "diff", "--no-renames", "--name-status", "-z", base+"...HEAD", "--")
		cmd.Dir = root
		output, err := cmd.Output()
		if err != nil {
			t.Fatalf("git diff: %v", err)
		}
		fields := strings.Split(strings.TrimSuffix(string(output), "\x00"), "\x00")
		if len(fields) == 1 && fields[0] == "" {
			return []string{}, map[string]byte{}
		}
		if len(fields)%2 != 0 {
			t.Fatalf("malformed git diff name-status output: %#v", fields)
		}
		files := make([]string, 0, len(fields)/2)
		statuses := make(map[string]byte, len(fields)/2)
		for i := 0; i < len(fields); i += 2 {
			if len(fields[i]) != 1 {
				t.Fatalf("unexpected git status %q", fields[i])
			}
			files = append(files, fields[i+1])
			statuses[fields[i+1]] = fields[i][0]
		}
		return files, statuses
	}

	t.Run("deleted source path is selected", func(t *testing.T) {
		root, base := newRepo(t)
		if err := os.Remove(filepath.Join(root, filepath.FromSlash(oldPath))); err != nil {
			t.Fatal(err)
		}
		cmd := exec.Command("git", "add", "-A")
		cmd.Dir = root
		if output, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git add: %v\n%s", err, output)
		}
		cmd = exec.Command("git", "commit", "--quiet", "-m", "delete model")
		cmd.Dir = root
		if output, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git commit: %v\n%s", err, output)
		}
		files, statuses := changedPaths(t, root, base)
		if statuses[oldPath] != 'D' {
			t.Fatalf("Git did not report deletion status for %q: %#v", oldPath, statuses)
		}
		if !mustEvaluate(t, reg, nil, files, false)[gate] {
			t.Fatalf("deleted path %q did not select the model check: %#v", oldPath, files)
		}
	})

	t.Run("renamed source and destination are selected", func(t *testing.T) {
		root, base := newRepo(t)
		const newPath = "code/programs/python/scalar-affine-vm-experiment/neural-graph-vm-renamed.warrant"
		if err := os.MkdirAll(filepath.Join(root, filepath.Dir(newPath)), 0o755); err != nil {
			t.Fatal(err)
		}
		cmd := exec.Command("git", "mv", oldPath, newPath)
		cmd.Dir = root
		if output, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git mv: %v\n%s", err, output)
		}
		cmd = exec.Command("git", "commit", "--quiet", "-m", "rename model")
		cmd.Dir = root
		if output, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git commit: %v\n%s", err, output)
		}
		files, statuses := changedPaths(t, root, base)
		if statuses[oldPath] != 'D' || statuses[newPath] != 'A' {
			t.Fatalf("Git did not report rename as deletion plus addition: %#v", statuses)
		}
		if !mustEvaluate(t, reg, nil, files, false)[gate] {
			t.Fatalf("renamed model paths did not select the model check: %#v", files)
		}
	})
}

// Test the production selector with actual Git D/A paths for development inputs,
// rather than claiming one model-file rename covers every new helper boundary.
func TestNN59HelperDeletionAndRename(t *testing.T) {
	for _, input := range []string{"code/programs/python/scalar-affine-vm-experiment/scalar-affine-vm-experiment.warrant", "code/programs/python/scalar-affine-vm-experiment/release-descriptor.warrant", "code/programs/python/scalar-affine-vm-experiment/tests/validate_warrant.mjs", "code/programs/python/scalar-affine-vm-experiment/tests/warrant_admission.mjs", "code/programs/python/scalar-affine-vm-experiment/tests/test_warrant_admission.mjs", "code/programs/python/scalar-affine-vm-experiment/tests/validate_release_warrant.mjs", "code/programs/python/scalar-affine-vm-experiment/tests/release_warrant_admission.mjs", "code/programs/python/scalar-affine-vm-experiment/tests/test_release_warrant_admission.mjs"} {
		for _, rename := range []bool{false, true} {
			t.Run(input+map[bool]string{false: "-delete", true: "-rename"}[rename], func(t *testing.T) {
				root := t.TempDir()
				git := func(args ...string) string {
					t.Helper()
					c := exec.Command("git", args...)
					c.Dir = root
					b, e := c.CombinedOutput()
					if e != nil {
						t.Fatalf("git %v: %v %s", args, e, b)
					}
					return strings.TrimSpace(string(b))
				}
				git("init", "--quiet")
				git("config", "user.name", "NN59 test")
				git("config", "user.email", "nn61@example.invalid")
				path := filepath.Join(root, filepath.FromSlash(input))
				if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(path, []byte("export {};\n"), 0600); err != nil {
					t.Fatal(err)
				}
				git("add", input)
				git("commit", "--quiet", "-m", "base")
				base := git("rev-parse", "HEAD")
				if rename {
					git("mv", input, input+".moved")
				} else {
					git("rm", input)
				}
				git("commit", "--quiet", "-m", "change")
				files := strings.Split(git("diff", "--no-renames", "--name-only", base+"...HEAD", "--"), "\n")
				if !mustEvaluate(t, loadRealRegistry(t), nil, files, false)["torch-embedding-warrant-model"] {
					t.Fatalf("changed helper omitted model job: %v", files)
				}
			})
		}
	}
}

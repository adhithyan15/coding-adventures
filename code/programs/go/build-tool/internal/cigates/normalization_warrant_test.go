package cigates

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

func TestNormalizationWarrantModelSelection(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "torch-embedding-warrant-model"
	for _, path := range []string{
		"code/packages/python/ml-framework-torch/ml_framework_torch_normalization.warrant",
		"code/packages/python/ml-framework-torch/tools/check_normalization_models.mjs",
		"code/packages/python/ml-framework-torch/tools/normalization_model_contract.mjs",
		"code/packages/python/ml-framework-torch/tools/test_normalization_models.mjs",
		"code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs",
		"code/specs/NN60-torch-normalization-autograd.md",
		"code/specs/NN62-normalization-warrant-model-ci.md",
		"code/scripts/tests/test_normalization_warrant_ci_gate.py",
		"code/scripts/portfolio_checks.d/normalization-warrant-ci.json",
		"code/programs/go/build-tool/internal/cigates/normalization_warrant_test.go",
	} {
		t.Run(path, func(t *testing.T) {
			if !mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
				t.Fatal("normalization consumed input omitted the required model check")
			}
		})
	}
	for _, path := range []string{
		"code/packages/python/ml-framework-torch/src/ml_framework_torch/normalization.py",
		"code/packages/python/ml-framework-torch/tools/check_normalization_models.mjs.bak",
		"code/packages/python/ml-framework-torch/ml_framework_torch_normalization.warrant.draft",
	} {
		if mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
			t.Fatalf("unconsumed source or backup selected the model check: %s", path)
		}
	}
	if !mustEvaluate(t, reg, map[string]bool{"typescript/warrant-compiler": true}, nil, false)[gate] {
		t.Fatal("compiler change omitted model check")
	}
	if !mustEvaluate(t, reg, nil, nil, true)[gate] {
		t.Fatal("forced build omitted model check")
	}
}

// Match production's --no-renames Git boundary for a consumed non-Warrant input.
func TestNormalizationHelperDeletedAndRenamedGitPaths(t *testing.T) {
	reg := loadRealRegistry(t)
	const oldPath = "code/packages/python/ml-framework-torch/tools/normalization_model_contract.mjs"
	for _, rename := range []bool{false, true} {
		t.Run(map[bool]string{false: "deleted", true: "renamed"}[rename], func(t *testing.T) {
			root := t.TempDir()
			git := func(args ...string) string {
				t.Helper()
				cmd := exec.Command("git", args...)
				cmd.Dir = root
				out, err := cmd.CombinedOutput()
				if err != nil {
					t.Fatalf("git %v: %v: %s", args, err, out)
				}
				return strings.TrimSpace(string(out))
			}
			git("init", "--quiet")
			git("config", "user.name", "NN62 selector")
			git("config", "user.email", "nn62@example.invalid")
			full := filepath.Join(root, filepath.FromSlash(oldPath))
			if err := os.MkdirAll(filepath.Dir(full), 0755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(full, []byte("export const model = true;\n"), 0600); err != nil {
				t.Fatal(err)
			}
			git("add", oldPath)
			git("commit", "--quiet", "-m", "baseline helper")
			base := git("rev-parse", "HEAD")
			if rename {
				git("mv", oldPath, "unselected-helper.mjs")
			} else {
				git("rm", oldPath)
			}
			git("commit", "--quiet", "-m", "move consumed helper")
			fields := strings.Split(strings.TrimSuffix(git("diff", "--no-renames", "--name-status", "-z", base+"...HEAD", "--"), "\x00"), "\x00")
			if len(fields)%2 != 0 {
				t.Fatalf("malformed diff: %#v", fields)
			}
			files := []string{}
			deleted := false
			for i := 0; i < len(fields); i += 2 {
				files = append(files, fields[i+1])
				deleted = deleted || fields[i] == "D" && fields[i+1] == oldPath
			}
			if !deleted {
				t.Fatalf("missing consumed deletion: %#v", fields)
			}
			if !mustEvaluate(t, reg, map[string]bool{}, files, false)["torch-embedding-warrant-model"] {
				t.Fatal("real Git helper movement omitted model check")
			}
		})
	}
}

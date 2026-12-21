package cigates

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

// NN63 extends the existing model gate; a known-empty affected set is crucial:
// nil means unknown diff and deliberately selects every gate.
func TestTensorFlowWarrantConsumedInputs(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "torch-embedding-warrant-model"
	positive := []string{
		"code/packages/python/ml-framework-tf/ml_framework_tf.warrant",
		"code/packages/python/ml-framework-tf/tools/validate_warrant.mjs",
		"code/packages/python/ml-framework-tf/tools/tf_model_contract.mjs",
		"code/packages/python/ml-framework-tf/tests/test_warrant_model.mjs",
		"code/specs/NN55-tensorflow-embedding-autograd.md",
		"code/specs/NN63-tensorflow-warrant-model-ci.md",
		"code/scripts/tests/test_tf_warrant_ci_gate.py",
		"code/scripts/tests/test_ci_metadata_consumer_split.py",
		"code/programs/go/build-tool/internal/cigates/tf_warrant_ci_test.go",
	}
	for _, path := range positive {
		t.Run(path, func(t *testing.T) {
			if !mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
				t.Fatal("consumed TensorFlow input did not select existing model job")
			}
		})
	}
	for _, path := range []string{
		"code/packages/python/ml-framework-tf/src/ml_framework_tf/keras/layers.py",
		"code/packages/python/ml-framework-tf/ml_framework_tf.warrant.bak",
		"code/packages/python/ml-framework-tf/tools/validate_warrant.mjs.draft",
		"code/packages/python/ml-framework-tf/tools/tf_model_contract.mjs.bak",
		"code/packages/python/ml-framework-tf/tests/test_warrant_model.mjs.draft",
		"code/packages/python/ml-framework-keras/tools/validate_warrant.mjs",
		"README.md",
	} {
		t.Run(path, func(t *testing.T) {
			if mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
				t.Fatal("unconsumed ordinary source/backup/sibling selected model gate")
			}
		})
	}
	if !mustEvaluate(t, reg, map[string]bool{}, []string{}, true)[gate] {
		t.Fatal("forced run omitted existing model job")
	}
}

func TestTensorFlowWarrantConsumedHelperGitDeletionRename(t *testing.T) {
	reg := loadRealRegistry(t)
	const oldPath = "code/packages/python/ml-framework-tf/tools/tf_model_contract.mjs"
	for _, rename := range []bool{false, true} {
		t.Run(map[bool]string{false: "deleted", true: "renamed-to-unconsumed-backup"}[rename], func(t *testing.T) {
			root := t.TempDir()
			git := func(args ...string) string {
				t.Helper()
				command := exec.Command("git", args...)
				command.Dir = root
				output, err := command.CombinedOutput()
				if err != nil {
					t.Fatalf("git %v: %v: %s", args, err, output)
				}
				return strings.TrimSpace(string(output))
			}
			git("init", "--quiet")
			git("config", "user.name", "NN63 test")
			git("config", "user.email", "nn63@example.invalid")
			source := filepath.Join(root, filepath.FromSlash(oldPath))
			if err := os.MkdirAll(filepath.Dir(source), 0o700); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(source, []byte("export const helper = true;\n"), 0o600); err != nil {
				t.Fatal(err)
			}
			git("add", oldPath)
			git("commit", "--quiet", "-m", "baseline consumed helper")
			base := git("rev-parse", "HEAD")
			if rename {
				git("mv", oldPath, oldPath+".bak")
			} else if err := os.Remove(source); err != nil {
				t.Fatal(err)
			}
			git("add", "-A")
			git("commit", "--quiet", "-m", "remove consumed helper")
			// This is production's no-renames Git shape: a rename contributes
			// D(source)+A(destination), retaining the consumed deleted path.
			command := exec.Command("git", "diff", "--no-renames", "--name-status", "-z", base+"...HEAD", "--")
			command.Dir = root
			output, err := command.Output()
			if err != nil {
				t.Fatal(err)
			}
			fields := strings.Split(strings.TrimSuffix(string(output), "\x00"), "\x00")
			if len(fields)%2 != 0 {
				t.Fatal("malformed Git name-status output")
			}
			changed := []string{}
			oldDeleted := false
			for index := 0; index < len(fields); index += 2 {
				changed = append(changed, fields[index+1])
				if fields[index] == "D" && fields[index+1] == oldPath {
					oldDeleted = true
				}
			}
			if !oldDeleted {
				t.Fatal("real Git deletion of consumed helper was not observed")
			}
			if !mustEvaluate(t, reg, map[string]bool{}, changed, false)["torch-embedding-warrant-model"] {
				t.Fatal("actual deleted/renamed consumed helper omitted required model check")
			}
		})
	}
}

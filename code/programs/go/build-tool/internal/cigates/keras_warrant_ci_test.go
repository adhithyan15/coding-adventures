package cigates

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

// Only the command receives this attenuated environment: the caller and the
// process-global environment remain unchanged. Both fixture routes share the
// boundary; Dir alone cannot prevent inherited Git routing/configuration.
func kerasFixtureGitCommand(root string, ambient []string, args ...string) *exec.Cmd {
	local := []string{"-c", "core.hooksPath=" + os.DevNull, "-c", "protocol.allow=never"}
	command := exec.Command("git", append(local, args...)...)
	command.Dir = root
	environment := make([]string, 0, len(ambient)+8)
	for _, entry := range ambient {
		key, _, _ := strings.Cut(entry, "=")
		if !strings.HasPrefix(strings.ToUpper(key), "GIT_") {
			environment = append(environment, entry)
		}
	}
	command.Env = append(environment,
		"GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_SYSTEM="+os.DevNull,
		"GIT_CONFIG_GLOBAL="+os.DevNull, "GIT_ATTR_NOSYSTEM=1",
		"GIT_NO_REPLACE_OBJECTS=1", "GIT_NO_LAZY_FETCH=1",
		"GIT_TERMINAL_PROMPT=0", "GIT_CEILING_DIRECTORIES="+root,
	)
	return command
}

func TestKerasFixtureGitEnvironmentIsolation(t *testing.T) {
	root := t.TempDir()
	clean := []string{"PATH=/trusted/bin", "HOME=/owned/home", "HTTPS_PROXY=proxy.invalid", "SSL_CERT_FILE=/owned/ca", "GITHUB_ACTION=keep"}
	baseline := kerasFixtureGitCommand(root, clean, "status", "--porcelain")
	baselineNonGit := []string{}
	for _, entry := range baseline.Env {
		key, _, _ := strings.Cut(entry, "=")
		if !strings.HasPrefix(strings.ToUpper(key), "GIT_") {
			baselineNonGit = append(baselineNonGit, entry)
		}
	}
	if baseline.Dir != root || baseline.Process != nil || !reflect.DeepEqual(baselineNonGit, clean) {
		t.Fatal("clean pure-construction baseline failed; do not credit negative controls")
	}
	policies := map[string]string{
		"GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_SYSTEM": os.DevNull,
		"GIT_CONFIG_GLOBAL": os.DevNull, "GIT_ATTR_NOSYSTEM": "1",
		"GIT_NO_REPLACE_OBJECTS": "1", "GIT_NO_LAZY_FETCH": "1",
		"GIT_TERMINAL_PROMPT": "0", "GIT_CEILING_DIRECTORIES": root,
	}
	keys := []string{"GIT_DIR", "GIT_COMMON_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_CONFIG", "GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0", "GIT_CONFIG_PARAMETERS", "GIT_EXEC_PATH", "GIT_TEMPLATE_DIR", "GIT_SSH_COMMAND", "git_dir", "GiT_Config_Global", "GIT_CONFIG_SYSTEM", "GIT_NO_LAZY_FETCH"}
	for index := 0; index < 64; index++ {
		keys = append(keys, fmt.Sprintf("GIT_UNKNOWN_%d", index))
	}
	cases := [][]string{nil, {}, clean}
	for _, key := range keys {
		input := append([]string{}, clean...)
		input = append(input, key+"=inherited", key+"=duplicate")
		cases = append(cases, input)
	}
	for index, ambient := range cases {
		t.Run(fmt.Sprint(index), func(t *testing.T) {
			before := append([]string{}, ambient...)
			for _, args := range [][]string{{"init", "--quiet"}, {"diff", "--no-renames", "--name-status", "-z", "base...HEAD", "--"}} {
				command := kerasFixtureGitCommand(root, ambient, args...)
				if command.Dir != root || command.Process != nil || command.Env == nil || !reflect.DeepEqual(command.Args[len(command.Args)-len(args):], args) {
					t.Fatal("command must remain unstarted, explicit and bound to owned cwd/argv")
				}
				joined := strings.Join(command.Args, "\x00")
				for _, binding := range []string{"-c\x00core.hooksPath=" + os.DevNull, "-c\x00protocol.allow=never"} {
					if !strings.Contains(joined, binding) {
						t.Errorf("missing fixed local Git command policy: %q", binding)
					}
				}
				counts := map[string]int{}
				nonGit := []string{}
				for _, entry := range command.Env {
					key, value, _ := strings.Cut(entry, "=")
					upper := strings.ToUpper(key)
					if !strings.HasPrefix(upper, "GIT_") {
						nonGit = append(nonGit, entry)
						continue
					}
					want, allowed := policies[key]
					if !allowed || value != want {
						t.Errorf("inherited Git routing/config reached command environment: %s", key)
					}
					counts[key]++
				}
				for key := range policies {
					if counts[key] != 1 {
						t.Errorf("fixed Git policy must appear exactly once: %s", key)
					}
				}
				wantNonGit := []string{}
				for _, entry := range ambient {
					key, _, _ := strings.Cut(entry, "=")
					if !strings.HasPrefix(strings.ToUpper(key), "GIT_") {
						wantNonGit = append(wantNonGit, entry)
					}
				}
				if !reflect.DeepEqual(nonGit, wantNonGit) || !reflect.DeepEqual(append([]string{}, ambient...), before) {
					t.Fatal("non-Git data or caller-owned input was changed")
				}
			}
		})
	}
}

// NN64 extends the existing model gate; a known-empty affected set is crucial:
// nil means unknown diff and deliberately selects every gate.
func TestKerasWarrantConsumedInputs(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "torch-embedding-warrant-model"
	positive := []string{
		"code/packages/python/ml-framework-keras/ml_framework_keras.warrant",
		"code/packages/python/ml-framework-keras/tools/validate_embedding_model.mjs",
		"code/packages/python/ml-framework-keras/tools/embedding_model_contract.mjs",
		"code/packages/python/ml-framework-keras/tests/test_embedding_warrant.mjs",
		"code/specs/NN56-keras-embedding-autograd.md",
		"code/specs/NN64-keras-warrant-model-ci.md",
		"code/scripts/tests/test_keras_warrant_ci_gate.py",
		"code/programs/go/build-tool/internal/cigates/keras_warrant_ci_test.go",
		"code/scripts/portfolio_checks.d/keras-warrant-ci.json",
		"code/scripts/portfolio_checks.py",
	}
	for _, path := range positive {
		t.Run(path, func(t *testing.T) {
			if !mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)[gate] {
				t.Fatal("consumed Keras input did not select existing model job")
			}
		})
	}
	for _, path := range []string{
		"code/packages/python/ml-framework-keras/src/ml_framework_keras/layers.py",
		"code/packages/python/ml-framework-keras/ml_framework_keras.warrant.bak",
		"code/packages/python/ml-framework-keras/tools/validate_embedding_model.mjs.draft",
		"code/packages/python/ml-framework-keras/tools/embedding_model_contract.mjs.bak",
		"code/packages/python/ml-framework-keras/tests/test_embedding_warrant.mjs.draft",
		"code/packages/python/ml-framework-tf/src/ml_framework_tf/__init__.py",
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

// The TF validator is independently owned by the same shared model gate.
// This positive protects the consumed foreign path beside ordinary-source
// negative controls; no registry/planner edit is needed.
func TestKerasSharesGateWithConsumedTensorFlowValidator(t *testing.T) {
	reg := loadRealRegistry(t)
	if !mustEvaluate(t, reg, map[string]bool{}, []string{"code/packages/python/ml-framework-tf/tools/validate_warrant.mjs"}, false)["torch-embedding-warrant-model"] {
		t.Fatal("consumed foreign TensorFlow validator lost the shared model gate")
	}
}

func TestKerasWarrantConsumedHelperGitDeletionRename(t *testing.T) {
	reg := loadRealRegistry(t)
	const oldPath = "code/packages/python/ml-framework-keras/tools/embedding_model_contract.mjs"
	for _, rename := range []bool{false, true} {
		t.Run(map[bool]string{false: "deleted", true: "renamed-to-unconsumed-backup"}[rename], func(t *testing.T) {
			root := t.TempDir()
			git := func(args ...string) string {
				t.Helper()
				command := kerasFixtureGitCommand(root, os.Environ(), args...)
				output, err := command.CombinedOutput()
				if err != nil {
					t.Fatalf("git %v: %v: %s", args, err, output)
				}
				return strings.TrimSpace(string(output))
			}
			git("init", "--quiet")
			git("config", "user.name", "NN64 test")
			git("config", "user.email", "nn64@example.invalid")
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
			command := kerasFixtureGitCommand(root, os.Environ(), "diff", "--no-renames", "--name-status", "-z", base+"...HEAD", "--")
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

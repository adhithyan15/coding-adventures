package cigates

import "testing"

// The model validator reads the Warrant and its validator/spec inputs directly;
// those paths need their own required gate even though Python is not source-bound.
func TestTorchEmbeddingWarrantModelSelection(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "torch-embedding-warrant-model"
	for _, path := range []string{
		"code/packages/python/ml-framework-torch/models/embedding.warrant",
		"code/packages/python/ml-framework-torch/models/new-model.warrant",
		"code/specs/NN54-torch-embedding-bounded-warrant.md",
		"code/specs/NN57-torch-embedding-warrant-model-ci-gate.md",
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
	for _, path := range []string{
		"README.md",
		"code/packages/python/ml-framework-torch/src/ml_framework_torch/embedding.py",
		"code/packages/typescript/warrant-compiler/src/other.ts",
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

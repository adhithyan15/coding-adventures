package cigates

import "testing"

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

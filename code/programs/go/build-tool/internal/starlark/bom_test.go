package starlark

import (
	"os"
	"path/filepath"
	"testing"
)

// A byte order mark is not part of the program: the file it starts evaluates as
// it would without it.
func TestAByteOrderMarkDoesNotStopEvaluation(t *testing.T) {
	root := t.TempDir()
	file := filepath.Join(root, "BUILD")
	content := utf8BOM + "_targets = [{\"rule\": \"go_library\", \"name\": \"x\"}]\n"
	if err := os.WriteFile(file, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
	result, err := EvaluateBuildFile(file, root, root, BuildContext("linux", "amd64", 1, false, root))
	if err != nil || len(result.Targets) != 1 {
		t.Fatalf("result %+v, error %v", result, err)
	}
}

package pilot

import (
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// CWE-22 (path traversal): what a pack may add to a "dep:" action lies under a
// directory the declaration names, and a file beside the packages names none.
func TestCWE22_ADependencyAddsOnlyUnderANamedDirectory(t *testing.T) {
	declared := kp.Declared{Name: "dep:x", Inputs: []string{"../tsconfig.base.json", "../../shared.json",
		"../x/tsconfig.json", "../../typescript/tsconfig.base.json", "../y/sub/a.json", "..//z.json"}}
	with := func(added string) []string { return append(append([]string(nil), declared.Inputs...), added) }
	for _, good := range []string{"../x/src/index.ts", "../x/package.json"} {
		if !declaredInputs(declared, with(good)) {
			t.Error("refused", good)
		}
	}
	for _, bad := range []string{"../evil.ts", "../evil/src/index.ts", "../../evil.ts", "../x", "../x-evil/a.ts",
		"../x/../evil.ts", "../x/*.ts", "src/a.ts",
		"../../typescript/evil.ts", "../../typescript/evil/src/index.ts", "../y/sub/b.ts", "../y/b.ts"} {
		if declaredInputs(declared, with(bad)) {
			t.Error("accepted", bad)
		}
	}
}

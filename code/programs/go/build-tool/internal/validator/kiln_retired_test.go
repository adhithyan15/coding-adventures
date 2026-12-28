package validator

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

const retiredRoot = "code/packages/typescript/demo"

const retiredMarker = `{"schema":"kiln-owner/1","package":"typescript/demo","state":"retired",` +
	`"required_actions":["unit"],"removed_actions":[]}`

// buildless is a repository with one TypeScript package and no BUILD file,
// plus whatever marker the case states ("" for none).
func buildless(t *testing.T, marker string) string {
	t.Helper()
	root := t.TempDir()
	writeFile(t, filepath.Join(root, retiredRoot, "src/index.ts"), "export const x = 1;\n")
	if marker != "" {
		writeFile(t, filepath.Join(root, "code/kiln/owners/typescript/demo.json"), marker)
	}
	return root
}

func orphanRefused(t *testing.T, name, root, code string) {
	t.Helper()
	err := ValidateNoOrphanPackageRoots(root)
	if err == nil || !strings.Contains(err.Error(), code) || !strings.Contains(err.Error(), retiredRoot) {
		t.Errorf("%s: want %s for %s, got %v", name, code, retiredRoot, err)
	}
}

func TestARetiredPackageNeedsNoBuild(t *testing.T) {
	if err := ValidateNoOrphanPackageRoots(buildless(t, retiredMarker)); err != nil {
		t.Fatal(err)
	}
}

// KILN22 section 11, slice 5: "unmarked and BUILD-less fails", and so does
// every marker that does not plainly say "retired" about this package.
func TestOnlyARetiredMarkerExcusesAMissingBuild(t *testing.T) {
	edit := func(old, new string) string { return strings.Replace(retiredMarker, old, new, 1) }
	for name, marker := range map[string]string{
		"unmarked":          "",
		"shadow":            edit(`"state":"retired"`, `"state":"shadow"`),
		"native":            edit(`"state":"retired"`, `"state":"native"`),
		"another package":   edit(`"typescript/demo"`, `"typescript/other"`),
		"another schema":    edit(`kiln-owner/1`, `kiln-owner/2`),
		"spelled otherwise": edit(`"state":`, `"State":`),
		"a repeated state":  edit(`"state":"retired"`, `"state":"shadow","state":"retired"`),
		"a state not text":  edit(`"state":"retired"`, `"state":["retired"]`),
		"trailing data":     retiredMarker + " {}",
		"not an object":     `["retired"]`,
		"cut short":         `{"schema":"kiln-owner/1"`,
		"too large":         retiredMarker + strings.Repeat(" ", maxKilnMarkerBytes),
	} {
		orphanRefused(t, name, buildless(t, marker), "ORPHAN_PACKAGE_ROOT_UNLISTED")
	}
}

// A retired package has no BUILD file of any kind, so an empty one is not
// excused.
func TestARetiredMarkerDoesNotExcuseAnEmptyBuild(t *testing.T) {
	root := buildless(t, retiredMarker)
	writeFile(t, filepath.Join(root, retiredRoot, "BUILD"), "# nothing\n")
	orphanRefused(t, "empty BUILD", root, "ORPHAN_PACKAGE_ROOT_EMPTY_BUILD")
}

func TestALinkedMarkerOrOwnersDirectoryIsNotRead(t *testing.T) {
	for _, linked := range []string{"code/kiln/owners/typescript/demo.json", "code/kiln/owners/typescript"} {
		outside := buildless(t, retiredMarker)
		root := buildless(t, "")
		path := filepath.Join(root, filepath.FromSlash(linked))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.Symlink(filepath.Join(outside, filepath.FromSlash(linked)), path); err != nil {
			t.Skipf("symlinks unavailable: %v", err)
		}
		orphanRefused(t, "linked "+linked, root, "ORPHAN_PACKAGE_ROOT_UNLISTED")
	}
}

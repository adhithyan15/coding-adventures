package main

// A run writes into the checkout, and a pull request chooses what is already
// at the names it writes. These run the whole tool against committed links
// that point outside the repository.

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestRunDoesNotWriteThroughCommittedLinks(t *testing.T) {
	const cacheName = ".build-cache.json"
	build := []string{"-force"}
	emit := func(root string) []string {
		return []string{"-force", "-emit-plan", filepath.Join(root, "build-plan.json")}
	}
	for _, c := range []struct {
		planted string
		args    func(root string) []string
		succeed bool
		output  string // what the run must print
	}{
		// The old temporary names are now just other files.
		{cacheName + ".tmp", func(string) []string { return build }, true, ""},
		{"build-plan.json.tmp", emit, true, ""},
		// A link where the file itself goes is named and left alone. The
		// cache is optional; a plan that cannot be written is an error.
		{cacheName, func(string) []string { return build }, true, cacheName + ": refusing to replace it"},
		{"build-plan.json", emit, false, "build-plan.json: refusing to replace it"},
	} {
		t.Run(c.planted, func(t *testing.T) {
			outside := filepath.Join(t.TempDir(), "outside")
			if err := os.WriteFile(outside, []byte("{}"), 0o644); err != nil {
				t.Fatal(err)
			}
			root := fixtureRepo(t, map[string]string{
				"code/packages/python/demo/BUILD": "echo hi\n",
				// A plan is only emitted with a CI gate registry to hand.
				"code/specs/data/ci-gates.json": `{"schema_version":1,"gates":{"demo":{"description":"d","packages":["python/demo"]}}}`,
			})
			planted := filepath.Join(root, c.planted)
			if err := os.Symlink(outside, planted); err != nil {
				t.Skipf("cannot create a symlink here: %v", err)
			}
			err, out := runBounded(t, append([]string{"-root", root}, c.args(root)...)...)
			if (err == nil) != c.succeed || !strings.Contains(out, c.output) {
				t.Fatalf("succeed=%v, output %q: got %v\n%.2000s", c.succeed, c.output, err, out)
			}
			if got, err := os.ReadFile(outside); err != nil || string(got) != "{}" {
				t.Errorf("the link was written through: %q, %v", got, err)
			}
			if info, err := os.Lstat(planted); err != nil || info.Mode()&os.ModeSymlink == 0 {
				t.Errorf("the link was disturbed: %v, %v", info, err)
			}
		})
	}
}

// The control: with nothing planted, a run saves the cache and the next one
// reads it.
func TestRunSavesAndReloadsItsCache(t *testing.T) {
	root := fixtureRepo(t, map[string]string{"code/packages/python/demo/BUILD": "echo hi\n"})
	path := filepath.Join(root, ".build-cache.json")
	for _, run := range []string{"first", "second"} {
		err, out := runBounded(t, "-root", root, "-force")
		if err != nil || strings.Contains(out, "build cache") || strings.Contains(out, "save cache") {
			t.Fatalf("%s run: %v\n%s", run, err, out)
		}
		saved, err := os.ReadFile(path)
		if err != nil || !strings.Contains(string(saved), `"python/demo"`) {
			t.Fatalf("%s run saved %q, %v", run, saved, err)
		}
	}
}

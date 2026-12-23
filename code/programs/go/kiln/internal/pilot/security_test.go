package pilot

// Planted controls for the faults the security review of slice 1d found in the
// core.

import (
	"io"
	"strconv"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// Only Windows gets anything of the host's environment.
func TestHostVariablesAreForWindowsOnly(t *testing.T) {
	for os, want := range map[string]bool{"windows": true, "linux": false, "darwin": false, "": false} {
		env := environment(Config{OS: os, Getenv: func(string) string { return "v" }},
			tools{paths: map[string]string{}}, "t", kp.Action{Kind: kp.Exec})
		for _, name := range alwaysPass {
			if got := strings.Contains(strings.Join(env, "\n"), name+"="); got != want {
				t.Error(os, name, got)
			}
		}
	}
}

// An output that was staged would be "written" without the action doing
// anything.
func TestAStagedOutputIsRefused(t *testing.T) {
	d := actions()
	d["test"]["outputs"] = []string{"m"}
	w := newWorld(d, fakePack{})
	w.runner.act["test"] = nil
	r, err := w.run()
	if err == nil || !strings.Contains(err.Error(), "already staged") {
		t.Fatal(r.Passed, codes(r), err)
	}
}

// A link that goes through another link leads somewhere its text does not say.
func TestLinksThroughLinksAreRefused(t *testing.T) {
	tree := map[string]Entry{"d/b": {Kind: Link, Target: "../e/f"}, "d/self": {Kind: Link, Target: "self"}}
	for name, target := range map[string]string{"d/a": "b/../x", "d/c": "b", "d/e": "./b/y", "d/self": "self", "d/u": "../../up"} {
		if linkStays(name, target, tree) {
			t.Error("kept " + name + " -> " + target)
		}
	}
	for name, target := range map[string]string{"node_modules/.bin/tsc": "../typescript/bin/tsc", "n/@s/p": "../../p"} {
		if !linkStays(name, target, tree) {
			t.Error("refused " + name + " -> " + target)
		}
	}
	w := newWorld(actions(), fakePack{})
	w.runner.act["test"] = func(d *memDir, _ Command) (Output, error) {
		d.put(root+"out/r", "report")
		d.entries[root+"out/s"] = Entry{Kind: Link, Target: "r"}
		return Output{}, nil
	}
	w.runner.act["get"] = func(d *memDir, _ Command) (Output, error) {
		d.put(root+"deps/x", "x")
		d.entries[root+"deps/b"] = Entry{Kind: Link, Target: "x"}
		d.entries[root+"deps/a"] = Entry{Kind: Link, Target: "b/../x"}
		return Output{}, nil
	}
	if r, err := w.run(); err == nil && r.Passed {
		t.Fatal("passed with a link through a link")
	}
}

type counting struct {
	memFiles
	opened *int
}

func (c counting) Open(name string) (io.ReadCloser, error) {
	if strings.Contains(name, "kiln-") {
		*c.opened++
	}
	return c.memFiles.Open(name)
}

// The limits hold while the log is read, not after all of it is in memory.
func TestTheLogIsBoundedWhileItIsRead(t *testing.T) {
	for name, c := range map[string]struct {
		shards, size, most int
		want               string
	}{
		"too much history": {shards: 40, size: maxShard - 1, most: maxHistory/(maxShard-1) + 1, want: "larger than"},
		"one large shard":  {shards: 3, size: maxShard + 1, most: 1, want: "larger than"},
		"too many shards":  {shards: maxShards + 100, size: 1, most: maxShards, want: "more shards"},
	} {
		w := newWorld(actions(), fakePack{})
		text := strings.Repeat("x", c.size)
		for i := 0; i < c.shards; i++ {
			w.files.files[root+"CHANGELOG.d/kiln-"+strconv.Itoa(100000+i)+".json"] = text
		}
		opened := 0
		w.config.Entries, w.config.Texts = w.files, counting{w.files, &opened}
		_, err := Run(t.Context(), w.config)
		if err == nil || !strings.Contains(err.Error(), c.want) || opened > c.most {
			t.Error(name, opened, err)
		}
	}
}

// The report does not let a reader think the actions were cut off the network.
func TestTheReportSaysWhatIsNotEnforced(t *testing.T) {
	w := newWorld(actions(), fakePack{})
	r, err := w.run()
	if err != nil || r.NetworkIsolation != "not-enforced" || r.Files != "git" ||
		!strings.Contains(strings.Join(w.report.info, "\n"), "network isolation is not enforced") {
		t.Fatal(r.NetworkIsolation, r.Files, err)
	}
}

// A fetch has the network, so it is handed nothing another action made.
func TestAFetchUsesNoOtherAction(t *testing.T) {
	declared := actions()
	declared["more"] = action("fetch", []string{"m"}, []string{"get"}, []string{"more/x"}, nil)
	w := newWorld(declared, fakePack{})
	if _, err := w.run(); err == nil || !strings.Contains(err.Error(), "a fetch uses no other action") {
		t.Fatal(err)
	}
}

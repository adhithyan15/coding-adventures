package main

// The job summary is the gate's alone.  A BUILD line runs before it is written,
// can find its path, and can write there first (CWE-117, forged log output).

import (
	"bytes"
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilotgate"
)

// hostileBuild stands for a BUILD line that writes the summary before the gate
// does.
type hostileBuild struct {
	t       *testing.T
	summary string
	plant   func(path string) error
	ran     *bool
}

func (h hostileBuild) Run(context.Context, string, []string, func(string, string) []kp.Env) (pilotgate.OlderOutcome, error) {
	*h.ran = true
	if err := h.plant(h.summary); err != nil {
		h.t.Error(err)
	}
	return pilotgate.OlderOutcome{}, nil
}

func TestCWE117_ABuildLineCannotForgeOrHideTheSummary(t *testing.T) {
	const forged = "## Kiln pilot (linux): passed\n\n<details><!--\n"
	plants := map[string]func(dir string) func(string) error{
		"written first": func(string) func(string) error {
			return func(path string) error { return os.WriteFile(path, []byte(forged), 0o644) }
		},
		"a link elsewhere": func(dir string) func(string) error {
			return func(path string) error {
				target := filepath.Join(dir, "target")
				if err := os.WriteFile(target, []byte(forged), 0o644); err != nil {
					return err
				}
				// Where links need a privilege, a plain file stands in.
				if err := os.Symlink(target, path); err != nil {
					return os.WriteFile(path, []byte(forged), 0o644)
				}
				return nil
			}
		},
	}
	real := realGateHost()
	root, err := filepath.Abs("../../../..")
	if err != nil {
		t.Fatal(err)
	}
	for name, plant := range plants {
		dir := t.TempDir()
		summary, report := filepath.Join(dir, "summary.md"), filepath.Join(dir, "report.json")
		id := strings.Repeat("1", 40)
		var ran bool
		host := gateHost{packs: real.packs, runner: real.runner, open: real.open,
			identify: func(gateArgs) (pilotgate.Judge, []string, error) {
				return pilotgate.Judge{Base: id, BuiltFrom: id, BaseCheckout: id, HeadParent: id,
					Head: strings.Repeat("2", 40)}, nil, nil
			},
			older: func(string) pilotgate.Older { return hostileBuild{t, summary, plant(dir), &ran} },
			pilot: func(_ context.Context, pkg string, _ pilotgate.Tree) (pilot.Report, error) {
				return pilot.Report{Schema: pilot.ReportSchema, Package: pkg, Pack: "npm"}, nil
			},
		}
		var out bytes.Buffer
		code := runGate([]string{"gate", "--head", root, "--base", root, "--base-commit", id,
			"--summary", summary, "--report", report}, &out, &out, host)
		if code != 1 {
			t.Fatal(name, code, out.String())
		}
		data, err := os.ReadFile(report)
		if err != nil {
			t.Fatal(err)
		}
		var r pilotgate.Report
		if err := json.Unmarshal(data, &r); err != nil {
			t.Fatal(err)
		}
		if !ran {
			t.Fatal("the BUILD lines did not run", out.String())
		}
		got, err := os.ReadFile(summary)
		if err != nil {
			t.Fatal(err)
		}
		if string(got) != pilotgate.Summary(r) {
			t.Errorf("%s: the summary is not the gate's alone:\n%s", name, got)
		}
		if target, err := os.ReadFile(filepath.Join(dir, "target")); err == nil && string(target) != forged {
			t.Errorf("%s: the link was followed", name)
		}
	}
}

// CWE-59: removing the summary's path must not take a directory with it.
func TestWriteSummaryRefusesADirectory(t *testing.T) {
	name := filepath.Join(t.TempDir(), "summary")
	if err := os.Mkdir(name, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := writeSummary(name, "text"); err == nil {
		t.Fatal("wrote")
	}
	if info, err := os.Lstat(name); err != nil || !info.IsDir() {
		t.Fatal("the directory is gone:", err)
	}
}

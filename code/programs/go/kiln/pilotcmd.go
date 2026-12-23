// The `kiln pilot` command (KILN22).  This is the pilot's one wiring file: the
// only place that constructs its real services (tracked files from git or a
// plain folder, temporary trees, processes, the host environment and the
// console).  The core in internal/pilot sees interfaces only.  The language
// packs are listed in pilotpacks.go.
//
// hand-written mirror of the planned VER38 Warrant host contracts; to be
// replaced by generated interfaces.
package main

import (
	"context"
	"encoding/json"
	"io"
	"os"
	"path/filepath"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilothost"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

const pilotUsage = "usage: kiln pilot run <language>/<package> --no-skip [--root DIR] [--report FILE]"

// pilotArgs is the parsed command line.
type pilotArgs struct {
	pkg, root, report string
	noSkip            bool
}

func parsePilot(args []string) (pilotArgs, bool) {
	a := pilotArgs{root: "."}
	if len(args) < 2 || args[0] != "run" {
		return a, false
	}
	a.pkg = args[1]
	for i := 2; i < len(args); i++ {
		switch {
		case args[i] == "--no-skip":
			a.noSkip = true
		case args[i] == "--root" && i+1 < len(args):
			i++
			a.root = args[i]
		case args[i] == "--report" && i+1 < len(args):
			i++
			a.report = args[i]
		default:
			return a, false
		}
	}
	return a, true
}

// console is the pilot's HostReport on two writers, following the host-report
// contract: one call is one line, every line has a fixed prefix (so none can be
// read as a CI workflow command or a test result), and control characters,
// line breaks and direction overrides are written as escapes.  Head code's
// output reaches this log.
type console struct{ out, err io.Writer }

const (
	infoPrefix    = "kiln pilot: "
	problemPrefix = "kiln pilot problem: "
	maxLine       = 8192
)

func escapeLine(s string) string {
	const digits = "0123456789abcdef"
	var b strings.Builder
	for _, r := range s {
		control := r < 0x20 || (r >= 0x7f && r <= 0x9f) || r == 0x2028 || r == 0x2029 ||
			r == 0x061c || r == 0x200e || r == 0x200f || (r >= 0x202a && r <= 0x202e) || (r >= 0x2066 && r <= 0x2069)
		var next string
		switch {
		case r == '\\':
			next = `\\`
		case control:
			next = `\u` + string([]byte{digits[r>>12&15], digits[r>>8&15], digits[r>>4&15], digits[r&15]})
		default:
			next = string(r)
		}
		if b.Len()+len(next) > maxLine {
			b.WriteString(" [truncated]")
			break
		}
		b.WriteString(next)
	}
	// The legacy CI command marker is recognised anywhere in a line.
	return strings.ReplaceAll(b.String(), "##[", `#\u0023[`)
}

func (c console) Info(line string) error {
	_, err := io.WriteString(c.out, infoPrefix+escapeLine(line)+"\n")
	return err
}

func (c console) Problem(line string) error {
	_, err := io.WriteString(c.err, problemPrefix+escapeLine(line)+"\n")
	return err
}

// runPilot is `kiln pilot run`.  It exits 0 only if every action passed.
func runPilot(args []string, stdout, stderr io.Writer) int {
	return runPilotWith(args, stdout, stderr, pilotPacks(), pilothost.NewRunner())
}

// runPilotWith is runPilot with the packs and process runner injected.
func runPilotWith(args []string, stdout, stderr io.Writer, packs []kp.Pack, runner pilot.Runner) int {
	out := console{stdout, stderr}
	a, ok := parsePilot(args)
	if !ok {
		_ = out.Problem(pilotUsage)
		return 2
	}
	if !a.noSkip {
		_ = out.Problem("skipping is not implemented; pass --no-skip to run everything")
		return 2
	}
	fail := func(err error) int {
		_ = out.Problem(err.Error())
		return 1
	}
	root, err := filepath.Abs(a.root)
	if err != nil {
		return fail(err)
	}
	// Tracked files when there is a repository; otherwise the folder itself.
	var files source.Source = source.NewFolder(root)
	if _, err := os.Stat(filepath.Join(root, ".git")); err == nil {
		files = source.NewGit(root)
	}
	trees, err := pilothost.NewTrees("")
	if err != nil {
		return fail(err)
	}
	defer func() { _ = trees.Close() }()
	report, err := pilot.Run(context.Background(), pilot.Config{
		Package: a.pkg, Packs: packs, Entries: files, Texts: files, Trees: trees, Runner: runner,
		Report: out, Getenv: os.Getenv,
	})
	if err != nil {
		return fail(err)
	}
	if a.report != "" {
		data, err := json.MarshalIndent(report, "", "  ")
		if err != nil {
			return fail(err)
		}
		if err := os.WriteFile(a.report, append(data, '\n'), 0o644); err != nil {
			return fail(err)
		}
	}
	if !report.Passed {
		_ = out.Problem(a.pkg + " FAILED")
		return 1
	}
	_ = out.Info(a.pkg + " passed")
	return 0
}

// `kiln pilot validate` and `kiln pilot gate` (KILN22 sections 8.2 and 9; the
// `history` subcommand is in pilothistorycmd.go):
// the wiring of internal/pilotgate.  This is the CI job's gate script.  The
// job builds it from the BASE commit and points it at both checkouts:
//
//	kiln pilot gate --head head --base base --base-commit <sha> \
//	    --summary "$GITHUB_STEP_SUMMARY" --report report.json
//
// What it opens: the two checkouts, git in each (commit ids and the changed
// paths), the files named on the command line, temporary trees and the
// processes the declared actions and the BUILD lines start.
//
// hand-written mirror of the planned VER38 Warrant host contracts; to be
// replaced by generated interfaces.
package main

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"runtime/debug"
	"strconv"
	"strings"
	"time"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilotgate"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilothost"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

const gateUsage = "usage: kiln pilot <validate|gate|history> --head DIR --base DIR --base-commit SHA [--bootstrap]" +
	" [--engine-output FILE] [--summary FILE] [--report FILE] [--repository OWNER/NAME]"

type gateArgs struct {
	command, head, base, baseCommit, engineOutput, summary, report, repository string
	bootstrap                                                                  bool
}

func parseGate(args []string) (gateArgs, bool) {
	a := gateArgs{}
	if len(args) == 0 || (args[0] != "validate" && args[0] != "gate" && args[0] != "history") {
		return a, false
	}
	a.command = args[0]
	values := map[string]*string{"--head": &a.head, "--base": &a.base, "--base-commit": &a.baseCommit,
		"--engine-output": &a.engineOutput, "--summary": &a.summary, "--report": &a.report,
		"--repository": &a.repository}
	for i := 1; i < len(args); i++ {
		if args[i] == "--bootstrap" {
			a.bootstrap = true
			continue
		}
		to, ok := values[args[i]]
		if !ok || i+1 == len(args) || *to != "" {
			return a, false
		}
		i++
		*to = args[i]
	}
	return a, a.head != "" && a.base != "" && a.baseCommit != ""
}

// gateHost is what the command takes from the machine, so that a test can
// stand in for the repositories.
type gateHost struct {
	packs  []kp.Pack
	runner pilot.Runner
	// open gives a checkout's tracked files.
	open func(dir string) pilotgate.Tree
	// identify fills in where the judge and the trees came from, and lists
	// the paths that differ.
	identify func(a gateArgs) (pilotgate.Judge, []string, error)
	older    func(headRoot string) pilotgate.Older
	// pilot, when set, stands in for running the declared actions.
	pilot pilotgate.Pilot
	// What only the history command uses: the record of earlier runs of a
	// repository, the variable holding its token, and the time.
	history func(repository, token string) (pilotgate.History, error)
	getenv  func(string) string
	now     func() time.Time
}

func realGateHost() gateHost {
	return gateHost{packs: pilotPacks(), runner: pilothost.NewRunner(),
		open:     func(dir string) pilotgate.Tree { return source.NewGit(dir) },
		identify: identify,
		older:    func(root string) pilotgate.Older { return pilothost.Older{Root: root} },
		history:  githubHistory,
		getenv:   os.Getenv,
		now:      time.Now,
	}
}

// builtFrom is the commit the Go toolchain stamped into this program.  A dirty
// work tree is marked, so it matches no commit.
func builtFrom() string {
	info, ok := debug.ReadBuildInfo()
	if !ok {
		return ""
	}
	revision, dirty := "", ""
	for _, s := range info.Settings {
		switch s.Key {
		case "vcs.revision":
			revision = s.Value
		case "vcs.modified":
			if s.Value == "true" {
				dirty = "-dirty"
			}
		}
	}
	return revision + dirty
}

func gitLine(dir string, args ...string) (string, error) {
	out, err := source.NewGit(dir).Output(args...)
	return strings.TrimSpace(string(out)), err
}

func identify(a gateArgs) (pilotgate.Judge, []string, error) {
	j := pilotgate.Judge{Base: a.baseCommit, BuiltFrom: builtFrom(), Bootstrap: a.bootstrap}
	var err error
	if j.BaseCheckout, err = gitLine(a.base, "rev-parse", "HEAD"); err != nil {
		return j, nil, err
	}
	if j.Head, err = gitLine(a.head, "rev-parse", "HEAD"); err != nil {
		return j, nil, err
	}
	if j.HeadParent, err = gitLine(a.head, "rev-parse", "HEAD^1"); err != nil {
		return j, nil, err
	}
	// The ids are checked before one reaches a command line.
	if !isCommit(j.Base) {
		return j, nil, errors.New("--base-commit is not a full commit id")
	}
	out, err := source.NewGit(a.head).Output("diff", "--name-only", "--no-renames", "-z", j.Base, j.Head, "--")
	if err != nil {
		return j, nil, err
	}
	var changed []string
	for _, f := range strings.Split(string(out), "\x00") {
		if f != "" {
			changed = append(changed, f)
		}
	}
	return j, changed, nil
}

func isCommit(s string) bool {
	return len(s) == 40 && strings.Trim(s, "0123456789abcdef") == ""
}

// writeSummary makes the file hold the gate's text and nothing else.  By now
// the BUILD lines have run, and one can find the summary's path (in this
// process's command line) and write there first: an unclosed HTML comment would
// hide everything appended after it.  The name is removed, so a link planted
// there is not followed, and then created anew.  A process that outlives this
// one can still write to it afterwards (KILN22 section 9.1).
func writeSummary(name, text string) error {
	// os.Remove takes an empty directory too, which is not this file.
	if info, err := os.Lstat(name); err == nil && info.IsDir() {
		return errors.New("--summary names a directory")
	}
	if err := os.Remove(name); err != nil && !errors.Is(err, fs.ErrNotExist) {
		return err
	}
	f, err := os.OpenFile(name, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o644)
	if err != nil {
		return err
	}
	_, err = io.WriteString(f, text)
	return errors.Join(err, f.Close())
}

// appendFile adds to a file the CI service reads.  Only for a file written
// before any code of the change runs.
func appendFile(name, text string) error {
	f, err := os.OpenFile(name, os.O_WRONLY|os.O_APPEND|os.O_CREATE, 0o644)
	if err != nil {
		return err
	}
	_, err = io.WriteString(f, text)
	return errors.Join(err, f.Close())
}

// runGate is `kiln pilot validate` and `kiln pilot gate`.  It exits 0 only on
// a pass.
func runGate(args []string, stdout, stderr io.Writer, host gateHost) int {
	out := console{stdout, stderr}
	a, ok := parseGate(args)
	if !ok {
		_ = out.Problem(gateUsage)
		return 2
	}
	fail := func(err error) int {
		_ = out.Problem(err.Error())
		return 1
	}
	if a.report != "" {
		if err := clearReport(a.report); err != nil {
			return fail(err)
		}
	}
	headRoot, err := filepath.Abs(a.head)
	if err != nil {
		return fail(err)
	}
	baseRoot, err := filepath.Abs(a.base)
	if err != nil {
		return fail(err)
	}
	a.head, a.base = headRoot, baseRoot
	judge, changed, err := host.identify(a)
	if err != nil {
		return fail(err)
	}
	config := pilotgate.Config{
		Input: pilotgate.Input{Head: host.open(a.head), Base: host.open(a.base), Packs: host.packs, Changed: changed},
		Judge: judge, OS: runtime.GOOS, Older: host.older(a.head),
	}
	if a.command == "history" {
		return historyOnly(a, config, host, out)
	}
	// Neither of these can read the history, so a retirement is accepted only
	// when head wires the job that does (KILN22 section 11, slice 5b).
	config.Retirement = pilotgate.DeferToHistoryJob(config.Head)
	if a.command == "validate" {
		return validateOnly(a, config, out)
	}

	trees, err := pilothost.NewTrees("")
	if err != nil {
		return fail(err)
	}
	defer func() { _ = trees.Close() }()
	config.Pilot = func(ctx context.Context, pkg string, files pilotgate.Tree) (pilot.Report, error) {
		return pilot.Run(ctx, pilot.Config{
			Package: pkg, Packs: host.packs, Entries: files, Texts: files, Trees: trees, Runner: host.runner,
			Report: out, Getenv: os.Getenv, OS: runtime.GOOS, Files: "git",
		})
	}
	if host.pilot != nil {
		config.Pilot = host.pilot
	}
	report, err := pilotgate.Run(context.Background(), config)
	if err != nil {
		report.Passed = false
		report.Failures = append(report.Failures, kp.Failure{Code: "gate-error", Detail: err.Error()})
	}
	announce(out, report)
	// The verdict is decided; writing it down can only turn a pass into a
	// failure.
	code := 0
	if !report.Passed {
		code = 1
	}
	if a.summary != "" {
		if err := writeSummary(a.summary, pilotgate.Summary(report)); err != nil {
			code = fail(err)
		}
	}
	if a.report != "" {
		data, err := json.MarshalIndent(report, "", "  ")
		if err == nil {
			err = writeReport(a.report, append(data, '\n'))
		}
		if err != nil {
			code = fail(err)
		}
	}
	return code
}

// announce puts the verdict in the job's log.
func announce(out console, r pilotgate.Report) {
	_ = out.Info("judge built from base commit " + r.Base + " (bootstrap: " + strconv.FormatBool(r.Bootstrap) + ")")
	for _, p := range r.Packages {
		announceStale(out, p.PackagePlan)
		for _, f := range p.Comparison.Findings {
			_ = out.Problem("finding: " + f)
		}
		if p.Comparison.Tail != "" {
			for _, line := range strings.Split(p.Comparison.Tail, "\n") {
				_ = out.Problem("  | " + line)
			}
		}
	}
	for _, f := range r.Failures {
		_ = out.Problem("FAIL " + f.Code + ": " + f.Detail)
	}
	if r.Passed {
		_ = out.Info("the pilot gate passed")
	} else {
		_ = out.Problem("the pilot gate FAILED")
	}
}

// announceStale says which retired names no test has any more.
func announceStale(out console, p pilotgate.PackagePlan) {
	for _, name := range p.StaleRetired {
		_ = out.Info("INFO stale-entry: " + p.Name + " retires a test it no longer declares: " + name)
	}
}

// validateOnly runs no code of the change at all.
func validateOnly(a gateArgs, config pilotgate.Config, out console) int {
	failures := config.Judge.Check(config.Base)
	engine := true
	if len(failures) == 0 {
		v, err := pilotgate.Validate(config.Input)
		if err != nil {
			_ = out.Problem(err.Error())
			return 1
		}
		failures, engine = v.Failures, v.EngineChanged
		for _, p := range v.Packages {
			announceStale(out, p)
		}
	}
	if a.engineOutput != "" {
		if err := appendFile(a.engineOutput, "engine_changed="+strconv.FormatBool(engine)+"\n"); err != nil {
			_ = out.Problem(err.Error())
			return 1
		}
	}
	for _, f := range failures {
		_ = out.Problem("FAIL " + f.Code + ": " + f.Detail)
	}
	if len(failures) > 0 {
		return 1
	}
	_ = out.Info("validation passed; engine changed: " + strconv.FormatBool(engine))
	return 0
}

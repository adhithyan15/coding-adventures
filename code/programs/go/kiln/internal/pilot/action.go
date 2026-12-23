package pilot

import (
	"context"
	"errors"
	"path"
	"sort"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

const maxInputs = 4096

// Host variables every command gets if the host has them; Windows programs do
// not start without them.
var alwaysPass = [...]string{"SystemRoot", "SystemDrive", "windir", "ComSpec", "PATHEXT"}

// Host variables only a fetch gets.
var networkPass = [...]string{"HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "http_proxy", "https_proxy", "no_proxy"}

// tools is what the probes found.
type tools struct {
	paths    map[string]string // argv[0] name -> host path
	located  map[string]string // "{name}" -> path
	versions map[string]string
	roots    []string
}

// environment builds a command's environment from nothing.
func environment(c Config, t tools, tmp string, a kp.Action) []string {
	names := make([]string, 0, len(t.paths))
	for n := range t.paths {
		names = append(names, n)
	}
	sort.Strings(names)
	var dirs []string
	separator := ":"
	seen := map[string]bool{}
	for _, n := range names {
		p := t.paths[n]
		i := strings.LastIndexAny(p, `/\`)
		if i <= 0 || seen[p[:i]] {
			continue
		}
		if strings.Contains(p, `\`) {
			separator = ";"
		}
		seen[p[:i]] = true
		dirs = append(dirs, p[:i])
	}
	env := []string{"PATH=" + strings.Join(dirs, separator),
		"HOME=" + tmp, "USERPROFILE=" + tmp, "TMPDIR=" + tmp, "TMP=" + tmp, "TEMP=" + tmp,
		"LANG=C.UTF-8", "LC_ALL=C.UTF-8"}
	pass := func(name string) {
		if v := c.Getenv(name); v != "" {
			env = append(env, name+"="+v)
		}
	}
	for _, n := range alwaysPass {
		pass(n)
	}
	if a.Kind == kp.Fetch && a.Network {
		for _, n := range networkPass {
			pass(n)
		}
		for _, n := range a.PassEnv {
			pass(n)
		}
	}
	for _, e := range a.Env {
		env = append(env, e.Name+"="+e.Value)
	}
	return env
}

// expand resolves a tool name in argv[0] and "{name}" placeholders.
func expand(t tools, argv []string) ([]string, error) {
	out := make([]string, len(argv))
	for i, a := range argv {
		if i == 0 {
			p, ok := t.paths[a]
			if !ok {
				return nil, errors.New("unknown program " + a)
			}
			out[i] = p
			continue
		}
		if len(a) > 2 && a[0] == '{' && a[len(a)-1] == '}' {
			p, ok := t.located[a]
			if !ok {
				return nil, errors.New("unknown tool " + a)
			}
			a = p
		}
		out[i] = a
	}
	return out, nil
}

// probeTools finds each program once, locates scripts, and requires every
// version to equal its pin.
func probeTools(ctx context.Context, c Config, f kp.Fragment) (tools, error) {
	t := tools{paths: map[string]string{}, located: map[string]string{}, versions: map[string]string{}}
	dir, err := c.Trees.Create("probe")
	if err != nil {
		return t, err
	}
	line := func(argv []string) (string, error) {
		if len(argv) == 0 {
			return "", errors.New("an empty probe")
		}
		if _, ok := t.paths[argv[0]]; !ok {
			p, err := c.Runner.LookPath(argv[0])
			if err != nil {
				return "", err
			}
			t.paths[argv[0]] = p
		}
		full, err := expand(t, argv)
		if err != nil {
			return "", err
		}
		env := environment(c, t, dir.Tmp(), kp.Action{Kind: kp.Exec})
		out, err := c.Runner.Run(ctx, Command{Argv: full, Dir: dir.Tmp(), Env: env})
		if err != nil {
			return "", err
		}
		s := strings.TrimSpace(string(out.Stdout))
		if out.ExitCode != 0 || out.Truncated || s == "" || strings.ContainsAny(s, "\r\n") {
			return "", errors.New("the probe of " + argv[0] + " did not print one line")
		}
		return s, nil
	}
	for _, tool := range f.Tools {
		if len(tool.Locate) > 0 {
			p, err := line(tool.Locate)
			if err != nil {
				return t, errors.New("locating " + tool.Name + ": " + err.Error())
			}
			t.located["{"+tool.Name+"}"] = p
		}
		got, err := line(tool.Probe)
		if err != nil {
			return t, errors.New("probing " + tool.Name + ": " + err.Error())
		}
		if got != tool.Version {
			return t, errors.New(tool.Name + " is " + got + ", but the pinned version is " + tool.Version)
		}
		t.versions[tool.Name] = got
	}
	for _, root := range f.ToolRoots {
		p, err := line(root.Probe)
		if err != nil {
			return t, errors.New("finding the " + root.Name + " tool root: " + err.Error())
		}
		t.roots = append(t.roots, p)
	}
	return t, nil
}

// stagedRun is one action's tree after it ran.
type stagedRun struct {
	dir     Dir
	after   map[string]Entry
	outputs []string // repository-relative patterns
	inputs  map[string]string
	result  kp.Result
	verdict kp.Verdict
}

func matchesAny(patterns []string, name string) bool {
	for _, p := range patterns {
		if source.Match(p, name) {
			return true
		}
	}
	return false
}

// stageInputs copies the declared inputs, and only those, into dir.
func stageInputs(c Config, p planned, a kp.Action, dir Dir) error {
	staged := map[string]bool{}
	for _, in := range a.Inputs {
		pattern, err := within(p.dir, in)
		if err != nil {
			return err
		}
		found := 0
		for _, f := range p.tracked {
			if !source.Match(pattern, f) {
				continue
			}
			found++
			if staged[f] {
				continue
			}
			data, err := readText(c.Texts, f)
			if err != nil {
				return err
			}
			if err := dir.Write(f, data, false); err != nil {
				return err
			}
			if staged[f] = true; len(staged) > maxInputs {
				return errors.New("too many inputs")
			}
		}
		if found == 0 {
			return errors.New("the declared input " + in + " matches no tracked file")
		}
	}
	return nil
}

// inside reports whether a link at name with this target stays in the tree.
func inside(name, target string) bool {
	if target == "" || path.IsAbs(target) || strings.Contains(target, ":") {
		return false
	}
	to := path.Join(path.Dir(name), target)
	return to != ".." && !strings.HasPrefix(to, "../")
}

// stageUses copies the outputs of the used actions into dir.
func stageUses(a kp.Action, done map[string]stagedRun, dir Dir) error {
	present, err := dir.Entries()
	if err != nil {
		return err
	}
	for _, u := range a.Uses {
		used := done[u]
		names := make([]string, 0, len(used.after))
		for n := range used.after {
			if matchesAny(used.outputs, n) {
				names = append(names, n)
			}
		}
		sort.Strings(names)
		for _, n := range names {
			if _, clash := present[n]; clash {
				return errors.New(n + " is both staged already and an output of " + u)
			}
			e := used.after[n]
			present[n] = e
			switch {
			case e.Kind == RegularFile:
				data, err := used.dir.Read(n)
				if err != nil {
					return err
				}
				if err := dir.Write(n, data, e.Executable); err != nil {
					return err
				}
			case e.Kind == Link && inside(n, e.Target):
				if err := dir.Link(n, e.Target); err != nil {
					return err
				}
			default:
				return errors.New(u + " produced something that cannot be passed on: " + n)
			}
		}
	}
	return nil
}

// changed compares a tree before and after a run: nothing that was staged may
// differ, and anything new must match an output pattern.
func changed(before, after map[string]Entry, outputs []string) []kp.Failure {
	names := make([]string, 0, len(before)+len(after))
	for n := range before {
		names = append(names, n)
	}
	for n := range after {
		if _, ok := before[n]; !ok {
			names = append(names, n)
		}
	}
	sort.Strings(names)
	var out []kp.Failure
	for _, n := range names {
		b, was := before[n]
		a, is := after[n]
		switch {
		case was && !is:
			out = append(out, kp.Failure{Code: "staged-input-deleted", Detail: n})
		case was && a != b:
			out = append(out, kp.Failure{Code: "staged-input-changed", Detail: n})
		case !was && (!matchesAny(outputs, n) || a.Kind == Other || (a.Kind == Link && !inside(n, a.Target))):
			out = append(out, kp.Failure{Code: "undeclared-output", Detail: n})
		}
		if len(out) >= 20 {
			break
		}
	}
	return out
}

// runAction stages, runs and judges one action.
func runAction(ctx context.Context, c Config, p planned, t tools, a kp.Action, done map[string]stagedRun) (stagedRun, error) {
	var run stagedRun
	dir, err := c.Trees.Create(a.Name)
	if err != nil {
		return run, err
	}
	run.dir = dir
	for _, o := range a.Outputs {
		full, err := within(p.dir, o)
		if err != nil {
			return run, err
		}
		run.outputs = append(run.outputs, full)
	}
	if err := stageInputs(c, p, a, dir); err != nil {
		return run, err
	}
	declared, err := dir.Entries()
	if err != nil {
		return run, err
	}
	// Recorded before the used outputs arrive: these are the source bytes.
	run.inputs = map[string]string{}
	for n, e := range declared {
		run.inputs[n] = e.Sum
	}
	if err := stageUses(a, done, dir); err != nil {
		return run, err
	}
	cwd, err := within(p.dir, a.Dir)
	if err != nil {
		return run, err
	}
	if err := dir.MkdirAll(cwd); err != nil {
		return run, err
	}
	before, err := dir.Entries()
	if err != nil {
		return run, err
	}
	for _, absent := range a.Absent {
		full, err := within(p.dir, absent)
		if err != nil {
			return run, err
		}
		if _, there := before[full]; there {
			return run, errors.New(absent + " is declared absent but was staged")
		}
	}
	var reports []string
	for _, report := range a.Reports {
		full, err := within(p.dir, report)
		if err != nil {
			return run, err
		}
		if _, there := before[full]; there || !matchesAny(run.outputs, full) {
			return run, errors.New("a report must be a new file under an output, not " + report)
		}
		reports = append(reports, full)
	}
	env := environment(c, t, dir.Tmp(), a)
	for _, argv := range a.Argv {
		full, err := expand(t, argv)
		if err != nil {
			return run, err
		}
		out, err := c.Runner.Run(ctx, Command{Action: a.Name, Argv: full, Dir: dir.Path(cwd), Env: env,
			Network: a.Network, ToolRoots: t.roots})
		if err != nil {
			return run, err
		}
		run.result.Steps = append(run.result.Steps, kp.StepResult{ExitCode: out.ExitCode, Stdout: out.Stdout,
			Stderr: out.Stderr, Truncated: out.Truncated})
		if out.ExitCode != 0 {
			break
		}
	}
	if run.after, err = dir.Entries(); err != nil {
		return run, err
	}
	run.result.Reports = map[string][]byte{}
	for i, full := range reports {
		if run.after[full].Kind != RegularFile {
			continue // the pack fails a report that was not written
		}
		if run.result.Reports[a.Reports[i]], err = dir.Read(full); err != nil {
			return run, err
		}
	}
	if run.verdict, err = p.pack.Judge(a, run.result, p.view); err != nil {
		return run, err
	}
	for _, f := range changed(before, run.after, run.outputs) {
		run.verdict.Fail(f.Code, f.Detail)
	}
	// The core's own floor, whatever the pack says: every step ran and exited 0.
	clean := len(run.result.Steps) == len(a.Argv)
	for _, s := range run.result.Steps {
		clean = clean && s.ExitCode == 0
	}
	if !clean && run.verdict.Passed {
		run.verdict.Fail("exit-status", "a step failed")
	}
	return run, nil
}

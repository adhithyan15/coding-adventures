package pilot

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"path"
	"sort"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

const maxInputs = 4096

// Host variables a command gets on Windows, where programs do not start
// without them.  Elsewhere a command gets nothing of the host's.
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
	if c.OS == "windows" {
		for _, n := range alwaysPass {
			pass(n)
		}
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
	steps   []Output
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

// linkStays reports whether a link stays in the tree and reaches its target
// without going through another link.  The lexical test alone is not enough:
// in "a/../x" with a a link, ".." starts from where a leads.
func linkStays(name, target string, trees ...map[string]Entry) bool {
	if !inside(name, target) {
		return false
	}
	at := path.Dir(name)
	for _, part := range strings.Split(target, "/") {
		switch part {
		case "", ".":
			continue
		case "..":
			at = path.Dir(at)
		default:
			at = path.Join(at, part)
		}
		for _, tree := range trees {
			if tree[at].Kind == Link {
				return false
			}
		}
	}
	return true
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
			case e.Kind == Link && linkStays(n, e.Target, used.after, present):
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
		case !was && (!matchesAny(outputs, n) || a.Kind == Other || (a.Kind == Link && !linkStays(n, a.Target, after))):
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
	// An output that is there before the action runs proves nothing by being
	// there afterwards.
	for _, o := range run.outputs {
		if _, there := before[o]; there {
			return run, errors.New(o + " is declared as an output and is already staged")
		}
	}
	// Output directories exist before the action runs, so that a tool does
	// not fail to create a file, make the directory and retry (which a tracer
	// cannot follow).
	for _, o := range run.outputs {
		prefix, pattern := strings.CutSuffix(o, "/**")
		if !pattern {
			prefix = path.Dir(o)
		}
		if err := dir.MkdirAll(prefix); err != nil {
			return run, err
		}
	}
	env := environment(c, t, dir.Tmp(), a)
	built := map[string][]byte{} // a.BuiltFiles, as they were before the last step
	for step, argv := range a.Argv {
		stepEnv := env
		if step == len(a.Argv)-1 {
			if built, err = capture(a, dir, cwd); err != nil {
				return run, err
			}
			stepEnv = append([]string(nil), env...)
			for _, e := range a.LastEnv {
				stepEnv = append(stepEnv, e.Name+"="+strings.ReplaceAll(e.Value, "{tmp}", dir.Tmp()))
			}
		}
		full, err := expand(t, argv)
		if err != nil {
			return run, err
		}
		for i := range full {
			full[i] = strings.ReplaceAll(full[i], "{tmp}", dir.Tmp())
		}
		out, err := c.Runner.Run(ctx, Command{Action: a.Name, Argv: full, Dir: dir.Path(cwd), Env: stepEnv,
			Network: a.Network, ToolRoots: t.roots})
		if err != nil {
			return run, err
		}
		run.steps = append(run.steps, out)
		if out.ExitCode != 0 {
			break
		}
	}
	if run.after, err = dir.Entries(); err != nil {
		return run, err
	}
	var result kp.TestRunResult
	if n := len(run.steps); n > 0 {
		result.Status, result.TAP = run.steps[n-1].ExitCode, run.steps[n-1].Stdout
	}
	if a.CoverageFile != "" {
		if result.LCOV, err = dir.ReadTmp(a.CoverageFile); err != nil {
			return run, err
		}
	}
	if a.RangeDir != "" {
		if result.Ranges, err = dir.ReadTmpDir(a.RangeDir); err != nil {
			// What the tests left there cannot be read: the judge sees none,
			// and fails.
			result.Ranges = nil
			_ = c.Report.Problem("action " + a.Name + ": raw coverage: " + err.Error())
		}
	}
	result.Built, result.WorkDir = built, dir.Path(cwd)
	view := p.view
	if run.verdict, err = p.pack.Judge(a, result, view, view); err != nil {
		return run, err
	}
	for _, f := range changed(before, run.after, run.outputs) {
		run.verdict.Fail(f.Code, f.Detail)
	}
	if a.Kind == kp.Exec {
		for _, o := range run.outputs {
			if run.after[o].Kind != RegularFile {
				run.verdict.Fail("declared-output-missing", o)
			}
		}
	}
	// What was captured before the last step must still be what is there.
	for _, name := range a.BuiltFiles {
		data, ok := built[name]
		if !ok {
			continue
		}
		full, err := within(cwd, name)
		if err != nil {
			return run, err
		}
		if e := run.after[full]; e.Kind != RegularFile || e.Sum != digest(data) {
			run.verdict.Fail("built-file-changed", name)
		}
	}
	// The bytes judged must be the bytes that ran.
	staged := make([]string, 0, len(run.inputs))
	for n := range run.inputs {
		staged = append(staged, n)
	}
	sort.Strings(staged)
	for _, n := range staged {
		if read, ok := p.view.seen[n]; ok && read != run.inputs[n] {
			run.verdict.Fail("judged-bytes-differ", n)
		}
	}
	// The core's own floor, whatever the pack says: every argv ran, exited 0
	// and printed no more than is kept.
	if len(run.steps) != len(a.Argv) {
		run.verdict.Fail("not-run", strconv.Itoa(len(run.steps))+" of "+strconv.Itoa(len(a.Argv))+" steps ran")
	}
	for i, s := range run.steps {
		if s.Truncated {
			run.verdict.Fail("output-truncated", "step "+strconv.Itoa(i+1)+" printed more than Kiln keeps")
		}
		if s.ExitCode != 0 {
			run.verdict.Fail("exit-status", "step "+strconv.Itoa(i+1)+" exited "+strconv.Itoa(s.ExitCode))
		}
	}
	return run, nil
}

// capture reads the action's built files.  One that is not there is left out,
// for the pack's judge to miss.
func capture(a kp.Action, dir Dir, cwd string) (map[string][]byte, error) {
	out := map[string][]byte{}
	if len(a.BuiltFiles) == 0 {
		return out, nil
	}
	present, err := dir.Entries()
	if err != nil {
		return nil, err
	}
	for _, name := range a.BuiltFiles {
		full, err := within(cwd, name)
		if err != nil {
			return nil, err
		}
		if present[full].Kind != RegularFile {
			continue
		}
		if out[name], err = dir.Read(full); err != nil {
			return nil, err
		}
	}
	return out, nil
}

func digest(data []byte) string {
	h := sha256.Sum256(data)
	return hex.EncodeToString(h[:])
}

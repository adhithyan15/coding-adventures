package pilot

// The core's host, in memory: tracked files, working trees, a process runner,
// a reporter and a pack.  The package and rules are made up on purpose; the
// core cannot tell.

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"sort"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

type memFiles struct {
	files   map[string]string
	broken  map[string]bool // listed but cannot be opened
	listErr error
}

func (m memFiles) Files(string, []string) ([]string, error) {
	var out []string
	for f := range m.files {
		out = append(out, f)
	}
	sort.Strings(out)
	return out, m.listErr
}

func (m memFiles) Open(name string) (io.ReadCloser, error) {
	data, ok := m.files[name]
	if !ok || m.broken[name] {
		return nil, errors.New("cannot open " + name)
	}
	return io.NopCloser(strings.NewReader(data)), nil
}

type memDir struct {
	entries map[string]Entry
	data    map[string]string
	fail    map[string]error // by method
}

func (d *memDir) Path(rel string) string { return "/tree/" + rel }
func (d *memDir) Tmp() string            { return "/tmp/t" }

func sumOf(s string) string {
	h := sha256.Sum256([]byte(s))
	return hex.EncodeToString(h[:])
}

func (d *memDir) put(rel, data string) {
	d.data[rel] = data
	d.entries[rel] = Entry{Kind: RegularFile, Sum: sumOf(data)}
}

func (d *memDir) Write(rel string, data []byte, _ bool) error {
	if err := d.fail["write:"+rel]; err != nil {
		return err
	}
	d.put(rel, string(data))
	return nil
}

func (d *memDir) ReadTmp(name string) ([]byte, error) {
	return []byte(d.data["tmp/"+name]), d.fail["readtmp"]
}

func (d *memDir) ReadTmpDir(name string) ([][]byte, error) {
	var out [][]byte
	if data, ok := d.data["tmp/"+name]; ok {
		out = [][]byte{[]byte(data)}
	}
	return out, d.fail["readtmpdir"]
}

func (d *memDir) Read(rel string) ([]byte, error) {
	return []byte(d.data[rel]), d.fail["read:"+rel]
}

func (d *memDir) Link(rel, target string) error {
	d.entries[rel] = Entry{Kind: Link, Target: target}
	return d.fail["link"]
}

func (d *memDir) MkdirAll(string) error { return d.fail["mkdir"] }

func (d *memDir) Entries() (map[string]Entry, error) {
	out := map[string]Entry{}
	for k, v := range d.entries {
		out[k] = v
	}
	return out, d.fail["entries"]
}

type memTrees struct {
	made map[string]*memDir
	fail map[string]map[string]error // tree name -> method -> error
}

func (t *memTrees) Create(name string) (Dir, error) {
	if err := t.fail[name]["create"]; err != nil {
		return nil, err
	}
	d := &memDir{entries: map[string]Entry{}, data: map[string]string{}, fail: t.fail[name]}
	t.made[name] = d
	return d, nil
}

// fakeRunner answers probes with a version and lets a test say what each
// action's commands do to the tree.
type fakeRunner struct {
	trees  *memTrees
	probe  map[string]Output // by last argv word
	act    map[string]func(d *memDir, c Command) (Output, error)
	lookup error
	runErr error
	seen   []Command
}

func (r *fakeRunner) LookPath(name string) (string, error) { return "/bin/" + name, r.lookup }

func (r *fakeRunner) Run(_ context.Context, c Command) (Output, error) {
	r.seen = append(r.seen, c)
	if c.Action == "" {
		if out, ok := r.probe[c.Argv[len(c.Argv)-1]]; ok {
			return out, r.runErr
		}
		return Output{Stdout: []byte("1\n")}, r.runErr
	}
	if f := r.act[c.Action]; f != nil {
		return f(r.trees.made[c.Action], c)
	}
	return Output{}, nil
}

type lines struct{ info, problems []string }

func (l *lines) Info(s string) error    { l.info = append(l.info, s); return nil }
func (l *lines) Problem(s string) error { l.problems = append(l.problems, s); return nil }

// fakePack echoes the declaration back as actions.
type fakePack struct {
	name      string
	claims    bool
	expandErr error
	judgeErr  error
	change    func(*kp.Fragment)
	judge     func(a kp.Action, r kp.TestRunResult, read kp.Reader, list kp.Lister, v *kp.Verdict)
}

func (p fakePack) Describe() kp.Description {
	return kp.Description{Name: p.name, Fetched: map[string]string{"fetch": "deps/**"}}
}

func (p fakePack) Claim(kp.FileList, kp.Reader) (kp.Claim, bool) { return kp.Claim{}, p.claims }

func (p fakePack) Expand(d kp.Declaration, _ kp.Reader) (kp.Fragment, error) {
	f := kp.Fragment{
		Tools: []kp.Tool{{Name: "run", Version: "1", Probe: []string{"run", "version"}},
			{Name: "script", Version: "1", Locate: []string{"run", "locate"}, Probe: []string{"run", "{script}", "scriptversion"}}},
		ToolRoots: []kp.Root{{Name: "r", Probe: []string{"run", "root"}}},
	}
	for _, x := range d.Actions {
		a := kp.Action{Name: x.Name, Rule: x.Rule, Kind: kp.Exec, Dir: ".", Argv: [][]string{{"run", "{script}", x.Name}},
			Inputs: x.Inputs, Uses: x.Uses, Outputs: x.Outputs, Tests: x.Tests, Env: []kp.Env{{Name: "K", Value: "v"}}}
		if x.Rule == "fetch" {
			a.Kind, a.Network, a.PassEnv = kp.Fetch, true, []string{"EXTRA"}
		}
		f.Actions = append(f.Actions, a)
	}
	if p.change != nil {
		p.change(&f)
	}
	return f, p.expandErr
}

func (p fakePack) Judge(a kp.Action, r kp.TestRunResult, read kp.Reader, list kp.Lister) (kp.Verdict, error) {
	v := kp.Verdict{Passed: true}
	if p.judge != nil {
		p.judge(a, r, read, list, &v)
	}
	return v, p.judgeErr
}

// shard writes one change file for the given actions.  The files the standard
// world tracks are declared too, and any in files.
func shard(pkg string, actions map[string]map[string]any, files ...map[string]string) (string, string) {
	records := map[string]string{"README": RoleDoc, "m": RoleConfig, "src/a": RoleSource}
	for _, more := range files {
		for n, role := range more {
			records[n] = role
		}
	}
	var names []string
	for n := range actions {
		names = append(names, n)
	}
	sort.Strings(names)
	var changes []any
	for _, n := range names {
		var value any
		if actions[n] != nil {
			value = actions[n]
		}
		changes = append(changes, map[string]any{"key": actionPrefix + n, "previous": []string{}, "value": value})
	}
	for _, n := range sortedKeys(records) {
		changes = append(changes, map[string]any{"key": filePrefix + n, "previous": []string{},
			"value": map[string]any{"role": records[n]}})
	}
	data, _ := json.Marshal(map[string]any{"schema": "kiln-change/1", "package": pkg, "note": "n", "changes": changes})
	return "kiln-" + sum(data) + ".json", string(data)
}

// tombstone writes the shard that removes a file shard declared with role.
func tombstone(pkg, name, role string) (string, string) {
	declared := map[string]any{"key": filePrefix + name, "previous": []any{}, "value": map[string]any{"role": role}}
	data, _ := json.Marshal(map[string]any{"schema": "kiln-change/1", "package": pkg, "note": "n",
		"changes": []any{map[string]any{"key": filePrefix + name, "previous": []string{sum(canonical(declared))}, "value": nil}}})
	return "kiln-" + sum(data) + ".json", string(data)
}

func action(rule string, inputs, uses, outputs, tests []string) map[string]any {
	list := func(s []string) []string { return append([]string{}, s...) }
	return map[string]any{"rule": rule, "inputs": list(inputs), "uses": list(uses), "outputs": list(outputs),
		"tests": list(tests), "removed_tests": []string{}, "why": "w"}
}

func sortedKeys(m map[string]string) []string {
	var keys []string
	for k := range m {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	return keys
}

const root = "code/packages/x/y/"

func actions() map[string]map[string]any {
	return map[string]map[string]any{
		"get":  action("fetch", []string{"m"}, nil, []string{"deps/**"}, nil),
		"test": action("check", []string{"m", "src/a", "../../x/z/f"}, []string{"get"}, []string{"out/r"}, []string{"t"}),
	}
}

// world is everything a run needs.
type world struct {
	config Config
	files  memFiles
	trees  *memTrees
	runner *fakeRunner
	report *lines
	env    map[string]string
}

func newWorld(declared map[string]map[string]any, pack fakePack) *world {
	name, data := shard("x/y", declared)
	w := &world{
		files: memFiles{broken: map[string]bool{}, files: map[string]string{
			root + "CHANGELOG.d/" + name: data, root + "m": "manifest", root + "src/a": "a", root + "README": "r",
			"code/packages/x/z/f": "outside", "other": "o"}},
		trees:  &memTrees{made: map[string]*memDir{}, fail: map[string]map[string]error{}},
		report: &lines{},
		env:    map[string]string{"SystemRoot": "s", "HTTPS_PROXY": "p", "EXTRA": "e", "SECRET": "no"},
	}
	w.runner = &fakeRunner{trees: w.trees, probe: map[string]Output{},
		act: map[string]func(*memDir, Command) (Output, error){
			"get": func(d *memDir, _ Command) (Output, error) {
				d.put(root+"deps/lib", "lib")
				d.entries[root+"deps/link"] = Entry{Kind: Link, Target: "lib"}
				return Output{}, nil
			},
			"test": func(d *memDir, _ Command) (Output, error) {
				d.put(root+"out/r", "report")
				return Output{Stdout: []byte("ran\n")}, nil
			},
		}}
	pack.claims, pack.name = true, "fake"
	w.config = Config{Package: "x/y", Packs: []kp.Pack{pack}, Trees: w.trees, Runner: w.runner, Report: w.report,
		OS: "windows", Files: "git", Getenv: func(n string) string { return w.env[n] }}
	return w
}

func (w *world) run() (Report, error) {
	w.config.Entries, w.config.Texts = w.files, w.files
	return Run(context.Background(), w.config)
}

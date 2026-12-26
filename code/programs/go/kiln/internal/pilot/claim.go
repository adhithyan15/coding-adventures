package pilot

// Planning: read the log, choose the one pack, and check what it expands to
// before anything runs.

import (
	"errors"
	"io"
	"path"
	"sort"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

// The repository layout the pilot reads.
const (
	packagesRoot = "code/packages"
	logDir       = "CHANGELOG.d"
	maxInputSize = 16 << 20
)

// planned is a validated package: what to run, in order.
type planned struct {
	dir      string   // repository path of the package
	tracked  []string // every tracked file in the repository, sorted
	declared map[string]kp.Declared
	roles    map[string]string // declared file -> role
	order    []string
	pack     kp.Pack
	packName string
	fragment kp.Fragment
	actions  map[string]kp.Action
	view     *reader
	// unaccounted are files the log and the tree disagree about.  Nothing
	// runs while there are any.
	unaccounted []kp.Failure
}

// packageDir turns "<language>/<name>" into a repository path.
func packageDir(pkg string) (string, error) {
	lang, name, ok := strings.Cut(pkg, "/")
	if !ok || !flatName(lang) || !flatName(name) {
		return "", errors.New("a package is named <language>/<name>, not " + strconv.Quote(pkg))
	}
	return path.Join(packagesRoot, lang, name), nil
}

// plan reads the log, chooses the pack and checks what it expands to.
func plan(c Config) (planned, error) {
	var p planned
	var err error
	if p.dir, err = packageDir(c.Package); err != nil {
		return p, err
	}
	if p.tracked, err = c.Entries.Files("", nil); err != nil {
		return p, err
	}
	var files kp.FileList
	shards := map[string][]byte{}
	history := 0
	for _, f := range p.tracked {
		rel, ok := strings.CutPrefix(f, p.dir+"/")
		if !ok {
			continue
		}
		files = append(files, rel)
		if name, ok := strings.CutPrefix(rel, logDir+"/"); ok && !strings.Contains(name, "/") && strings.HasPrefix(name, "kiln-") {
			// The reducer's limits, held while reading rather than after.
			if len(shards) == maxShards {
				return p, errors.New("the change log has more shards than the reducer takes")
			}
			if shards[name], err = readUpTo(c.Texts, f, maxShard); err != nil {
				return p, err
			}
			if history += len(shards[name]); history > maxHistory {
				return p, errors.New("the change log is larger than the reducer takes")
			}
		}
	}
	if len(files) == 0 {
		return p, errors.New("no tracked files under " + p.dir)
	}
	fetched := map[string]string{}
	for _, pack := range c.Packs {
		for rule, output := range pack.Describe().Fetched {
			fetched[rule] = output
		}
	}
	state, err := Replay(shards, c.Package, false, fetched)
	if err != nil {
		return p, err
	}
	if p.declared, err = declarations(state); err != nil {
		return p, err
	}
	roles, tombstoned := fileRoles(state)
	p.roles = roles
	regular := func(name string) bool {
		f, err := c.Texts.Open(name)
		return err == nil && f.Close() == nil
	}
	if p.unaccounted, err = account(p.dir, p.tracked, p.declared, roles, tombstoned, regular); err != nil || len(p.unaccounted) > 0 {
		return p, err
	}
	declared := sortedDeclared(p.declared)
	view := &reader{texts: c.Texts, dir: p.dir, files: files, seen: map[string]string{}}
	for _, d := range declared {
		view.inputs = append(view.inputs, d.Inputs...)
	}
	if p.pack, p.packName, err = claim(c.Packs, files, view); err != nil {
		return p, err
	}
	if p.fragment, err = p.pack.Expand(kp.Declaration{Actions: declared, Files: roles}, view); err != nil {
		return p, err
	}
	if p.actions, err = checkFragment(p.declared, p.fragment); err != nil {
		return p, err
	}
	p.view = view
	p.order, err = order(p.declared)
	return p, err
}

// declarations turns the replayed values into declared actions.  A null value
// is a removed action.
func declarations(state State) (map[string]kp.Declared, error) {
	out := map[string]kp.Declared{}
	for key, value := range state.Values {
		name, ok := strings.CutPrefix(key, actionPrefix)
		if !ok || value == nil {
			continue
		}
		o := value.(map[string]any) // Replay validated the shape.
		list := func(field string) []string {
			var s []string
			for _, x := range o[field].([]any) {
				s = append(s, x.(string))
			}
			return s
		}
		out[name] = kp.Declared{Name: name, Rule: o["rule"].(string), Inputs: list("inputs"), Uses: list("uses"),
			Outputs: list("outputs"), Tests: list("tests"), RemovedTests: list("removed_tests"), Why: o["why"].(string)}
	}
	if len(out) == 0 {
		return nil, errors.New("the change log declares no actions")
	}
	return out, nil
}

func sortedNames(m map[string]kp.Declared) []string {
	names := make([]string, 0, len(m))
	for n := range m {
		names = append(names, n)
	}
	sort.Strings(names)
	return names
}

func sortedDeclared(m map[string]kp.Declared) []kp.Declared {
	var out []kp.Declared
	for _, n := range sortedNames(m) {
		out = append(out, m[n])
	}
	return out
}

// claim requires exactly one pack to take the package.
func claim(packs []kp.Pack, files kp.FileList, read kp.Reader) (kp.Pack, string, error) {
	var chosen kp.Pack
	var names []string
	for _, p := range packs {
		if _, ok := p.Claim(files, read); ok {
			chosen = p
			names = append(names, p.Describe().Name)
		}
	}
	switch len(names) {
	case 1:
		return chosen, names[0], nil
	case 0:
		return nil, "", errors.New("no pack claims this package")
	}
	return nil, "", errors.New("more than one pack claims this package: " + strings.Join(names, ", "))
}

// checkFragment holds the pack to what was declared: the same actions, the
// same edges and inputs, argv that name declared tools, and at least one test.
func checkFragment(declared map[string]kp.Declared, f kp.Fragment) (map[string]kp.Action, error) {
	known := map[string]bool{}
	for _, t := range f.Tools {
		known[t.Name] = true
	}
	actions := map[string]kp.Action{}
	tests := false
	for _, a := range f.Actions {
		d, ok := declared[a.Name]
		if _, dup := actions[a.Name]; !ok || dup {
			return nil, errors.New("the pack returned an action that was not declared once: " + a.Name)
		}
		if a.Rule != d.Rule || !same(a.Uses, d.Uses) || !declaredInputs(d, a.Inputs) || !same(a.Outputs, d.Outputs) || !same(a.Tests, d.Tests) {
			return nil, errors.New("the pack changed the declaration of " + a.Name)
		}
		if len(a.Argv) == 0 {
			return nil, errors.New("action " + a.Name + " has nothing to run")
		}
		for _, argv := range a.Argv {
			if len(argv) == 0 || !known[argv[0]] {
				return nil, errors.New("action " + a.Name + " starts a program that is not a declared tool")
			}
		}
		// What an action makes is listed file by file.  A fetch fills a
		// dependency directory, whose contents the lockfile lists.
		if a.Kind == kp.Exec && strings.ContainsAny(strings.Join(a.Outputs, "\n"), "*?[") {
			return nil, errors.New("action " + a.Name + ": an output is one file, not a pattern")
		}
		if a.Kind != kp.Fetch && (a.Kind != kp.Exec || a.Network) {
			return nil, errors.New("action " + a.Name + ": only a fetch may use the network")
		}
		if a.Kind == kp.Fetch && len(a.Uses) > 0 {
			return nil, errors.New("action " + a.Name + ": a fetch uses no other action, since it has the network")
		}
		tests = tests || (a.Kind == kp.Exec && len(a.Tests) > 0)
		actions[a.Name] = a
	}
	if len(actions) != len(declared) {
		return nil, errors.New("the pack did not expand every declared action")
	}
	if !tests {
		return nil, errors.New("no action runs any test; a package cannot pass untested")
	}
	return actions, nil
}

// declaredInputs holds a pack to the declared inputs.  The one addition is to
// a "dep:" action, whose dependency lists its own files: they may only lie
// under a directory outside the package that the declaration already names.
// Such a directory is exactly "../<name>", one package beside this one. An input
// such as "../tsconfig.base.json" names none, and neither does a longer spelling
// such as "../../typescript/tsconfig.base.json", whose directory holds every
// package beside this one (CWE-22).
func declaredInputs(d kp.Declared, inputs []string) bool {
	if !strings.HasPrefix(d.Name, "dep:") || len(inputs) <= len(d.Inputs) {
		return same(d.Inputs, inputs)
	}
	if !same(d.Inputs, inputs[:len(d.Inputs)]) {
		return false
	}
	for _, added := range inputs[len(d.Inputs):] {
		under := false
		for _, in := range d.Inputs {
			dir := path.Dir(in)
			under = under || (sibling(dir) && strings.HasPrefix(added, dir+"/"))
		}
		if !under || pattern(added) || path.Clean(added) != added {
			return false
		}
	}
	return true
}

// sibling reports whether dir is "../<name>", with one clean component that
// names a directory beside this package.
func sibling(dir string) bool {
	name, ok := strings.CutPrefix(dir, "../")
	return ok && name != "" && name != "." && name != ".." && !strings.Contains(name, "/")
}

func same(a, b []string) bool {
	return len(a) == len(b) && strings.Join(a, "\n") == strings.Join(b, "\n")
}

// order sorts actions so each follows what it uses.
func order(declared map[string]kp.Declared) ([]string, error) {
	var out []string
	state := map[string]int{} // 1 visiting, 2 done
	var visit func(string) error
	visit = func(name string) error {
		switch state[name] {
		case 1:
			return errors.New("actions use each other in a cycle at " + name)
		case 2:
			return nil
		}
		d, ok := declared[name]
		if !ok {
			return errors.New("an action uses the undeclared action " + name)
		}
		state[name] = 1
		for _, u := range d.Uses {
			if err := visit(u); err != nil {
				return err
			}
		}
		state[name] = 2
		out = append(out, name)
		return nil
	}
	for _, n := range sortedNames(declared) {
		if err := visit(n); err != nil {
			return nil, err
		}
	}
	return out, nil
}

func readText(t HostTextRead, name string) ([]byte, error) {
	return readUpTo(t, name, maxInputSize)
}

func readUpTo(t HostTextRead, name string, limit int) ([]byte, error) {
	r, err := t.Open(name)
	if err != nil {
		return nil, err
	}
	defer r.Close()
	data, err := io.ReadAll(io.LimitReader(r, int64(limit)+1))
	if err == nil && len(data) > limit {
		err = errors.New(name + " is larger than the pilot reads")
	}
	return data, err
}

// within joins a package-relative path onto base and refuses to leave the
// repository.
func within(base, rel string) (string, error) {
	joined := path.Join(base, rel)
	if path.IsAbs(rel) || joined == ".." || joined == "." || strings.HasPrefix(joined, "../") {
		return "", errors.New(rel + " leaves the repository")
	}
	return joined, nil
}

// reader is the only view a pack has: the package's own tracked files, and the
// declared inputs outside it.
type reader struct {
	texts  HostTextRead
	dir    string
	files  kp.FileList
	inputs []string
	// seen is the hash of every file a pack read, so that what was judged can
	// be held to what was staged and run.
	seen map[string]string
}

func (r *reader) allowed(rel string) bool {
	if r.files.Contains(rel) {
		return true
	}
	for _, pattern := range r.inputs {
		if source.Match(pattern, rel) {
			return true
		}
	}
	return false
}

// List returns the tracked entries directly under a directory of the package.
// A tracked path that cannot be read as a regular file (a link, say) is
// reported as such rather than followed.
func (r *reader) List(dir string) ([]kp.Entry, error) {
	prefix := ""
	if dir != "." {
		if path.Clean(dir) != dir || path.IsAbs(dir) || dir == ".." || strings.HasPrefix(dir, "../") {
			return nil, errors.New(dir + " is not a directory of the package")
		}
		prefix = dir + "/"
	}
	var out []kp.Entry
	seen := map[string]bool{}
	for _, f := range r.files {
		rest, ok := strings.CutPrefix(f, prefix)
		if !ok {
			continue
		}
		name, _, deeper := strings.Cut(rest, "/")
		if seen[name] {
			continue
		}
		seen[name] = true
		kind := kp.Dir
		if !deeper {
			kind = kp.File
			if data, err := r.texts.Open(r.dir + "/" + f); err != nil {
				kind = kp.Other
			} else if err := data.Close(); err != nil {
				return nil, err
			}
		}
		out = append(out, kp.Entry{Name: name, Kind: kind})
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name < out[j].Name })
	return out, nil
}

// ReadFile serves one file.
func (r *reader) ReadFile(rel string) ([]byte, error) {
	full, err := within(r.dir, rel)
	if err != nil {
		return nil, err
	}
	if path.Clean(rel) != rel || !r.allowed(rel) {
		return nil, errors.New(rel + " is neither in the package nor a declared input")
	}
	data, err := readText(r.texts, full)
	if err != nil {
		return nil, err
	}
	// Two reads that differ leave a hash no staged file can have.
	if before, again := r.seen[full]; again && before != sum(data) {
		r.seen[full] = "changed while being read"
	} else if !again {
		r.seen[full] = sum(data)
	}
	return data, nil
}

// Glob lists the package's own files matching a pattern.
func (r *reader) Glob(pattern string) ([]string, error) {
	var out []string
	for _, f := range r.files {
		if source.Match(pattern, f) {
			out = append(out, f)
		}
	}
	return out, nil
}

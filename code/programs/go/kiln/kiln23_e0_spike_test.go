package main

// KILN23 E0 SPIKE, the cross-system half (issue #23740).
//
// KILN23 ("engine-emitted evidence records") may not be built past its spike
// until a handful of questions are answered on Linux, macOS AND Windows: does a
// `node --import` preload run where the design says, does it share one instance
// of each engine with the tests, does a body wrapper keep each campaign with its
// own test, and can the reader of the evidence files refuse everything that is
// not a plain, owned file.  Linux was answered by hand; this file is the
// committed harness that asks the same questions on all three.
//
// HOW TO READ IT.  Like TestExecHeadSpike it ASSERTS NOTHING ABOUT THE ANSWERS.
// Each question becomes one "check" with a status:
//
//	as-spec    what was observed is what KILN23 says will happen
//	differs    it is not: this is data for the spec, not a test failure
//	observed   the spec asks only for the fact (who owns a file, say)
//	not-run    the machine could not try it; the reason is in `observed`
//
// The test FAILS only when the harness itself cannot work (no node, a stage it
// cannot build, a probe log it cannot read).  A green run therefore does not
// mean the design holds: read the results.
//
// It is GATED: it skips unless KILN23_E0_SPIKE=1, and its name has no "Sandbox"
// in it.  The manual workflow kiln23-e0-spike.yml runs it.  Nothing here is
// production code, and nothing here comes from the unmerged KILN22 packages:
// testdata/kiln23-e0 holds small stand-ins for pbt, fuzz, test-bootstrap and the
// kiln-evidence preload.
//
//	KILN23_E0_SPIKE=1 go test -count=1 -run '^TestKiln23E0Spike$' -v .
//
// KILN23_E0_OUT=<directory> also writes results.json and results.txt there.
// KILN23_E0_SUDO=1 lets the Unix reader check use `sudo -n chown` to make a
// file that belongs to another user.

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"sort"
	"strings"
	"testing"
	"time"
)

// ---------------------------------------------------------------- results

type k23Check struct {
	ID       string `json:"id"`
	Status   string `json:"status"`
	Expected string `json:"expected"`
	Observed any    `json:"observed"`
}

type k23Spike struct {
	t      *testing.T
	checks []k23Check
	node   string // the node binary
	work   string // every temporary file of this run lives under here
	stage  string // the staged tree, as npm linked it
	runs   int    // numbers the per-run directories
}

func (s *k23Spike) add(id, status, expected string, observed any) {
	s.checks = append(s.checks, k23Check{id, status, expected, observed})
}

// holds records a yes/no question the spec has a definite answer to.
func (s *k23Spike) holds(id string, ok bool, expected string, observed any) {
	status := "differs"
	if ok {
		status = "as-spec"
	}
	s.add(id, status, expected, observed)
}

// must stops the run for a HARNESS error, the only kind that fails the test.
func (s *k23Spike) must(err error) {
	s.t.Helper()
	if err != nil {
		s.t.Fatalf("harness error: %v", err)
	}
}

// write emits everything gathered so far, to the log and, when asked, to files.
func (s *k23Spike) write() {
	var text strings.Builder
	counts := map[string]int{}
	for _, c := range s.checks {
		counts[c.Status]++
		observed, err := json.Marshal(c.Observed)
		if err != nil {
			observed = []byte(fmt.Sprintf("%q", err.Error()))
		}
		fmt.Fprintf(&text, "%-8s %s | expected: %s | observed: %s\n", c.Status, c.ID, c.Expected, observed)
	}
	for _, line := range strings.Split(strings.TrimSuffix(text.String(), "\n"), "\n") {
		s.t.Logf("PROBE: kiln23-e0 %s", line)
	}
	fmt.Fprintf(&text, "total %d: as-spec %d, differs %d, observed %d, not-run %d\n",
		len(s.checks), counts["as-spec"], counts["differs"], counts["observed"], counts["not-run"])
	s.t.Logf("PROBE: kiln23-e0 total=%d as-spec=%d differs=%d observed=%d not-run=%d",
		len(s.checks), counts["as-spec"], counts["differs"], counts["observed"], counts["not-run"])
	dir := os.Getenv("KILN23_E0_OUT")
	if dir == "" {
		return
	}
	s.must(os.MkdirAll(dir, 0o755))
	data, err := json.MarshalIndent(map[string]any{
		"schema": "kiln23-e0-results/1", "goos": runtime.GOOS, "goarch": runtime.GOARCH, "checks": s.checks,
	}, "", "  ")
	s.must(err)
	s.must(os.WriteFile(filepath.Join(dir, "results.json"), append(data, '\n'), 0o644))
	s.must(os.WriteFile(filepath.Join(dir, "results.txt"), []byte(text.String()), 0o644))
}

// ---------------------------------------------------------------- processes

// k23Env is the environment of a child: this process's, without the variables
// the spike is about, plus what the caller adds.
func k23Env(extra ...string) []string {
	var env []string
	for _, kv := range os.Environ() {
		name, _, _ := strings.Cut(kv, "=")
		switch upper := strings.ToUpper(name); {
		case upper == "NODE_OPTIONS", upper == "NODE_TEST_CONTEXT", upper == "NODE_PATH",
			strings.HasPrefix(upper, "NODE_PRESERVE_SYMLINKS"), strings.HasPrefix(upper, "KILN"):
		default:
			env = append(env, kv)
		}
	}
	return append(env, extra...)
}

type k23Proc struct {
	PID      int
	Exit     int // -1 when a signal ended it
	Output   string
	TimedOut bool
}

// command runs one program to completion.  Failing to START is a harness error;
// any exit status is data.
func (s *k23Spike) command(dir string, env []string, name string, args ...string) k23Proc {
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Minute)
	defer cancel()
	cmd := exec.CommandContext(ctx, name, args...)
	cmd.Dir, cmd.Env = dir, env
	var out bytes.Buffer
	cmd.Stdout, cmd.Stderr = &out, &out
	cmd.WaitDelay = 10 * time.Second
	s.must(cmd.Start())
	err := cmd.Wait()
	var exit *exec.ExitError
	if err != nil && !errors.As(err, &exit) && !errors.Is(err, exec.ErrWaitDelay) {
		s.must(err)
	}
	return k23Proc{cmd.Process.Pid, cmd.ProcessState.ExitCode(), out.String(), ctx.Err() != nil}
}

// k23URL is the absolute file: URL of an absolute path, on every system.
func k23URL(path string) string {
	p := filepath.ToSlash(path)
	if !strings.HasPrefix(p, "/") {
		p = "/" + p // C:/x becomes file:///C:/x
	}
	return (&url.URL{Scheme: "file", Path: p}).String()
}

// ---------------------------------------------------------------- the staged tree

const k23Base = "code/packages/typescript"

// copyFixture copies one file of testdata/kiln23-e0 to dst.
func (s *k23Spike) copyFixture(name, dst string) {
	data, err := os.ReadFile(filepath.Join("testdata", "kiln23-e0", name))
	s.must(err)
	s.must(os.MkdirAll(filepath.Dir(dst), 0o755))
	s.must(os.WriteFile(dst, data, 0o644))
}

func (s *k23Spike) writePackage(dir, name, main string, deps ...string) {
	pkg := map[string]any{"name": "@coding-adventures/" + name, "version": "0.0.0", "private": true, "type": "module"}
	if main != "" {
		pkg["exports"] = map[string]string{".": main}
	}
	wanted := map[string]string{}
	for _, d := range deps {
		wanted["@coding-adventures/"+d] = "file:../" + d
	}
	pkg["dependencies"] = wanted
	data, err := json.MarshalIndent(pkg, "", "  ")
	s.must(err)
	s.must(os.MkdirAll(dir, 0o755))
	s.must(os.WriteFile(filepath.Join(dir, "package.json"), data, 0o644))
}

// buildStage lays the stand-ins out as the real packages lie in the repository
// and lets the npm that ships with node link the `file:` dependencies, so the
// links are the ones npm makes on this system.
func (s *k23Spike) buildStage(root string) {
	at := func(parts ...string) string {
		return filepath.Join(append([]string{root, filepath.FromSlash(k23Base)}, parts...)...)
	}
	engines := []string{"pbt", "fuzz", "test-bootstrap"}
	for _, name := range engines {
		s.writePackage(at(name), name, "./dist/index.mjs")
		s.copyFixture(name+".mjs", at(name, "dist", "index.mjs"))
	}
	s.writePackage(at("kiln-evidence"), "kiln-evidence", "", engines...)
	s.copyFixture("preload.mjs", at("kiln-evidence", "dist", "preload.mjs"))
	s.writePackage(at("lz77"), "lz77", "", engines...)
	cases, err := os.ReadDir(filepath.Join("testdata", "kiln23-e0", "cases"))
	s.must(err)
	for _, c := range cases {
		s.copyFixture("cases/"+c.Name(), at("lz77", "tests", c.Name()))
	}
	s.copyFixture("pbt.mjs", at("lz77", "vendor", "pbt.mjs"))

	npm, err := exec.LookPath("npm")
	s.must(err)
	env := k23Env("npm_config_cache=" + filepath.Join(s.work, "npm-cache"))
	for _, pkg := range []string{"kiln-evidence", "lz77"} {
		p := s.command(at(pkg), env, npm, "install", "--offline", "--ignore-scripts", "--no-audit", "--no-fund")
		if p.Exit != 0 || p.TimedOut {
			s.must(fmt.Errorf("npm install in %s: exit %d\n%s", pkg, p.Exit, p.Output))
		}
	}
}

// isLink reports a symbolic link or, on Windows, a junction (which Go reports as
// an irregular file, not as a link).
func k23IsLink(path string) bool {
	info, err := os.Lstat(path)
	if err != nil || info.Mode()&(fs.ModeSymlink|fs.ModeIrregular) == 0 {
		return false
	}
	_, err = os.Readlink(path)
	return err == nil
}

// describeLinks records what npm actually made for each file: dependency.
func (s *k23Spike) describeLinks() {
	links := map[string]any{}
	for _, pkg := range []string{"kiln-evidence", "lz77"} {
		for _, dep := range []string{"pbt", "fuzz", "test-bootstrap"} {
			path := filepath.Join(s.stage, filepath.FromSlash(k23Base), pkg, "node_modules", "@coding-adventures", dep)
			info, err := os.Lstat(path)
			s.must(err)
			target, _ := os.Readlink(path)
			links[pkg+"/"+dep] = map[string]string{"mode": info.Mode().String(), "target": target}
		}
	}
	s.add("links.as-npm-made-them", "observed", "file: dependencies are links (junctions on Windows)", links)
}

// junction makes a Windows directory junction.
func (s *k23Spike) junction(link, target string) {
	p := s.command(s.work, k23Env(), "cmd", "/c", "mklink", "/J", link, target)
	if p.Exit != 0 {
		s.must(fmt.Errorf("mklink /J: %s", p.Output))
	}
}

// relocate copies the staged tree as Kiln stages one: files are copied, and each
// link is recreated, pointing at the same place inside the new tree.
func (s *k23Spike) relocate(from, to string, useJunctions bool) {
	real, err := filepath.EvalSymlinks(from)
	s.must(err)
	var links [][2]string // link to make, and its target in the new tree
	s.must(filepath.WalkDir(from, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, err := filepath.Rel(from, path)
		if err != nil {
			return err
		}
		dst := filepath.Join(to, rel)
		switch {
		case k23IsLink(path):
			target, err := os.Readlink(path)
			if err != nil {
				return err
			}
			if !filepath.IsAbs(target) {
				target = filepath.Join(filepath.Dir(path), target)
			}
			inside, err := filepath.Rel(from, target)
			if err != nil || strings.HasPrefix(inside, "..") {
				if inside, err = filepath.Rel(real, target); err != nil || strings.HasPrefix(inside, "..") {
					return fmt.Errorf("link %s leaves the stage: %s", path, target)
				}
			}
			links = append(links, [2]string{dst, filepath.Join(to, inside)})
			return nil
		case d.IsDir():
			return os.MkdirAll(dst, 0o755)
		default:
			data, err := os.ReadFile(path)
			if err != nil {
				return err
			}
			return os.WriteFile(dst, data, 0o644)
		}
	}))
	for _, link := range links {
		if useJunctions {
			s.junction(link[0], link[1])
			continue
		}
		relative, err := filepath.Rel(filepath.Dir(link[0]), link[1])
		s.must(err)
		s.must(os.Symlink(relative, link[0]))
	}
}

// ---------------------------------------------------------------- one node run

type k23Run struct {
	root     string   // the staged tree to run in (default: s.stage)
	preload  string   // the preload's URL (default: of root's copy)
	cases    []string // names under lz77/tests, without .test.mjs
	before   []string // node flags before the test files
	noImport bool     // do not put --import on the command line
	noTest   bool     // run the file with plain `node`, not `node --test`
	env      []string
	noDir    bool // leave KILN_EVIDENCE_DIR unset
	relDir   bool // give a relative one
}

type k23Result struct {
	k23Proc
	Files  int              // evidence files written
	Lines  []string         // canonical "record:engine:name" / "violation:kind", sorted
	Probes []map[string]any // what preload and tests appended to the probe log
}

func (s *k23Spike) run(r k23Run) k23Result {
	s.runs++
	scratch := filepath.Join(s.work, fmt.Sprintf("run-%02d", s.runs))
	evidence := filepath.Join(scratch, "evidence")
	s.must(os.MkdirAll(scratch, 0o755))
	s.must(os.Mkdir(evidence, 0o700)) // exclusive, as KILN23 section 3.3 asks
	probeLog := filepath.Join(scratch, "probe.jsonl")
	if r.root == "" {
		r.root = s.stage
	}
	pkg := filepath.Join(r.root, filepath.FromSlash(k23Base), "lz77")
	if r.preload == "" {
		r.preload = k23URL(filepath.Join(r.root, filepath.FromSlash(k23Base), "kiln-evidence", "dist", "preload.mjs"))
	}
	var args []string
	if !r.noImport {
		args = append(args, "--import", r.preload)
	}
	args = append(args, r.before...)
	if !r.noTest {
		args = append(args, "--test")
	}
	for _, c := range r.cases {
		args = append(args, "tests/"+c+".test.mjs")
	}
	env := []string{"KILN23_PROBE_LOG=" + probeLog}
	switch {
	case r.relDir:
		relative, err := filepath.Rel(pkg, evidence)
		if err != nil {
			relative = "relative-evidence"
		}
		env = append(env, "KILN_EVIDENCE_DIR="+relative)
	case !r.noDir:
		env = append(env, "KILN_EVIDENCE_DIR="+evidence)
	}
	out := k23Result{k23Proc: s.command(pkg, k23Env(append(env, r.env...)...), s.node, args...)}

	entries, err := os.ReadDir(evidence)
	s.must(err)
	out.Files = len(entries)
	out.Lines = []string{}
	for _, e := range entries {
		data, err := os.ReadFile(filepath.Join(evidence, e.Name()))
		s.must(err)
		for _, line := range strings.Split(strings.TrimSuffix(string(data), "\n"), "\n") {
			if line == "" {
				continue
			}
			var rec struct{ Engine, Test, Violation string }
			s.must(json.Unmarshal([]byte(line), &rec))
			if rec.Violation != "" {
				out.Lines = append(out.Lines, "violation:"+rec.Violation)
			} else {
				out.Lines = append(out.Lines, "record:"+rec.Engine+":"+rec.Test)
			}
		}
	}
	sort.Strings(out.Lines)
	probes, err := os.ReadFile(probeLog)
	if !errors.Is(err, fs.ErrNotExist) {
		s.must(err)
	}
	for _, line := range strings.Split(string(probes), "\n") {
		if line == "" {
			continue
		}
		var m map[string]any
		s.must(json.Unmarshal([]byte(line), &m))
		out.Probes = append(out.Probes, m)
	}
	return out
}

// seen summarises a run for a result, with the tail of the output only.
func (r k23Result) seen() map[string]any {
	tail := r.Output
	if len(tail) > 600 {
		tail = tail[len(tail)-600:]
	}
	m := map[string]any{"exit": r.Exit, "files": r.Files, "lines": r.Lines}
	if r.TimedOut {
		m["timedOut"] = true
	}
	if r.Exit != 0 {
		m["outputTail"] = tail
	}
	return m
}

func (r k23Result) where(kind string) []map[string]any {
	var found []map[string]any
	for _, p := range r.Probes {
		if p["where"] == kind {
			found = append(found, p)
		}
	}
	return found
}

// preloads is one entry per process that ran the preload (its first line).
func (r k23Result) preloads() []map[string]any {
	var found []map[string]any
	for _, p := range r.where("preload") {
		if _, ok := p["url"]; ok {
			found = append(found, p)
		}
	}
	return found
}

// refusals lists why each preload that ran declined to connect.
func (r k23Result) refusals() []string {
	var all []string
	for _, p := range r.where("preload") {
		if reason, ok := p["refused"].(string); ok {
			all = append(all, reason)
		}
	}
	sort.Strings(all)
	return all
}

// ---------------------------------------------------------------- the checks

// preloadProcesses asks which processes run an --import preload (section 3.2).
func (s *k23Spike) preloadProcesses() {
	two := []string{"procs-a", "procs-b"}
	coverage := []string{"--experimental-test-coverage"}
	for _, v := range []struct {
		id   string
		r    k23Run
		data bool // the spec only records this one
	}{
		{"cli", k23Run{cases: two}, false},
		{"cli-with-coverage", k23Run{cases: two, before: coverage}, false},
		{"node-options", k23Run{cases: two, noImport: true}, true},
	} {
		if v.data {
			preload := k23URL(filepath.Join(s.stage, filepath.FromSlash(k23Base), "kiln-evidence", "dist", "preload.mjs"))
			v.r.env = []string{"NODE_OPTIONS=--import=" + preload}
		}
		got := s.run(v.r)
		testFiles, inRunner, inTestFiles, elsewhere := map[any]bool{}, 0, 0, 0
		dirSeen := true
		for _, p := range got.where("testfile") {
			testFiles[p["pid"]] = true
			dirSeen = dirSeen && p["dirSeen"] == true
		}
		for _, p := range got.preloads() {
			switch {
			case p["pid"] == float64(got.PID):
				inRunner++
			case testFiles[p["pid"]]:
				inTestFiles++
			default:
				elsewhere++
			}
		}
		seen := got.seen()
		seen["testFiles"], seen["preloadInRunner"], seen["preloadInTestFiles"] = len(testFiles), inRunner, inTestFiles
		seen["preloadElsewhere"], seen["directorySeenByTestFiles"] = elsewhere, dirSeen
		seen["grandchildren"] = got.where("grandchild")
		if v.data {
			s.add("preload.processes."+v.id, "observed", "Linux: the test file's process and grandchildren, not the runner", seen)
			continue
		}
		s.holds("preload.processes."+v.id,
			got.Exit == 0 && len(testFiles) == 2 && inRunner == 0 && inTestFiles == 2 && elsewhere == 0 && dirSeen && got.Files == 2,
			"runs in the two test files' processes only, which have the variable and write one file each", seen)
	}

	for _, v := range []struct {
		id, reason string
		r          k23Run
	}{
		{"no-test-flag", "no-node-test-context", k23Run{cases: []string{"procs-b"}, noTest: true}},
		{"isolation-none", "no-node-test-context", k23Run{cases: two, before: []string{"--experimental-test-isolation=none"}}},
		{"unset-directory", "no-absolute-evidence-dir", k23Run{cases: two, noDir: true}},
		{"relative-directory", "no-absolute-evidence-dir", k23Run{cases: two, relDir: true}},
		{"preserve-symlinks-flag", "preserve-symlinks", k23Run{cases: []string{"identity"}, before: []string{"--preserve-symlinks"}}},
		{"preserve-symlinks-underscores", "preserve-symlinks", k23Run{cases: []string{"identity"}, before: []string{"--preserve_symlinks"}}},
		{"preserve-symlinks-env", "preserve-symlinks", k23Run{cases: []string{"identity"}, env: []string{"NODE_PRESERVE_SYMLINKS=1"}}},
		{"preserve-symlinks-node-options", "preserve-symlinks", k23Run{cases: []string{"identity"}, env: []string{"NODE_OPTIONS=--preserve-symlinks"}}},
	} {
		got := s.run(v.r)
		refused := got.refusals()
		ok := len(refused) > 0 && got.Files == 0
		for _, r := range refused {
			ok = ok && r == v.reason
		}
		seen := got.seen()
		seen["refused"] = refused
		s.holds("preload.refuses."+v.id, ok, "refuses to connect ("+v.reason+"), no evidence file", seen)
	}

	// What the symlink refusal is there to prevent.
	preload := k23URL(filepath.Join(s.stage, filepath.FromSlash(k23Base), "kiln-evidence", "dist", "preload.mjs")) + "?allow-preserve"
	got := s.run(k23Run{cases: []string{"identity"}, preload: preload, before: []string{"--preserve-symlinks"}})
	seen := got.seen()
	seen["test"] = got.where("test")
	s.holds("identity.control-preserve-symlinks", got.Files == 1 && len(got.Lines) == 0,
		"with the refusal switched off, --preserve-symlinks splits the engines: connected, but no record", seen)

	inherited := s.run(k23Run{cases: two, env: []string{"NODE_TEST_CONTEXT=child-v8"}})
	s.add("preload.runner-inherits-node-test-context", "observed", "Linux: runs no file and exits 0", map[string]any{
		"exit": inherited.Exit, "testFilesRun": len(inherited.where("testfile")), "files": inherited.Files})
}

// identity asks whether the preload and the tests get one instance of each
// engine, however the tree and the preload's own path are spelled.
func (s *k23Spike) identity() {
	preloadIn := func(root string) string {
		return filepath.Join(root, filepath.FromSlash(k23Base), "kiln-evidence", "dist", "preload.mjs")
	}
	check := func(id string, r k23Run, extra map[string]any) {
		r.cases = []string{"identity"}
		got := s.run(r)
		one := false
		var test []map[string]any = got.where("test")
		if len(test) == 1 {
			connected, _ := test[0]["connected"].(map[string]any)
			one = connected["pbt"] == true && connected["fuzz"] == true && connected["test-bootstrap"] == true
		}
		seen := got.seen()
		seen["test"], seen["preload"] = test, got.where("preload")
		for k, v := range extra {
			seen[k] = v
		}
		s.holds("identity."+id, got.Exit == 0 && one && slices.Equal(got.Lines, []string{"record:fuzz:s > p", "record:pbt:s > p"}),
			"one instance of each engine: every campaign is recorded", seen)
	}
	real, err := filepath.EvalSymlinks(s.stage)
	s.must(err)
	check("as-staged", k23Run{}, map[string]any{"stage": s.stage, "realpath": real})
	// On macOS the temporary directory is under /var, a link to /private/var;
	// run once by the resolved spelling too.
	check("resolved-path", k23Run{root: real}, map[string]any{"root": real})
	check("unresolved-preload-resolved-cwd", k23Run{root: real, preload: k23URL(preloadIn(s.stage))}, nil)

	// A work directory reached through a link of our own making, and a copy made
	// as Kiln stages one.  A Windows account without the privilege cannot make
	// either; the junction forms below still run there.
	alias := filepath.Join(s.work, "alias-symlink")
	if err := os.Symlink(s.stage, alias); err != nil {
		s.add("identity.symlinks", "not-run", "symbolic links can be made", err.Error())
	} else {
		check("through-symlinked-dir", k23Run{root: alias}, map[string]any{"root": alias})
		check("symlinked-preload-only", k23Run{preload: k23URL(preloadIn(alias))}, nil)
		moved := filepath.Join(s.work, "relocated")
		s.relocate(s.stage, moved, false)
		check("relocated-copy-symlinks", k23Run{root: moved}, nil)
	}

	s.identityWindows(check, preloadIn)

	vendored := s.run(k23Run{cases: []string{"vendored"}})
	s.holds("identity.control-vendored-copy", vendored.Exit == 0 && vendored.Files == 1 && len(vendored.Lines) == 0,
		"a vendored copy has no sink and records nothing", vendored.seen())
}

// identityWindows adds the spellings only Windows has: junctions, the drive
// letter's case, and 8.3 short names.
func (s *k23Spike) identityWindows(check func(string, k23Run, map[string]any), preloadIn func(string) string) {
	if runtime.GOOS != "windows" {
		return
	}
	alias := filepath.Join(s.work, "alias-junction")
	s.junction(alias, s.stage)
	check("through-junction-dir", k23Run{root: alias}, map[string]any{"root": alias})
	check("junction-preload-only", k23Run{preload: k23URL(preloadIn(alias))}, nil)

	moved := filepath.Join(s.work, "relocated-junctions")
	s.relocate(s.stage, moved, true)
	check("relocated-copy-junctions", k23Run{root: moved}, nil)

	path := preloadIn(s.stage)
	for _, v := range [][2]string{
		{"drive-letter-lower", strings.ToLower(path[:1]) + path[1:]},
		{"drive-letter-upper", strings.ToUpper(path[:1]) + path[1:]},
	} {
		check(v[0], k23Run{preload: k23URL(v[1])}, map[string]any{"preloadPath": v[1]})
	}
	short, err := k23ShortPath(path)
	if err != nil || strings.EqualFold(short, path) {
		s.add("identity.short-8.3-preload", "not-run", "no second copy through an 8.3 path",
			map[string]any{"path": path, "short": short, "error": fmt.Sprint(err)})
		return
	}
	check("short-8.3-preload", k23Run{preload: k23URL(short)}, map[string]any{"preloadPath": short})
}

// scenarios runs the body wrapper, AsyncLocalStorage, violation and concurrency
// cases.  Each has its own run, so its lines cannot be confused with another's.
func (s *k23Spike) scenarios() {
	const (
		second  = "violation:second-campaign"
		outside = "violation:outside-test"
		notTrue = "violation:not-true"
		option  = "violation:concurrency-option"
	)
	exact := func(lines ...string) func(k23Result) bool {
		if lines == nil {
			lines = []string{}
		}
		sort.Strings(lines)
		return func(r k23Result) bool { return slices.Equal(r.Lines, lines) }
	}
	// Some violation is there and nothing was credited.
	refusedWith := func(kind string) func(k23Result) bool {
		return func(r k23Result) bool {
			return slices.Contains(r.Lines, kind) &&
				!slices.ContainsFunc(r.Lines, func(l string) bool { return strings.HasPrefix(l, "record:") })
		}
	}
	zero := func(r k23Result) bool { return r.Exit == 0 }
	nonZero := func(r k23Result) bool { return r.Exit != 0 }
	any := func(k23Result) bool { return true }

	for _, c := range []struct {
		name, expected string
		lines, exit    func(k23Result) bool
	}{
		{"names", "each campaign recorded under its test's full name", exact("record:pbt:s > inner > q > r",
			"record:pbt:s > sync", "record:pbt:done style", "record:pbt:after awaits and timers"), zero},
		{"deferred", "a campaign in a timer left by another test is outside-test", refusedWith(outside), any},
		{"late-body", "the late body of a timed-out test is not credited", refusedWith(outside), nonZero},
		{"module-scope", "outside-test", exact(outside), zero},
		{"hook", "outside-test", exact(outside), zero},
		{"failed-then-passed", "not-true, then second-campaign; nothing credited", exact(notTrue, second), zero},
		{"twice", "one record and second-campaign", exact("record:pbt:p", second), zero},
		{"second-connect", "second-connect", exact("violation:second-connect"), zero},
		{"not-true", "three not-true lines", exact(notTrue, notTrue, notTrue), zero},
		{"sigkill", "the violation line survives SIGKILL and the run fails", exact(notTrue), nonZero},
		{"process-exit", "the violation line survives process.exit(0); Linux: runner exit 0", exact(notTrue), any},
		{"concurrency-caught", "describe, it and test each refuse the option and write it down", exact(option, option, option), zero},
		{"concurrency-uncaught", "refused: the run fails", exact(option), nonZero},
		{"concurrency-allowed", "1 and false are accepted", exact("record:pbt:a > p", "record:pbt:b > q"), zero},
		{"concurrent-detected", "overlapping bodies are detected (concurrent-test)",
			func(r k23Result) bool { return slices.Contains(r.Lines, "violation:concurrent-test") }, any},
	} {
		got := s.run(k23Run{cases: []string{c.name}})
		seen := got.seen()
		ok := c.lines(got) && c.exit(got) && !got.TimedOut && len(got.refusals()) == 0
		for _, p := range got.Probes {
			for _, key := range []string{"rootBeforeRanAtRegistration", "capturedFullNameGetter", "samePrototype"} {
				if value, present := p[key]; present && value != true {
					ok, seen[key] = false, value
				}
			}
		}
		s.holds("wrapper."+c.name, ok, c.expected, seen)
	}
}

func TestKiln23E0Spike(t *testing.T) {
	if os.Getenv("KILN23_E0_SPIKE") != "1" {
		t.Skip("manual KILN23 E0 spike: set KILN23_E0_SPIKE=1 (workflow kiln23-e0-spike.yml)")
	}
	// Not t.TempDir: its path holds the test's name, and a short one keeps
	// Windows path limits out of the way.
	work, err := os.MkdirTemp("", "k23-e0-")
	if err != nil {
		t.Fatalf("harness error: %v", err)
	}
	t.Cleanup(func() { os.RemoveAll(work) })
	// A Windows temporary directory is often spelled with 8.3 names.  Run the
	// spike under the long spelling, and try the short one as its own case.  (On
	// macOS the /var spelling is left as it is: that is the case to see.)
	if runtime.GOOS == "windows" {
		if work, err = filepath.EvalSymlinks(work); err != nil {
			t.Fatalf("harness error: %v", err)
		}
	}
	s := &k23Spike{t: t, work: work, stage: filepath.Join(work, "stage")}
	// Whatever was gathered is written even when a later step is a harness error.
	defer s.write()
	s.node, err = exec.LookPath("node")
	s.must(err)
	version := func(name string) string {
		return strings.TrimSpace(s.command(work, k23Env(), name, "--version").Output)
	}
	npm, err := exec.LookPath("npm")
	s.must(err)
	s.add("host", "observed", "the versions under test", map[string]string{
		"goos": runtime.GOOS, "goarch": runtime.GOARCH, "go": runtime.Version(), "node": version(s.node), "npm": version(npm)})

	s.buildStage(s.stage)
	s.describeLinks()
	s.preloadProcesses()
	s.identity()
	s.scenarios()
	s.reader()
}

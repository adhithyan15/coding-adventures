package pilot

import (
	"errors"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

func codes(r Report) string {
	var out []string
	for _, a := range r.Actions {
		for _, f := range a.Failures {
			out = append(out, f.Code)
		}
	}
	return strings.Join(out, " ")
}

func TestRunStagesOnlyWhatIsDeclared(t *testing.T) {
	w := newWorld(actions(), fakePack{judge: func(a kp.Action, r kp.TestRunResult, read kp.Reader, _ kp.Lister, v *kp.Verdict) {
		v.Coverage = []kp.Coverage{{File: "f", Line: 10000, Branch: 9605}}
		v.Tests = []kp.Test{{Name: "t", Passed: true}}
	}})
	r, err := w.run()
	if err != nil || !r.Passed || r.Pack != "fake" || r.Tools["script"] != "1" || len(r.ToolRoots) != 1 {
		t.Fatal(r, err)
	}
	test := w.trees.made["test"]
	for _, absent := range []string{root + "README", "other"} {
		if _, ok := test.entries[absent]; ok {
			t.Error("staged " + absent)
		}
	}
	for _, present := range []string{root + "m", root + "src/a", "code/packages/x/z/f", root + "deps/lib", root + "deps/link"} {
		if _, ok := test.entries[present]; !ok {
			t.Error("not staged " + present)
		}
	}
	// Source digests only: the used outputs are not inputs.
	if in := r.Actions[1].Inputs; len(in) != 3 || in[root+"m"] != sumOf("manifest") {
		t.Error(r.Actions[1].Inputs)
	}
	for _, c := range w.runner.seen {
		env := strings.Join(c.Env, "\n")
		if strings.Contains(env, "SECRET") || !strings.Contains(env, "SystemRoot=s") || !strings.Contains(env, "PATH=/bin") {
			t.Error(env)
		}
		if network := c.Action == "get"; strings.Contains(env, "HTTPS_PROXY") != network || strings.Contains(env, "EXTRA=e") != network || c.Network != network {
			t.Error(c.Action, env)
		}
	}
	all := strings.Join(w.report.info, "\n")
	if !strings.Contains(all, "coverage f: line 100.00 branch 96.05") || !strings.Contains(all, "action test: passed (1 tests)") {
		t.Error(all)
	}
}

func TestRunVerdicts(t *testing.T) {
	type hook func(d *memDir, c Command) (Output, error)
	does := func(f func(d *memDir)) hook {
		return func(d *memDir, _ Command) (Output, error) { f(d); return Output{}, nil }
	}
	for name, c := range map[string]struct {
		code string
		test hook
		pack fakePack
	}{
		"a step that fails": {code: "exit-status", test: func(*memDir, Command) (Output, error) {
			return Output{ExitCode: 1, Stderr: []byte(strings.Repeat("x\n", logTail))}, nil
		}},
		"changed input":    {code: "staged-input-changed", test: does(func(d *memDir) { d.put(root+"m", "edited") })},
		"deleted input":    {code: "staged-input-deleted", test: does(func(d *memDir) { delete(d.entries, root+"src/a") })},
		"new file":         {code: "undeclared-output", test: does(func(d *memDir) { d.put(root+"stray", "s") })},
		"a socket":         {code: "undeclared-output", test: does(func(d *memDir) { d.entries[root+"out/s"] = Entry{Kind: Other} })},
		"an escaping link": {code: "undeclared-output", test: does(func(d *memDir) { d.entries[root+"out/l"] = Entry{Kind: Link, Target: "/etc"} })},
		"the pack refuses": {code: "no", pack: fakePack{judge: func(a kp.Action, _ kp.TestRunResult, _ kp.Reader, _ kp.Lister, v *kp.Verdict) {
			if a.Name == "test" {
				v.Fail("no", "why")
			}
		}}},
	} {
		t.Run(name, func(t *testing.T) {
			w := newWorld(actions(), c.pack)
			if c.test != nil {
				w.runner.act["test"] = c.test
			}
			r, err := w.run()
			if err != nil || r.Passed || !strings.Contains(codes(r), c.code) || len(w.report.problems) == 0 {
				t.Fatal(codes(r), err)
			}
		})
	}
}

func TestManyChangesAreCapped(t *testing.T) {
	after := map[string]Entry{}
	for i := 0; i < 40; i++ {
		after[strings.Repeat("a", i+1)] = Entry{Kind: RegularFile}
	}
	if got := changed(nil, after, nil); len(got) != 20 {
		t.Fatal(len(got))
	}
}

func TestAFailureStopsWhatDependsOnIt(t *testing.T) {
	w := newWorld(actions(), fakePack{})
	w.runner.act["get"] = func(*memDir, Command) (Output, error) { return Output{ExitCode: 2}, nil }
	r, err := w.run()
	if err != nil || r.Passed || r.Actions[1].Status != NotRun || !strings.Contains(codes(r), "dependency-not-passed") {
		t.Fatal(r, err)
	}
}

func TestTheRunResultIsHandedToTheJudge(t *testing.T) {
	var got kp.TestRunResult
	pack := fakePack{
		change: func(f *kp.Fragment) {
			f.Actions[1].CoverageFile = "cov"
			f.Actions[1].Argv = [][]string{{"run", "--to={tmp}/cov"}}
		},
		judge: func(a kp.Action, r kp.TestRunResult, _ kp.Reader, _ kp.Lister, _ *kp.Verdict) {
			if a.Name == "test" {
				got = r
			}
		},
	}
	w := newWorld(actions(), pack)
	w.runner.act["test"] = func(d *memDir, c Command) (Output, error) {
		if c.Argv[1] != "--to=/tmp/t/cov" {
			t.Error(c.Argv)
		}
		d.data["tmp/cov"] = "records"
		return Output{Stdout: []byte("tap")}, nil
	}
	if _, err := w.run(); err != nil || string(got.TAP) != "tap" || string(got.LCOV) != "records" || got.Status != 0 {
		t.Fatal(got, err)
	}
}

func TestTruncatedOrShortRunsFail(t *testing.T) {
	w := newWorld(actions(), fakePack{change: func(f *kp.Fragment) {
		f.Actions[0].Argv = append(f.Actions[0].Argv, []string{"run", "more"})
	}})
	w.runner.act["get"] = func(*memDir, Command) (Output, error) { return Output{ExitCode: 3, Truncated: true}, nil }
	r, err := w.run()
	if err != nil || !strings.Contains(codes(r), "not-run output-truncated exit-status") {
		t.Fatal(codes(r), err)
	}
}

func TestPackReader(t *testing.T) {
	var checked bool
	w := newWorld(actions(), fakePack{judge: func(a kp.Action, _ kp.TestRunResult, read kp.Reader, list kp.Lister, _ *kp.Verdict) {
		if a.Name != "test" {
			return
		}
		checked = true
		for _, ok := range []string{"m", "README", "../../x/z/f"} {
			if _, err := read.ReadFile(ok); err != nil {
				t.Error(err)
			}
		}
		for _, bad := range []string{"../../../../other", "../../x/z/other", "src/../m", "/etc/passwd"} {
			if _, err := read.ReadFile(bad); err == nil {
				t.Error("read " + bad)
			}
		}
		if g, err := read.Glob("src/**"); err != nil || len(g) != 2 {
			t.Error(g, err)
		}
		top, err := list.List(".")
		if err != nil || len(top) != 4 || top[0] != (kp.Entry{Name: "CHANGELOG.d", Kind: kp.Dir}) || top[1].Kind != kp.File {
			t.Error(top, err)
		}
		if src, err := list.List("src"); err != nil || len(src) != 2 || src[1] != (kp.Entry{Name: "link", Kind: kp.Other}) {
			t.Error(src, err)
		}
		for _, bad := range []string{"..", "../x", "/", "src/"} {
			if _, err := list.List(bad); err == nil {
				t.Error("listed " + bad)
			}
		}
	}})
	// A tracked path that cannot be read, as a link cannot, and is no input.
	w.files.files[root+"src/link"] = "x"
	w.files.broken[root+"src/link"] = true
	d := actions()
	d["test"]["inputs"] = []string{"m", "src/a", "../../x/z/f"}
	name, data := shard("x/y", d)
	for f := range w.files.files {
		if strings.Contains(f, "CHANGELOG.d/") {
			delete(w.files.files, f)
		}
	}
	w.files.files[root+"CHANGELOG.d/"+name] = data
	if _, err := w.run(); err != nil || !checked {
		t.Fatal(err)
	}
}

func TestPlanningRefusals(t *testing.T) {
	boom := errors.New("boom")
	edit := func(f func(*kp.Fragment)) fakePack { return fakePack{change: f} }
	cases := map[string]func() *world{
		"a bad name":      func() *world { w := newWorld(actions(), fakePack{}); w.config.Package = "x"; return w },
		"listing fails":   func() *world { w := newWorld(actions(), fakePack{}); w.files.listErr = boom; return w },
		"no such package": func() *world { w := newWorld(actions(), fakePack{}); w.config.Package = "x/none"; return w },
		"unreadable shard": func() *world {
			w := newWorld(actions(), fakePack{})
			for f := range w.files.files {
				w.files.broken[f] = strings.Contains(f, "CHANGELOG.d/")
			}
			return w
		},
		"a corrupt shard": func() *world {
			w := newWorld(actions(), fakePack{})
			w.files.files[root+"CHANGELOG.d/kiln-0.json"] = "{}"
			return w
		},
		"nothing declared": func() *world { return newWorld(map[string]map[string]any{"gone": nil}, fakePack{}) },
		"no pack":          func() *world { w := newWorld(actions(), fakePack{}); w.config.Packs = nil; return w },
		"two packs": func() *world {
			w := newWorld(actions(), fakePack{})
			w.config.Packs = append(w.config.Packs, w.config.Packs[0])
			return w
		},
		"expand fails": func() *world { return newWorld(actions(), fakePack{expandErr: boom}) },
		"an extra action": func() *world {
			return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions = append(f.Actions, f.Actions[0]) }))
		},
		"a missing action": func() *world { return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions = f.Actions[1:] })) },
		"inputs rewritten": func() *world {
			return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions[1].Inputs = []string{"**"} }))
		},
		"nothing to run": func() *world { return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions[0].Argv = nil })) },
		"an undeclared tool": func() *world {
			return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions[0].Argv = [][]string{{"sh"}} }))
		},
		"exec with network": func() *world { return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions[1].Network = true })) },
		"no tests at all": func() *world {
			d := actions()
			d["test"]["tests"] = []string{}
			return newWorld(d, fakePack{})
		},
		"a cycle": func() *world {
			d := actions()
			d["get"]["uses"] = []string{"test"}
			return newWorld(d, fakePack{})
		},
		"an unknown use": func() *world {
			d := actions()
			d["get"]["uses"] = []string{"nope"}
			return newWorld(d, fakePack{})
		},
		"lookup fails":       func() *world { w := newWorld(actions(), fakePack{}); w.runner.lookup = boom; return w },
		"a probe cannot run": func() *world { w := newWorld(actions(), fakePack{}); w.runner.runErr = boom; return w },
		"wrong version": func() *world {
			w := newWorld(actions(), fakePack{})
			w.runner.probe["version"] = Output{Stdout: []byte("2")}
			return w
		},
		"locating fails": func() *world {
			w := newWorld(actions(), fakePack{})
			w.runner.probe["locate"] = Output{ExitCode: 1}
			return w
		},
		"root fails": func() *world {
			w := newWorld(actions(), fakePack{})
			w.runner.probe["root"] = Output{Stdout: []byte("a\nb")}
			return w
		},
		"an empty probe": func() *world { return newWorld(actions(), edit(func(f *kp.Fragment) { f.Tools[0].Probe = nil })) },
		"unknown in probe": func() *world {
			return newWorld(actions(), edit(func(f *kp.Fragment) { f.Tools[0].Probe = []string{"run", "{nope}"} }))
		},
		"unknown in argv": func() *world {
			return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions[0].Argv[0][1] = "{nope}" }))
		},
		"input matches none": func() *world {
			d := actions()
			d["test"]["inputs"] = []string{"nothing"}
			return newWorld(d, fakePack{})
		},
		"input leaves": func() *world {
			d := actions()
			d["test"]["inputs"] = []string{"../../../../../x"}
			return newWorld(d, fakePack{})
		},
		"output leaves": func() *world {
			d := actions()
			d["get"]["outputs"] = []string{"../../../../../x"}
			return newWorld(d, fakePack{})
		},
		"cwd leaves": func() *world {
			return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions[0].Dir = "../../../../.." }))
		},
		"absent leaves": func() *world {
			return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions[0].Absent = []string{"../../../../../x"} }))
		},
		"absent but staged": func() *world {
			return newWorld(actions(), edit(func(f *kp.Fragment) { f.Actions[0].Absent = []string{"m"} }))
		},
		"the judge errs": func() *world { return newWorld(actions(), fakePack{judgeErr: boom}) },
		"the runner errs": func() *world {
			w := newWorld(actions(), fakePack{})
			w.runner.act["get"] = func(*memDir, Command) (Output, error) { return Output{}, boom }
			return w
		},
		"staged input unreadable": func() *world { w := newWorld(actions(), fakePack{}); w.files.broken[root+"m"] = true; return w },
		"an output that cannot be passed on": func() *world {
			w := newWorld(actions(), fakePack{})
			w.runner.act["get"] = func(d *memDir, _ Command) (Output, error) {
				d.entries[root+"deps/s"] = Entry{Kind: Other}
				return Output{}, nil
			}
			// Let the fetch itself pass so that the use is reached.
			return w
		},
		"an output clashing with an input": func() *world {
			d := actions()
			d["get"]["outputs"] = []string{"m", "deps/**"}
			return newWorld(d, fakePack{})
		},
	}
	// Trees that fail, by tree and method.
	for _, f := range []string{"test readtmp", "probe create", "get create", "get write:" + root + "m", "get entries", "get mkdir",
		"test read:" + root + "deps/lib", "test link", "test write:" + root + "deps/lib", "get read:" + root + "deps/lib"} {
		tree, method, _ := strings.Cut(f, " ")
		if f == "test read:"+root+"deps/lib" {
			tree = "get"
		}
		if f == "get read:"+root+"deps/lib" {
			continue
		}
		cases["tree "+f] = func() *world {
			w := newWorld(actions(), fakePack{change: func(f *kp.Fragment) { f.Actions[1].CoverageFile = "c" }})
			w.trees.fail[tree] = map[string]error{method: boom}
			return w
		}
	}
	for name, build := range cases {
		t.Run(name, func(t *testing.T) {
			r, err := build().run()
			if err == nil && r.Passed {
				t.Fatal("passed")
			}
		})
	}
}

func TestSmallThings(t *testing.T) {
	if percent(5) != "0.05" || percent(9605) != "96.05" || percent(10000) != "100.00" {
		t.Error("percent")
	}
	if inside("a/l", "../../x") || inside("a/l", "c:x") || !inside("a/l", "../b") {
		t.Error("inside")
	}
	env := environment(Config{Getenv: func(string) string { return "" }},
		tools{paths: map[string]string{"a": `C:\n\a.exe`, "b": `C:\m\b.exe`, "c": "c"}}, "t", kp.Action{})
	if env[0] != `PATH=C:\n;C:\m` {
		t.Error(env[0])
	}
}

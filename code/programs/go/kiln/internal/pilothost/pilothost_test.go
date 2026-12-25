package pilothost

import (
	"context"
	"io/fs"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

func newDir(t *testing.T) (*Trees, pilot.Dir) {
	t.Helper()
	trees, err := NewTrees(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = trees.Close() })
	d, err := trees.Create("x")
	if err != nil {
		t.Fatal(err)
	}
	return trees, d
}

func TestWriteReadAndEntries(t *testing.T) {
	trees, d := newDir(t)
	if err := d.Write("a/b", []byte("hello"), false); err != nil {
		t.Fatal(err)
	}
	if err := d.Write("a/b", []byte("again"), false); err == nil {
		t.Fatal("overwrote a file")
	}
	if err := d.Write("run", nil, true); err != nil {
		t.Fatal(err)
	}
	if err := d.MkdirAll("empty/dir"); err != nil {
		t.Fatal(err)
	}
	if got, err := d.Read("a/b"); err != nil || string(got) != "hello" {
		t.Fatal(got, err)
	}
	e, err := d.Entries()
	if err != nil || len(e) != 2 || e["a/b"].Kind != pilot.RegularFile || len(e["a/b"].Sum) != 64 {
		t.Fatal(e, err)
	}
	if runtime.GOOS != "windows" && (!e["run"].Executable || e["a/b"].Executable) {
		t.Error("mode", e)
	}
	if d.Path("a/b") == "" || !strings.HasSuffix(d.Path("a/b"), filepath.Join("a", "b")) {
		t.Error(d.Path("a/b"))
	}
	// Nothing leaves the tree.
	for _, bad := range []string{"../x", "/etc/passwd"} {
		if err := d.Write(bad, nil, false); err == nil {
			t.Error("wrote " + bad)
		}
		if _, err := d.Read(bad); err == nil {
			t.Error("read " + bad)
		}
		if err := d.MkdirAll(bad); err == nil {
			t.Error("made " + bad)
		}
		if err := d.Link(bad, "t"); err == nil {
			t.Error("linked " + bad)
		}
	}
	if err := trees.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := d.Read("a/b"); err == nil {
		t.Error("the tree survived Close")
	}
	if _, err := d.ReadTmp("x"); err == nil {
		t.Error("the scratch directory survived Close")
	}
	if err := d.Write("y", nil, false); err == nil {
		t.Error("wrote after Close")
	}
}

func TestLinksAreNeverFollowed(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("symbolic links need a privilege on Windows")
	}
	_, d := newDir(t)
	if err := d.Write("target", []byte("t"), false); err != nil {
		t.Fatal(err)
	}
	if err := d.Link("sub/link", "../target"); err != nil {
		t.Fatal(err)
	}
	if err := d.Link("abs", d.Path("target")); err != nil {
		t.Fatal(err)
	}
	if err := d.Link("out", "/etc"); err != nil {
		t.Fatal(err)
	}
	e, err := d.Entries()
	if err != nil || e["sub/link"] != (pilot.Entry{Kind: pilot.Link, Target: "../target"}) ||
		e["abs"].Target != "target" || e["out"].Target != "/etc" || e["out/passwd"].Kind != 0 {
		t.Fatal(e, err)
	}
	if _, err := d.Read("out/passwd"); err == nil {
		t.Fatal("read through a link out of the tree")
	}
}

func TestReadTmp(t *testing.T) {
	_, d := newDir(t)
	if got, err := d.ReadTmp("absent"); got != nil || err != nil {
		t.Fatal(got, err)
	}
	if err := os.WriteFile(filepath.Join(d.Tmp(), "f"), []byte("x"), 0o600); err != nil {
		t.Fatal(err)
	}
	if got, err := d.ReadTmp("f"); string(got) != "x" || err != nil {
		t.Fatal(got, err)
	}
	if err := os.Mkdir(filepath.Join(d.Tmp(), "dir"), 0o700); err != nil {
		t.Fatal(err)
	}
	if got, err := d.ReadTmp("dir"); got != nil || err != nil {
		t.Fatal(got, err)
	}
}

func TestNewTreesNeedsItsParent(t *testing.T) {
	if _, err := NewTrees(filepath.Join(t.TempDir(), "absent")); err == nil {
		t.Fatal("made")
	}
}

// helper is this test binary run again as the program under the runner.
func helper(mode string) pilot.Command {
	return pilot.Command{Argv: []string{os.Args[0], "-test.run=TestHelperProcess", "--", mode}, Env: []string{"HELPER=1"}}
}

func TestHelperProcess(t *testing.T) {
	if os.Getenv("HELPER") != "1" {
		return
	}
	switch os.Args[len(os.Args)-1] {
	case "fail":
		_, _ = os.Stderr.WriteString("bad")
		os.Exit(3)
	case "flood":
		for i := 0; i < 4; i++ {
			_, _ = os.Stdout.WriteString("0123456789")
		}
		os.Exit(0)
	case "leave":
		child := exec.Command(os.Args[0], "-test.run=TestHelperProcess", "--", "write-later")
		child.Env = os.Environ()
		if err := child.Start(); err != nil {
			os.Exit(4)
		}
		os.Exit(0)
	case "write-later":
		time.Sleep(500 * time.Millisecond)
		_ = os.WriteFile(os.Getenv("LATE"), nil, 0o600)
		os.Exit(0)
	case "sleep":
		time.Sleep(30 * time.Second)
	case "env":
		_, _ = os.Stdout.WriteString(strings.Join(os.Environ(), ";"))
		os.Exit(0)
	}
}

func TestRunner(t *testing.T) {
	ctx := context.Background()
	r := NewRunner()
	out, err := r.Run(ctx, helper("fail"))
	if err != nil || out.ExitCode != 3 || !strings.HasPrefix(string(out.Stderr), "bad") {
		t.Fatal(out, err)
	}
	// Nothing of this process's environment is inherited.
	t.Setenv("PILOT_SECRET", "x")
	out, err = r.Run(ctx, helper("env"))
	if err != nil || strings.Contains(string(out.Stdout), "PILOT_SECRET") {
		t.Fatal(string(out.Stdout), err)
	}
	r.Limit = 15
	if out, err = r.Run(ctx, helper("flood")); err != nil || !out.Truncated || len(out.Stdout) != 15 {
		t.Fatal(out, err)
	}
	r.Timeout = 200 * time.Millisecond
	if _, err = r.Run(ctx, helper("sleep")); err == nil {
		t.Fatal("no timeout")
	}
	if _, err = NewRunner().Run(ctx, pilot.Command{}); err == nil {
		t.Fatal("ran nothing")
	}
	if _, err = NewRunner().Run(ctx, pilot.Command{Argv: []string{filepath.Join(t.TempDir(), "absent")}}); err == nil {
		t.Fatal("ran an absent program")
	}
	if _, err := r.LookPath("go"); err != nil {
		t.Fatal(err)
	}
	if _, err := r.LookPath("no-such-program-anywhere"); err == nil {
		t.Fatal("found")
	}
}

func TestOtherKindsAndFailures(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("unix sockets and fifos are not the Windows case")
	}
	// A short parent: socket paths are limited in length.
	parent, err := os.MkdirTemp("", "p")
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = os.RemoveAll(parent) }()
	trees, err := NewTrees(parent)
	if err != nil {
		t.Fatal(err)
	}
	d, err := trees.Create("x")
	if err != nil {
		t.Fatal(err)
	}
	l, err := net.Listen("unix", filepath.Join(d.Path("."), "s"))
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = l.Close() }()
	if e, err := d.Entries(); err != nil || e["s"].Kind != pilot.Other {
		t.Fatal(e, err)
	}
	// A name too long for the file system is an error, not an absent report.
	if _, err := d.ReadTmp(strings.Repeat("n", 4096)); err == nil {
		t.Fatal("read an impossible name")
	}
	// The private directory replaced by a file: no tree can be made.
	if err := trees.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := d.Entries(); err == nil {
		t.Fatal("walked a missing tree")
	}
	if err := os.WriteFile(trees.base, nil, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := trees.Create("y"); err == nil {
		t.Fatal("made a tree under a file")
	}
}

// The walk can see an entry that has changed by the time it is described.
func TestDescribeAChangedEntry(t *testing.T) {
	root := t.TempDir()
	d := dir{root: root, limits: DefaultLimits}
	plain := filepath.Join(root, "plain")
	if err := os.WriteFile(plain, nil, 0o600); err != nil {
		t.Fatal(err)
	}
	// Reported as a link but no longer one (also a Windows reparse point that
	// cannot be read).
	if e, _, err := d.describe(plain, fs.ModeSymlink); err != nil || e.Kind != pilot.Other {
		t.Fatal(e, err)
	}
	if _, _, err := d.describe(filepath.Join(root, "gone"), 0); err == nil {
		t.Fatal("described a missing file")
	}
	if _, _, err := d.describe(root, 0); err == nil {
		t.Fatal("hashed a directory")
	}
}

func TestReadingATreeIsBounded(t *testing.T) {
	trees, err := NewTrees(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = trees.Close() })
	for name, c := range map[string]struct {
		limits Limits
		ok     bool
	}{
		"within":     {Limits{Read: 4, File: 4, Total: 8, Entries: 2}, true},
		"read":       {Limits{Read: 3, File: 4, Total: 8, Entries: 2}, false},
		"one file":   {Limits{Read: 4, File: 3, Total: 8, Entries: 2}, false},
		"all files":  {Limits{Read: 4, File: 4, Total: 7, Entries: 2}, false},
		"file count": {Limits{Read: 4, File: 4, Total: 8, Entries: 1}, false},
	} {
		trees.Limits = c.limits
		d, err := trees.Create("x")
		if err != nil {
			t.Fatal(err)
		}
		for _, f := range []string{"a", "b"} {
			if err := d.Write(f, []byte("1234"), false); err != nil {
				t.Fatal(err)
			}
		}
		if err := os.WriteFile(filepath.Join(d.Tmp(), "lcov.info"), []byte("1234"), 0o600); err != nil {
			t.Fatal(err)
		}
		_, walked := d.Entries()
		_, read := d.Read("a")
		_, tmp := d.ReadTmp("lcov.info")
		if got := walked == nil && read == nil && tmp == nil; got != c.ok {
			t.Error(name, walked, read, tmp)
		}
	}
	if DefaultLimits.Read != 16<<20 {
		t.Error("the read limit moved")
	}
}

// What a command leaves running is ended with it, before the tree is read.
func TestNothingOutlivesACommand(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("no Job Object yet: a documented gap (process_windows.go)")
	}
	late := filepath.Join(t.TempDir(), "late")
	c := helper("leave")
	c.Env = append(c.Env, "LATE="+late)
	if out, err := NewRunner().Run(context.Background(), c); err != nil || out.ExitCode != 0 {
		t.Fatal(out, err)
	}
	time.Sleep(1500 * time.Millisecond)
	if _, err := os.Stat(late); err == nil {
		t.Fatal("a process left behind wrote after the command ended")
	}
}

// The raw coverage directory is written by the command that ran, so it is read
// within limits and without following anything.
func TestReadTmpDir(t *testing.T) {
	_, made := newDir(t)
	d := made.(dir)
	d.limits.TmpFiles, d.limits.TmpBytes = 2, 4
	put := func(dirName, name, data string) {
		t.Helper()
		if err := os.MkdirAll(filepath.Join(d.Tmp(), dirName), 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(d.Tmp(), dirName, name), []byte(data), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	if got, err := d.ReadTmpDir("absent"); got != nil || err != nil {
		t.Fatal(got, err)
	}
	put("ok", "b.json", "22")
	put("ok", "a.json", "1")
	if got, err := d.ReadTmpDir("ok"); err != nil || len(got) != 2 || string(got[0]) != "1" || string(got[1]) != "22" {
		t.Fatal(got, err)
	}
	put("many", "a.json", "")
	put("many", "b.json", "")
	put("many", "c.json", "")
	put("big", "a.json", "123")
	put("big", "b.json", "45")
	put("other", "a.txt", "1")
	put("sub/deeper.json", "x.json", "1")
	put("file", "x.json", "1")
	for _, name := range []string{"many", "big", "other", "sub", "file/x.json"} {
		if got, err := d.ReadTmpDir(name); err == nil {
			t.Error(name, got)
		}
	}
	if runtime.GOOS != "windows" {
		if err := os.Symlink(filepath.Join(d.Tmp(), "ok"), filepath.Join(d.Tmp(), "linked")); err != nil {
			t.Fatal(err)
		}
		if err := os.MkdirAll(filepath.Join(d.Tmp(), "links"), 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.Symlink(filepath.Join(d.Tmp(), "ok", "a.json"), filepath.Join(d.Tmp(), "links", "a.json")); err != nil {
			t.Fatal(err)
		}
		for _, name := range []string{"linked", "links"} {
			if got, err := d.ReadTmpDir(name); err == nil {
				t.Error(name, got)
			}
		}
	}
}

func TestTheScratchDirectoryIsNotFollowedAsALink(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("making a link needs a privilege")
	}
	_, d := newDir(t)
	elsewhere := t.TempDir()
	if err := os.WriteFile(filepath.Join(elsewhere, "x.json"), []byte("1"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(d.Tmp()); err != nil {
		t.Fatal(err)
	}
	for _, target := range []string{elsewhere, "root"} {
		if err := os.Symlink(target, d.Tmp()); err != nil {
			t.Fatal(err)
		}
		if got, err := d.ReadTmp("x.json"); err == nil {
			t.Error(target, got)
		}
		if got, err := d.ReadTmpDir("."); err == nil {
			t.Error(target, got)
		}
		if err := os.Remove(d.Tmp()); err != nil {
			t.Fatal(err)
		}
	}
}

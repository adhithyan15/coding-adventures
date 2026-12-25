package source

// errpath_test.go -- #22449: no error of this package repeats a name from the
// disk, or a word of git's, byte for byte.
//
// Every case below reaches one return site with a name that holds a newline,
// an ESC and U+202E (RIGHT-TO-LEFT OVERRIDE, which is not a control character
// and so survives short(); only strconv.Quote makes it visible).  Each case
// also carries its NEGATIVE CONTROL: the error the same operation gives
// straight from os, which is what these sites returned before, must FAIL the
// check.  A check that passed both would prove nothing.

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"syscall"
	"testing"
)

const hostileName = "h\n\x1b[31m\u202ez"

// unprintable returns the first rune of text that must never reach a log.
func unprintable(text string) (rune, bool) {
	for _, r := range text {
		if r < 0x20 || r == 0x7f || r == '\u202e' {
			return r, true
		}
	}
	return 0, false
}

// checkQuoted asserts the three properties of a fixed site: the message is
// printable, it still names the file (as the escaped text), and the cause
// still wraps.  raw is the negative control.
func checkQuoted(t *testing.T, err, cause, raw error) {
	t.Helper()
	if err == nil || raw == nil {
		t.Fatalf("no error to check: err=%v, control=%v", err, raw)
	}
	if r, bad := unprintable(err.Error()); bad {
		t.Errorf("%U reached the message %q", r, err.Error())
	}
	if !strings.Contains(err.Error(), `\u202e`) {
		t.Errorf("the message does not name the file: %q", err.Error())
	}
	if !errors.Is(err, cause) {
		t.Errorf("errors.Is(%q, %v) = false", err.Error(), cause)
	}
	var pe *fs.PathError
	if errors.As(err, &pe) {
		t.Errorf("a *fs.PathError with a raw path is still in the chain: %q", pe.Path)
	}
	if _, bad := unprintable(raw.Error()); !bad {
		t.Errorf("negative control: the raw error %q passes the check", raw.Error())
	}
}

// skipNoHostileNames: Windows file names cannot hold control characters.
func skipNoHostileNames(t *testing.T) {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("Windows refuses these names")
	}
}

func openRoot(t *testing.T, dir string) *os.Root {
	t.Helper()
	root, err := os.OpenRoot(dir)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { root.Close() })
	return root
}

// The root directory itself does not exist: every os.OpenRoot site that a
// caller can reach.  The directory is relative so that its hostile part is
// within the 40 runes the message keeps.
func TestOpenRootErrorsQuoteTheDirectory(t *testing.T) {
	skipNoHostileNames(t)
	_, raw := os.OpenRoot(hostileName)
	for name, call := range map[string]func() error{
		"Folder.Files (loadIgnore)": func() error { _, err := NewFolder(hostileName).Files("", nil); return err },
		"Folder.Describe":           func() error { _, err := NewFolder(hostileName).Describe("a"); return err },
		"Folder.Open":               func() error { _, err := NewFolder(hostileName).Open("a"); return err },
		"Git.Open":                  func() error { _, err := NewGit(hostileName).Open("a"); return err },
		"readLinkInfo":              func() error { _, err := readLinkInfo(hostileName, "a"); return err },
	} {
		t.Run(name, func(t *testing.T) { checkQuoted(t, call(), fs.ErrNotExist, raw) })
	}
}

// A missing file: the Lstat sites of Describe, openRegularIn and digestEntry.
func TestLstatErrorsQuoteThePath(t *testing.T) {
	skipNoHostileNames(t)
	dir := t.TempDir()
	root := openRoot(t, dir)
	_, raw := root.Lstat(hostileName)
	for name, call := range map[string]func() error{
		"Folder.Describe": func() error { _, err := NewFolder(dir).Describe(hostileName); return err },
		"openRegularIn":   func() error { _, err := NewFolder(dir).Open(hostileName); return err },
		"digestEntry":     func() error { _, _, err := digestEntry(root, hostileName); return err },
	} {
		t.Run(name, func(t *testing.T) { checkQuoted(t, call(), fs.ErrNotExist, raw) })
	}
}

// Readlink of something that is not a link, which is what Git.Describe meets
// when the index says "symlink" and the work tree holds a regular file.
// linkTarget is the one Readlink site; Folder.Describe and digestEntry call
// it too.
func TestReadlinkErrorsQuoteThePath(t *testing.T) {
	skipNoHostileNames(t)
	dir := t.TempDir()
	writeTree(t, dir, map[string]string{hostileName: "x"})
	_, raw := openRoot(t, dir).Readlink(hostileName)
	_, err := readLinkInfo(dir, hostileName)
	checkQuoted(t, err, syscall.EINVAL, raw)
}

// deniedRoot stats like the real root and refuses every open.  A real
// permission failure cannot be arranged when the tests run as root, so the
// refusal is injected.
type deniedRoot struct{ *os.Root }

func (deniedRoot) Open(name string) (*os.File, error) {
	return nil, &fs.PathError{Op: "openat", Path: name, Err: syscall.EACCES}
}

func TestOpenErrorsQuoteThePath(t *testing.T) {
	skipNoHostileNames(t)
	dir := t.TempDir()
	writeTree(t, dir, map[string]string{hostileName: "x"})
	root := deniedRoot{openRoot(t, dir)}
	_, raw := root.Open(hostileName)
	_, err := openRegularIn(root, hostileName)
	checkQuoted(t, err, fs.ErrPermission, raw)
}

// The handle itself: Read and Close errors of the file Open gives out.
// Using it after Close is the failure that needs no broken disk.
func TestOpenedFileErrorsQuoteThePath(t *testing.T) {
	skipNoHostileNames(t)
	dir := t.TempDir()
	writeTree(t, dir, map[string]string{hostileName: "body"})
	rc, err := NewFolder(dir).Open(hostileName)
	if err != nil {
		t.Fatal(err)
	}
	// The happy path is unchanged: all the bytes, then a bare io.EOF.
	if b, err := io.ReadAll(rc); err != nil || string(b) != "body" {
		t.Fatalf("read %q, %v", b, err)
	}
	if n, err := rc.Read(make([]byte, 1)); n != 0 || err != io.EOF {
		t.Fatalf("at the end: %d, %v; want 0, io.EOF", n, err)
	}
	if err := rc.Close(); err != nil {
		t.Fatal(err)
	}
	// The control names the file as os.Root does: relative is enough.
	t.Chdir(dir)
	f, err := os.Open(hostileName)
	if err != nil {
		t.Fatal(err)
	}
	f.Close()
	_, rawRead := f.Read(make([]byte, 1))
	_, readErr := rc.Read(make([]byte, 1))
	checkQuoted(t, readErr, fs.ErrClosed, rawRead)
	checkQuoted(t, rc.Close(), fs.ErrClosed, f.Close())
}

// Folder.list: an error WalkDir hands to its callback.  Permission cannot be
// refused to root, so the failure is a directory whose full path is longer
// than the system allows (ENAMETOOLONG).  The tree is built one level at a
// time through os.Root, which never needs the long path.
func TestWalkErrorsQuoteThePath(t *testing.T) {
	skipNoHostileNames(t)
	dir := t.TempDir()
	cur := openRoot(t, dir)
	name, long := hostileName, strings.Repeat("d", 200)
	for total := len(dir); total <= 4600; total += 1 + len(long) {
		if err := cur.Mkdir(name, 0o700); err != nil {
			t.Fatal(err)
		}
		next, err := cur.OpenRoot(name)
		if err != nil {
			t.Fatal(err)
		}
		t.Cleanup(func() { next.Close() })
		cur, name = next, long
	}
	raw := filepath.WalkDir(dir, func(_ string, _ fs.DirEntry, err error) error { return err })
	for label, call := range map[string]func() error{
		"Files":    func() error { _, err := NewFolder(dir).Files("", nil); return err },
		"Revision": func() error { _, err := NewFolder(dir).Revision(); return err },
	} {
		t.Run(label, func(t *testing.T) { checkQuoted(t, call(), syscall.ENAMETOOLONG, raw) })
	}
}

// A pinned git that cannot be started: exec's *fs.PathError names it.
func TestGitStartErrorQuotesTheProgram(t *testing.T) {
	skipNoHostileNames(t)
	bin := "/" + hostileName + "/git"
	_, raw := os.StartProcess(bin, []string{bin}, &os.ProcAttr{})
	_, err := NewGitAt(t.TempDir(), bin, nil).Revision()
	checkQuoted(t, err, fs.ErrNotExist, raw)
}

// git's stderr is the repository's text.  A stand-in git prints hostile
// bytes and fails; the message must quote them.
func TestGitStderrIsQuotedAndBounded(t *testing.T) {
	skipNoHostileNames(t)
	bin := filepath.Join(t.TempDir(), "git")
	script := "#!/bin/sh\nprintf 'fatal: bad object h\\n\\033[31m\\342\\200\\256z' >&2\n" +
		"i=0; while [ $i -lt 200 ]; do printf 0123456789 >&2; i=$((i+1)); done\nprintf END >&2\nexit 3\n"
	if err := os.WriteFile(bin, []byte(script), 0o755); err != nil {
		t.Fatal(err)
	}
	_, err := NewGitAt(t.TempDir(), bin, nil).Revision()
	if err == nil {
		t.Fatal("the failing git succeeded")
	}
	text := err.Error()
	if r, bad := unprintable(text); bad {
		t.Errorf("%U reached the message %q", r, text)
	}
	if !strings.HasPrefix(text, `git rev-parse: exit status 3: "fatal: bad object h\n\x1b[31m\u202ez0123`) {
		t.Errorf("unexpected text %q", text)
	}
	if !strings.HasSuffix(text, `" [output truncated]`) || strings.Contains(text, "END") || len(text) > MaxGitStderrText+128 {
		t.Errorf("stderr not bounded (%d bytes): %q", len(text), text)
	}
	var exit interface{ ExitCode() int }
	if !errors.As(err, &exit) || exit.ExitCode() != 3 {
		t.Errorf("the exit status no longer wraps: %v", err)
	}
	// Negative control: the old text was stderr pasted as it is.
	if _, bad := unprintable("git rev-parse: " + exit.(error).Error() + ": fatal: bad object " + hostileName); !bad {
		t.Error("negative control: raw stderr passes the check")
	}
}

// stderrText's edges: exactly at the cap nothing is cut; past it the cut
// never splits a UTF-8 sequence, and stray continuation bytes cannot walk it
// back to nothing.
func TestStderrTextCut(t *testing.T) {
	at := strings.Repeat("x", MaxGitStderrText)
	if got := stderrText(at); got != `"`+at+`"` {
		t.Errorf("at the cap: %q", got)
	}
	head := at[:MaxGitStderrText-1]
	if got := stderrText(head + "\u202e"); got != `"`+head+`"`+msgTruncated {
		t.Errorf("a split rune: %q", got)
	}
	if got := stderrText(strings.Repeat("\x80", 2*MaxGitStderrText)); got != `"`+strings.Repeat(`\x80`, MaxGitStderrText-3)+`"`+msgTruncated {
		t.Errorf("stray bytes: length %d", len(got))
	}
}

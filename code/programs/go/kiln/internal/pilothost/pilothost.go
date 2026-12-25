// Package pilothost is the adapter that gives the pilot core its real
// filesystem and processes, the way internal/source and internal/host adapt
// for the rest of Kiln.  It implements pilot.Trees and pilot.Runner and holds
// no decision: only the `kiln pilot` command constructs it.
//
// hand-written mirror of the planned VER38 Warrant host contracts; to be
// replaced by generated interfaces.
//
// A tree is a directory under one private temporary directory:
//
//	<base>/<n>/root   the staged repository
//	<base>/<n>/tmp    HOME and TMPDIR for commands run there
package pilothost

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"io"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

// Limits bounds what is read back from a tree a command has written to.
type Limits struct {
	// Read is the largest file returned whole.
	Read int64
	// File and Total bound the bytes hashed in one walk, and Entries the
	// files and links in it.
	File, Total int64
	Entries     int
	// TmpFiles and TmpBytes bound one directory read whole from the scratch
	// directory.
	TmpFiles int
	TmpBytes int64
}

// DefaultLimits is well above what the pilot's tools produce.
var DefaultLimits = Limits{Read: 16 << 20, File: 256 << 20, Total: 2 << 30, Entries: 200000,
	TmpFiles: 256, TmpBytes: 64 << 20}

// Trees makes working trees under a private temporary directory.
type Trees struct {
	base   string
	n      int
	Limits Limits
}

// NewTrees creates the private directory under parent ("" for the system one).
func NewTrees(parent string) (*Trees, error) {
	base, err := os.MkdirTemp(parent, "kiln-pilot-")
	if err != nil {
		return nil, err
	}
	// The runtime reports real paths; a symlinked temporary directory (macOS)
	// would otherwise make coverage and link targets disagree.
	if base, err = filepath.EvalSymlinks(base); err != nil {
		return nil, err
	}
	return &Trees{base: base, Limits: DefaultLimits}, nil
}

// Create makes a fresh, empty tree.  The name is only for the caller.
func (t *Trees) Create(string) (pilot.Dir, error) {
	t.n++
	d := dir{limits: t.Limits, root: filepath.Join(t.base, strconv.Itoa(t.n), "root"), tmp: filepath.Join(t.base, strconv.Itoa(t.n), "tmp")}
	for _, p := range []string{d.root, d.tmp} {
		if err := os.MkdirAll(p, 0o700); err != nil {
			return nil, err
		}
	}
	return d, nil
}

// Close removes every tree.
func (t *Trees) Close() error {
	// A tool may leave read-only directories behind.
	_ = filepath.WalkDir(t.base, func(p string, e fs.DirEntry, err error) error {
		if err == nil && e.IsDir() {
			_ = os.Chmod(p, 0o700)
		}
		return nil
	})
	return os.RemoveAll(t.base)
}

type dir struct {
	root, tmp string
	limits    Limits
}

func (d dir) Path(rel string) string { return filepath.Join(d.root, filepath.FromSlash(rel)) }
func (d dir) Tmp() string            { return d.tmp }

// with runs f on the tree through os.Root, which refuses to leave it even
// through a symbolic link.
func (d dir) with(rel string, f func(root *os.Root, name string) error) error {
	root, err := os.OpenRoot(d.root)
	if err != nil {
		return err
	}
	defer root.Close()
	return f(root, filepath.FromSlash(rel))
}

// Write creates a new file; it never overwrites.
func (d dir) Write(rel string, data []byte, executable bool) error {
	mode := os.FileMode(0o644)
	if executable {
		mode = 0o755
	}
	return d.with(rel, func(root *os.Root, name string) error {
		if err := root.MkdirAll(filepath.Dir(name), 0o700); err != nil {
			return err
		}
		f, err := root.OpenFile(name, os.O_WRONLY|os.O_CREATE|os.O_EXCL, mode)
		if err != nil {
			return err
		}
		_, err = f.Write(data)
		return errors.Join(err, f.Close())
	})
}

// readRegular reads an opened handle if it is an ordinary file within the
// limit, and closes it.
func readRegular(f *os.File, limit int64) ([]byte, error) {
	defer f.Close()
	info, err := f.Stat()
	if err != nil {
		return nil, err
	}
	if !info.Mode().IsRegular() {
		return nil, errors.New("not a regular file")
	}
	data, err := io.ReadAll(io.LimitReader(f, limit+1))
	if err == nil && int64(len(data)) > limit {
		err = errors.New("the file is larger than Kiln reads")
	}
	return data, err
}

// Read returns a file's bytes.
func (d dir) Read(rel string) (data []byte, err error) {
	err = d.with(rel, func(root *os.Root, name string) error {
		f, err := root.OpenFile(name, os.O_RDONLY|nonBlocking, 0)
		if err != nil {
			return err
		}
		data, err = readRegular(f, d.limits.Read)
		return err
	})
	return data, err
}

// openTmp opens the scratch directory from its parent.  The commands that ran
// know its path and could have put a link in its place; a link is refused.
func (d dir) openTmp() (*os.Root, error) {
	parent, err := os.OpenRoot(filepath.Dir(d.tmp))
	if err != nil {
		return nil, err
	}
	defer parent.Close()
	name := filepath.Base(d.tmp)
	info, err := parent.Lstat(name)
	if err != nil {
		return nil, err
	}
	if !info.IsDir() {
		return nil, errors.New("the scratch directory is no longer a directory")
	}
	return parent.OpenRoot(name)
}

// ReadTmp returns a regular file of the scratch directory; a link or an
// absent file is nil.
func (d dir) ReadTmp(name string) ([]byte, error) {
	root, err := d.openTmp()
	if err != nil {
		return nil, err
	}
	defer root.Close()
	info, err := root.Lstat(name)
	if errors.Is(err, fs.ErrNotExist) || (err == nil && !info.Mode().IsRegular()) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	f, err := root.OpenFile(name, os.O_RDONLY|nonBlocking, 0)
	if err != nil {
		return nil, err
	}
	return readRegular(f, d.limits.Read)
}

// ReadTmpDir returns the files of one directory of the scratch directory, in
// name order.  It follows no link, and reads at most TmpFiles files and
// TmpBytes bytes: what is there was written by the command that ran.
func (d dir) ReadTmpDir(name string) ([][]byte, error) {
	root, err := d.openTmp()
	if err != nil {
		return nil, err
	}
	defer root.Close()
	info, err := root.Lstat(name)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if !info.IsDir() {
		return nil, errors.New(name + " is not a directory")
	}
	handle, err := root.OpenFile(name, os.O_RDONLY|nonBlocking, 0)
	if err != nil {
		return nil, err
	}
	// One more than the limit is enough to know there are too many.
	entries, err := handle.ReadDir(d.limits.TmpFiles + 1)
	handle.Close()
	if err != nil && !errors.Is(err, io.EOF) {
		return nil, err
	}
	if len(entries) > d.limits.TmpFiles {
		return nil, errors.New(name + " holds more files than Kiln reads")
	}
	sort.Slice(entries, func(i, j int) bool { return entries[i].Name() < entries[j].Name() })
	var out [][]byte
	left := d.limits.TmpBytes
	for _, e := range entries {
		if !e.Type().IsRegular() || !strings.HasSuffix(e.Name(), ".json") {
			return nil, errors.New(name + " holds something that is not a regular .json file")
		}
		f, err := root.OpenFile(filepath.Join(name, e.Name()), os.O_RDONLY|nonBlocking, 0)
		if err != nil {
			return nil, err
		}
		data, err := readRegular(f, left)
		if err != nil {
			return nil, err
		}
		left -= int64(len(data))
		out = append(out, data)
	}
	return out, nil
}

// Link makes a symbolic link.  The caller has checked that it stays inside.
func (d dir) Link(rel, target string) error {
	return d.with(rel, func(root *os.Root, name string) error {
		if err := root.MkdirAll(filepath.Dir(name), 0o700); err != nil {
			return err
		}
		return root.Symlink(filepath.FromSlash(target), name)
	})
}

// MkdirAll makes a directory.
func (d dir) MkdirAll(rel string) error {
	return d.with(rel, func(root *os.Root, name string) error { return root.MkdirAll(name, 0o700) })
}

// Entries walks the tree without following any link.
func (d dir) Entries() (map[string]pilot.Entry, error) {
	out := map[string]pilot.Entry{}
	var total int64
	err := filepath.WalkDir(d.root, func(p string, e fs.DirEntry, err error) error {
		if err != nil || e.IsDir() {
			return err
		}
		rel, err := filepath.Rel(d.root, p)
		if err != nil {
			return err
		}
		if len(out) == d.limits.Entries {
			return errors.New("the tree holds more files than Kiln reads")
		}
		entry, size, err := d.describe(p, e.Type())
		if total += size; err == nil && total > d.limits.Total {
			err = errors.New("the tree holds more bytes than Kiln reads")
		}
		out[filepath.ToSlash(rel)] = entry
		return err
	})
	return out, err
}

// describe says what one entry is, and how many bytes it hashed.
func (d dir) describe(p string, kind fs.FileMode) (pilot.Entry, int64, error) {
	switch {
	// Windows junctions, which its package manager uses for local
	// dependencies, are "irregular" rather than symbolic links.
	case kind&(fs.ModeSymlink|fs.ModeIrregular) != 0:
		target, err := os.Readlink(p)
		if err != nil {
			return pilot.Entry{Kind: pilot.Other}, 0, nil
		}
		if filepath.IsAbs(target) && strings.HasPrefix(target, d.root+string(filepath.Separator)) {
			if rel, err := filepath.Rel(filepath.Dir(p), target); err == nil {
				target = rel
			}
		}
		return pilot.Entry{Kind: pilot.Link, Target: filepath.ToSlash(target)}, 0, nil
	case !kind.IsRegular():
		return pilot.Entry{Kind: pilot.Other}, 0, nil
	}
	f, err := os.OpenFile(p, os.O_RDONLY|nonBlocking|noFollow, 0)
	if err != nil {
		return pilot.Entry{}, 0, err
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil {
		return pilot.Entry{}, 0, err
	}
	if !info.Mode().IsRegular() {
		return pilot.Entry{}, 0, errors.New(p + " is no longer a regular file")
	}
	h := sha256.New()
	size, err := io.Copy(h, io.LimitReader(f, d.limits.File+1))
	if err == nil && size > d.limits.File {
		err = errors.New("a file is larger than Kiln hashes")
	}
	if err != nil {
		return pilot.Entry{}, size, err
	}
	return pilot.Entry{Kind: pilot.RegularFile, Sum: hex.EncodeToString(h.Sum(nil)),
		Executable: info.Mode()&0o111 != 0}, size, nil
}

// Runner runs programs with os/exec.  It never uses a shell.
type Runner struct {
	// Limit is the most bytes kept of each output stream.
	Limit int
	// Timeout bounds one command.
	Timeout time.Duration
}

// NewRunner keeps 16 MiB of each stream and allows ten minutes a command.
func NewRunner() Runner { return Runner{Limit: 16 << 20, Timeout: 10 * time.Minute} }

// LookPath finds a program on the host's search path.
func (Runner) LookPath(name string) (string, error) {
	p, err := exec.LookPath(name)
	if err != nil {
		return "", err
	}
	return filepath.Abs(p)
}

// capture keeps the first limit bytes and remembers if there were more.
type capture struct {
	buffer    bytes.Buffer
	limit     int
	truncated bool
}

func (c *capture) Write(p []byte) (int, error) {
	room := max(c.limit-c.buffer.Len(), 0)
	if len(p) > room {
		c.truncated = true
		c.buffer.Write(p[:room])
	} else {
		c.buffer.Write(p)
	}
	return len(p), nil
}

// Run runs one command.  A timeout is an error, not an exit status.
func (r Runner) Run(ctx context.Context, c pilot.Command) (pilot.Output, error) {
	if len(c.Argv) == 0 {
		return pilot.Output{}, errors.New("an empty command")
	}
	ctx, cancel := context.WithTimeout(ctx, r.Timeout)
	defer cancel()
	cmd := exec.CommandContext(ctx, c.Argv[0], c.Argv[1:]...)
	cmd.Dir = c.Dir
	cmd.Env = append([]string{}, c.Env...) // never nil: nil inherits the host's
	cmd.WaitDelay = 10 * time.Second       // a grandchild may keep the pipes open
	stdout, stderr := &capture{limit: r.Limit}, &capture{limit: r.Limit}
	cmd.Stdout, cmd.Stderr = stdout, stderr
	ownGroup(cmd)
	err := cmd.Run()
	// Whatever the command left running ends with it: nothing may change the
	// tree while it is read and judged.
	killGroup(cmd)
	out := pilot.Output{Stdout: stdout.buffer.Bytes(), Stderr: stderr.buffer.Bytes(),
		Truncated: stdout.truncated || stderr.truncated}
	if ctx.Err() != nil {
		return out, errors.New("the command did not finish in time")
	}
	var exit *exec.ExitError
	switch {
	case errors.As(err, &exit):
		if out.ExitCode = exit.ExitCode(); out.ExitCode == 0 {
			out.ExitCode = -1
		}
	case err != nil:
		return out, err
	}
	return out, nil
}

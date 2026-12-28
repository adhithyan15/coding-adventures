package buildfile

import (
	"bytes"
	"errors"
	"io"
	"io/fs"
	"testing"
	"testing/fstest"
)

// fakeTree answers from memory. Each error, when set, is what that step says.
type fakeTree struct {
	before, after                       fs.FileMode // what each look reports
	statErr, openErr, fstatErr, readErr error
	content                             []byte
	opened, closed                      int
}

func (f *fakeTree) info(mode fs.FileMode) (fs.FileInfo, error) {
	return fstest.MapFS{"f": {Mode: mode}}.Stat("f")
}

func (f *fakeTree) Stat(string) (fs.FileInfo, error) {
	if f.statErr != nil {
		return nil, f.statErr
	}
	return f.info(f.before)
}

func (f *fakeTree) open(string) (openFile, error) {
	if f.openErr != nil {
		return nil, f.openErr
	}
	f.opened++
	return &fakeFile{tree: f, Reader: bytes.NewReader(f.content)}, nil
}

type fakeFile struct {
	tree *fakeTree
	io.Reader
}

func (f *fakeFile) Read(p []byte) (int, error) {
	if f.tree.readErr != nil {
		return 0, f.tree.readErr
	}
	return f.Reader.Read(p)
}

func (f *fakeFile) Stat() (fs.FileInfo, error) {
	if f.tree.fstatErr != nil {
		return nil, f.tree.fstatErr
	}
	return f.tree.info(f.tree.after)
}

func (f *fakeFile) Close() error {
	f.tree.closed++
	return nil
}

func TestReadFromReportsEveryFailure(t *testing.T) {
	broken := errors.New("disk on fire")
	for name, c := range map[string]struct {
		tree fakeTree
		want error // nil: any error with the text below
		text string
	}{
		"missing":                  {tree: fakeTree{statErr: fs.ErrNotExist}, want: fs.ErrNotExist},
		"a device before the open": {tree: fakeTree{before: fs.ModeDevice}, text: "not a regular file"},
		"permission":               {tree: fakeTree{openErr: fs.ErrPermission}, want: fs.ErrPermission},
		"stat of the open file":    {tree: fakeTree{fstatErr: broken}, want: broken},
		"swapped for a FIFO":       {tree: fakeTree{after: fs.ModeNamedPipe}, text: "not a regular file"},
		"read":                     {tree: fakeTree{readErr: broken}, want: broken},
		"one byte over":            {tree: fakeTree{content: []byte("12345")}, text: "larger than 4 bytes"},
	} {
		data, err := readFrom(&c.tree, "f", 4)
		switch {
		case data != nil || err == nil:
			t.Errorf("%s: got %q, %v", name, data, err)
		case c.want != nil && !errors.Is(err, c.want):
			t.Errorf("%s: got %v, want %v", name, err, c.want)
		case c.want == nil && err.Error() != c.text && err.Error() != "file is "+c.text:
			t.Errorf("%s: got %v, want %q", name, err, c.text)
		}
		if c.tree.opened != c.tree.closed {
			t.Errorf("%s: opened %d, closed %d", name, c.tree.opened, c.tree.closed)
		}
	}
}

func TestReadFromAcceptsAFileOfExactlyTheLimit(t *testing.T) {
	files := &fakeTree{content: []byte("1234")}
	data, err := readFrom(files, "f", 4)
	if err != nil || string(data) != "1234" || files.closed != 1 {
		t.Fatalf("got %q, %v, closed %d", data, err, files.closed)
	}
}

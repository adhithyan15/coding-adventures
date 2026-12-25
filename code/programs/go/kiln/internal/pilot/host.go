// The ports the pilot core asks its host for.
//
// hand-written mirror of the planned VER38 Warrant host contracts; to be
// replaced by generated interfaces.
//
//	port here        planned contract   the grant behind it
//	HostEntryList    host-entry-list    the tracked files, no link following
//	HostTextRead     host-text-read     a fixed set of files
//	HostReport       host-report        lines of information and problems
//	Runner, Trees    (local to Kiln)    run argv; stage, link and hash trees
//
// The pack's Reader and Lister (kiln-plugin) are the Judge's host-text-read
// and host-entry-list, and kiln-plugin's TestRunResult is what host-test-run
// returns.  Runner is deliberately not called HostTestRun: it runs whatever argv a pack
// declares (fetch and compile as well as tests), which is more than a fixed
// test runner over a granted file list.

package pilot

import (
	"context"
	"io"
)

// HostEntryList lists the files under version control, without following any
// link.  Paths are repository-relative and "/"-separated.
type HostEntryList interface {
	Files(root string, patterns []string) ([]string, error)
}

// HostTextRead reads one of those files.  Links are refused.
type HostTextRead interface {
	Open(path string) (io.ReadCloser, error)
}

// EntryKind is what a tree entry is.
type EntryKind int

const (
	// RegularFile is an ordinary file.
	RegularFile EntryKind = iota + 1
	// Link is a symbolic link; it is never followed.
	Link
	// Other is anything else (a socket, a device), which no action may make.
	Other
)

// Entry describes one non-directory in a tree.
type Entry struct {
	Kind       EntryKind
	Sum        string // hex SHA-256 of a regular file's bytes
	Executable bool
	// Target of a Link, "/"-separated.  An absolute target that points inside
	// the tree is reported relative to the link.
	Target string
}

// Dir is one fresh working tree.  Every path is relative to its root.
type Dir interface {
	// Path is the host path of rel, for running a command there.
	Path(rel string) string
	// Tmp is a private scratch directory outside the tree.
	Tmp() string
	// Write creates a new file; it never overwrites one.
	Write(rel string, data []byte, executable bool) error
	// ReadTmp returns a regular file in Tmp, or nil if there is none.
	ReadTmp(name string) ([]byte, error)
	// ReadTmpDir returns the files of a directory in Tmp, in name order,
	// within fixed limits on their number and size; none if it is not there.
	// Anything in it that is not a regular .json file is an error.
	ReadTmpDir(name string) ([][]byte, error)
	Read(rel string) ([]byte, error)
	Link(rel, target string) error
	// MkdirAll makes an empty directory, so a command can start there.
	MkdirAll(rel string) error
	// Entries describes every file and link in the tree.
	Entries() (map[string]Entry, error)
}

// Trees makes working trees.
type Trees interface {
	Create(name string) (Dir, error)
}

// Command is one argv to run without a shell.
type Command struct {
	Action  string // the action it belongs to, or "" for a probe
	Argv    []string
	Dir     string
	Env     []string
	Network bool
	// ToolRoots are directories outside the tree the command may read; a
	// tracer uses them (KILN22 section 4.1).
	ToolRoots []string
}

// Output is what a command did.
type Output struct {
	ExitCode  int
	Stdout    []byte
	Stderr    []byte
	Truncated bool
}

// Runner finds and runs programs.  An error means the command could not be run
// at all; a nonzero exit is an Output.
type Runner interface {
	LookPath(name string) (string, error)
	Run(ctx context.Context, c Command) (Output, error)
}

// HostReport receives the run's progress, one line at a time.  The adapter
// escapes each line; the core may pass any text.
type HostReport interface {
	Info(line string) error
	Problem(line string) error
}

package guard

import (
	"go/ast"
	"go/parser"
	"io/fs"
	"path"
	"sort"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"
)

// # The reference ratchet (KILN18 §3.5.1, issue #21842)
//
// ImportsOutside is the finished state: a package that no longer uses fmt
// keeps an allowlist without it. A program that still uses fmt in many
// places gets there one package at a time, and in the meantime its uses
// are held by a ratchet: count them per directory, compare the counts with
// a checked-in baseline, and fail if any count moves either way.
//
//	directory not in the baseline, count > 0   DriftAbove: a new use
//	count above its entry                      DriftAbove: a new use
//	count below its entry                      DriftBelow: lower the entry
//	an entry that is zero or negative          DriftBadEntry: remove it
//	count equal to its entry                   no drift
//
// Failing on a *lower* count is deliberate. Without it, a change that
// removes three uses would leave three units of slack behind, and a later
// change could spend them without anyone noticing. Lowering the baseline in
// the same change locks the improvement in.
//
// This was Kiln's fmt_ratchet_test.go (PR #22270). It moved here when the
// build tool needed the same gate, so the two programs share one counter
// and cannot drift apart. The program keeps its own baseline, its own
// floor and landmark files (so a walk that sees nothing cannot pass), and
// its own failure messages.
//
// What is counted, in each non-test .go file:
//
//   - Each selector X.Name, where X is the file's local name for the
//     counted import. A renamed import (f "fmt") is followed. Uses inside
//     closures and nested functions count like any other. A local that
//     shadows the name is counted too: telling a shadow from the import
//     needs scope rules (a type switch's guard variable, for one, is not in
//     scope in its own case list), and getting them wrong would undercount.
//     Counting every selector can only overcount, which fails closed.
//   - A blank import (_ "fmt") counts as one: it has no uses to count, but
//     it still links the package in.
//   - A dot import (. "fmt") is refused (ProblemDotImport): its uses are
//     bare names that cannot be told apart from the file's own.
//   - A //go:linkname directive anywhere in a file is refused
//     (ProblemLinkname): it can bind a local name to a function of the
//     counted package without importing it.
//
// What is walked, and why:
//
//   - Every .go file in the tree, except _test.go files. Tests never ship.
//   - testdata directories are NOT skipped. The go tool ignores them, but a
//     program may compile and run Go kept there (Kiln's KILN07 Go pilot
//     driver lives in testdata), and an exemption would be a place for new
//     code to hide.
//   - Files are parsed without build tags, so a file for Windows or
//     Linux/amd64 counts on every host.
//   - Any symlink in the tree is refused (ProblemSymlink). fs.WalkDir does
//     not descend through a symlinked directory, but the go tool compiles
//     through one, and a symlinked file can point outside the tree. Either
//     would hide uses. Any other entry that is neither a regular file nor a
//     directory (a Windows junction, a pipe, a socket, a device) is refused
//     too (ProblemIrregular), for the same reason. Kiln's copy refused
//     symlinks only; this is stricter, never looser.
//   - A directory that cannot be listed, or a file that cannot be read or
//     parsed, is an error, never a skip: an unread file is not a clean
//     file.
//
// What this does NOT catch, honestly:
//
//   - A count per directory is coarser than KILN18 §3.4's set of sites:
//     moving a use from one file to another in the same directory passes.
//   - A file that already uses the package can export a wrapper (func
//     Sprintf(...)) that other files then call. Those calls are not
//     references to the package, so they are not counted. Likewise a
//     function value, method value or type alias (var p = fmt.Sprintf;
//     type S = fmt.Stringer) counts once however often it is used. Only the
//     call graph of ca-capability-analyzer (KILN18 §3.4) closes these.
//   - It counts the tree's own direct uses. The package still reaches a
//     binary through the standard library and through dependencies.

// RefCount is what one walk of a tree found.
type RefCount struct {
	// Refs maps a directory (slash form, "." for the root) to its
	// references to the counted import. A directory with none is absent.
	Refs map[string]int
	// Seen holds every non-test .go file the walk visited, slash form, so
	// the caller can check a floor and landmark files.
	Seen map[string]bool
}

// Total is the sum of Refs.
func (c RefCount) Total() int {
	total := 0
	for _, n := range c.Refs {
		total += n
	}
	return total
}

// CountImportRefs walks every file in fsys, from its root, and counts per
// directory the references the non-test .go files make to importPath (see
// the comment above for exactly what counts). pkgName is the name the
// package declares, which is the local name an import without a rename
// gets: "fmt" for "fmt", "rand" for "math/rand/v2". The caller states it
// rather than the guard guessing it from the path, because a wrong guess
// would undercount. Any symlink or other irregular entry, unlistable
// directory, unreadable or unparsable file, dot import of importPath, or
// //go:linkname is an error, and then the counts are not returned.
func CountImportRefs(fsys fs.FS, importPath, pkgName string) (RefCount, error) {
	c := RefCount{Refs: map[string]int{}, Seen: map[string]bool{}}
	err := fs.WalkDir(fsys, currentDir, func(name string, d fs.DirEntry, err error) error {
		if err != nil {
			return diagnostics.Wrap(ProblemUnlistable, err, diagnostics.Field{Key: keyDir, Value: name})
		}
		// Before any other check: a symlink of any name, to anything, fails.
		if d.Type()&fs.ModeSymlink != 0 {
			return diagnostics.Fail(ProblemSymlink, diagnostics.Field{Key: keyPath, Value: name})
		}
		// So does anything else that is neither a regular file nor a plain
		// directory: a Windows junction (Go reports it as irregular, not as
		// a symlink, and fs.WalkDir may skip it), a pipe, a socket, a
		// device. The walk cannot tell what the go tool would see there.
		if d.Type()&^fs.ModeDir != 0 {
			return diagnostics.Fail(ProblemIrregular, diagnostics.Field{Key: keyPath, Value: name})
		}
		if d.IsDir() || !strings.HasSuffix(name, goSuffix) || strings.HasSuffix(name, testSuffix) {
			return nil
		}
		c.Seen[name] = true
		n, err := importRefs(fsys, name, importPath, pkgName)
		if err != nil {
			return err
		}
		if n > 0 {
			c.Refs[path.Dir(name)] += n
		}
		return nil
	})
	if err != nil {
		return RefCount{}, err
	}
	return c, nil
}

// importRefs returns how many references one file makes to importPath.
func importRefs(fsys fs.FS, name, importPath, pkgName string) (int, error) {
	// Comments are kept so that //go:linkname can be refused. Object
	// resolution is skipped: shadows are counted, not resolved.
	parsed, err := parseWith(fsys, name, parser.ParseComments|parser.SkipObjectResolution)
	if err != nil {
		return 0, err
	}
	for _, group := range parsed.Comments {
		for _, c := range group.List {
			if strings.HasPrefix(c.Text, linknameDirective) {
				return 0, diagnostics.Fail(ProblemLinkname, diagnostics.Field{Key: keyFile, Value: name})
			}
		}
	}
	names := map[string]bool{}
	uses := 0
	for _, imp := range parsed.Imports {
		if unquote(imp.Path.Value) != importPath {
			continue
		}
		switch {
		case imp.Name == nil:
			names[pkgName] = true
		case imp.Name.Name == dotImport:
			return 0, diagnostics.Fail(ProblemDotImport, diagnostics.Field{Key: keyFile, Value: name})
		case imp.Name.Name == blankImport:
			uses++
		default:
			names[imp.Name.Name] = true
		}
	}
	if len(names) == 0 {
		return uses, nil
	}
	ast.Inspect(parsed, func(n ast.Node) bool {
		if sel, ok := n.(*ast.SelectorExpr); ok {
			if id, ok := sel.X.(*ast.Ident); ok && names[id.Name] {
				uses++
			}
		}
		return true
	})
	return uses, nil
}

// DriftKind is one way a count and its baseline entry disagree. The zero
// value is not a kind.
type DriftKind uint8

const (
	// DriftAbove: the count is above its entry, or the directory has no
	// entry. A new use.
	DriftAbove DriftKind = iota + 1
	// DriftBelow: the count is below its entry (possibly zero). Lower the
	// entry, or remove it at zero, so the ratchet locks the removal in.
	DriftBelow
	// DriftBadEntry: an entry that is zero or negative. Remove it.
	DriftBadEntry
)

// Drift is one disagreement between counts and a baseline.
type Drift struct {
	Dir  string
	Got  int // the count; 0 for a directory with no uses
	Want int // the entry; 0 for a directory missing from the baseline
	Kind DriftKind
}

// CompareBaseline returns every disagreement between counts (from
// RefCount.Refs) and baseline, sorted by directory and then kind. No
// drift means the counts match the baseline exactly.
func CompareBaseline(counts, baseline map[string]int) []Drift {
	var out []Drift
	for dir, want := range baseline {
		if want <= 0 {
			out = append(out, Drift{Dir: dir, Got: counts[dir], Want: want, Kind: DriftBadEntry})
			continue
		}
		if got := counts[dir]; got < want {
			out = append(out, Drift{Dir: dir, Got: got, Want: want, Kind: DriftBelow})
		}
	}
	for dir, got := range counts {
		if want := baseline[dir]; got > want {
			out = append(out, Drift{Dir: dir, Got: got, Want: want, Kind: DriftAbove})
		}
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Dir != out[j].Dir {
			return out[i].Dir < out[j].Dir
		}
		return out[i].Kind < out[j].Kind
	})
	return out
}

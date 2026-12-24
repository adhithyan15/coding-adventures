// Package guard holds the two tests every package following KILN19 §5 and
// KILN20 runs on itself, written once:
//
//  1. an import allowlist, which is how "no fmt" is enforced; and
//  2. no sentence-like string literal outside messages.go and tokens.go,
//     which is how "every sentence has one home" is enforced.
//
// It also holds the reference ratchet (ratchet.go) that a whole program
// runs while its packages are still moving off fmt (KILN18 §3.5.1): a
// count of uses per directory that may only go down.
//
// # Capabilities
//
// The guards read Go source, but they never open a path themselves: every
// function takes an fs.FS, and the test that calls them decides which files
// that grants, usually the package's own directory:
//
//	files, err := guard.ShippedFiles(os.DirFS("."), ".")
//	bad, err := guard.ImportsOutside(os.DirFS("."), files, []string{"errors", "strconv"})
//
// So this package imports no os, and it can check an in-memory tree
// (fstest.MapFS) just as well as a real one, which is how its own negative
// controls work.
//
// # Failing closed
//
// A file that cannot be listed, read or parsed is an error, never a pass.
// The caller should also check that it saw at least the files it expected
// (for example, that ShippedFiles returned at least N names), so a walk that
// sees nothing cannot pass by seeing nothing.
//
// Only tests import this package, so it is never linked into a shipped
// binary.
package guard

import (
	"go/ast"
	"go/parser"
	"go/token"
	"io/fs"
	"path"
	"sort"
	"strconv"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"
)

// Import is one import a file makes that is not on the allowlist.
type Import struct {
	File string // the file's name in the fs.FS
	Path string // the import path, unquoted
}

// Literal is one sentence-like string literal outside the catalog files.
type Literal struct {
	File string // the file's name in the fs.FS
	Text string // the literal's value, unquoted
}

// ShippedFiles lists the shipped Go files directly inside each of dirs:
// every name ending in .go, except _test.go files, which never ship. It
// does not descend into subdirectories, so a package's guard checks that
// package and nothing else. With no dirs it lists ".". The result is
// sorted, so a failure message is stable.
func ShippedFiles(fsys fs.FS, dirs ...string) ([]string, error) {
	if len(dirs) == 0 {
		dirs = []string{currentDir}
	}
	var files []string
	for _, dir := range dirs {
		entries, err := fs.ReadDir(fsys, dir)
		if err != nil {
			return nil, diagnostics.Wrap(ProblemUnlistable, err, diagnostics.Field{Key: keyDir, Value: dir})
		}
		for _, e := range entries {
			name := e.Name()
			if e.IsDir() || !strings.HasSuffix(name, goSuffix) || strings.HasSuffix(name, testSuffix) {
				continue
			}
			files = append(files, path.Join(dir, name))
		}
	}
	sort.Strings(files)
	return files, nil
}

// ImportsOutside returns every import in files whose path is not in
// allowed, in file order. Files are parsed without build tags, so a file
// for another platform is checked on this one too. Each file is parsed
// whole, not just its imports, so a file that is not valid Go fails here
// even when its import block is fine.
func ImportsOutside(fsys fs.FS, files, allowed []string) ([]Import, error) {
	ok := make(map[string]bool, len(allowed))
	for _, a := range allowed {
		ok[a] = true
	}
	var out []Import
	for _, f := range files {
		parsed, err := parse(fsys, f)
		if err != nil {
			return nil, err
		}
		for _, imp := range parsed.Imports {
			p := unquote(imp.Path.Value)
			if !ok[p] {
				out = append(out, Import{File: f, Path: p})
			}
		}
	}
	return out, nil
}

// InlineSentences returns every sentence-like string literal (see
// IsSentence) in files, skipping messages.go and tokens.go, which is where
// sentences and tokens belong.
func InlineSentences(fsys fs.FS, files []string) ([]Literal, error) {
	var out []Literal
	for _, f := range files {
		if base := path.Base(f); base == messagesFile || base == tokensFile {
			continue
		}
		parsed, err := parse(fsys, f)
		if err != nil {
			return nil, err
		}
		ast.Inspect(parsed, func(n ast.Node) bool {
			if lit, ok := n.(*ast.BasicLit); ok && lit.Kind == token.STRING {
				if s := unquote(lit.Value); IsSentence(s) {
					out = append(out, Literal{File: f, Text: s})
				}
			}
			return true
		})
	}
	return out, nil
}

// IsSentence reports whether s looks like a sentence: somewhere in it, an
// ASCII letter, then one or more spaces, then an ASCII letter. This is the
// same test go/source-control uses (KILN19 §5).
//
//	"read failed"        yes
//	"policyfix: a b"     yes
//	"host-roots.json"    no
//	"GIT_PAGER=cat"      no
//	"a  "                no (no second word)
//
// It is deliberately crude. A sentence built by joining single words does
// not match, so the test is a guard against habit, not against intent.
func IsSentence(s string) bool {
	for i := 0; i < len(s); i++ {
		if !isLetter(s[i]) {
			continue
		}
		j := i + 1
		for j < len(s) && s[j] == ' ' {
			j++
		}
		if j > i+1 && j < len(s) && isLetter(s[j]) {
			return true
		}
	}
	return false
}

func isLetter(c byte) bool { return c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' }

// parse reads and parses one file, turning each failure into this
// package's problem with the file's name as a field.
func parse(fsys fs.FS, name string) (*ast.File, error) {
	return parseWith(fsys, name, parser.SkipObjectResolution)
}

// parseWith is parse with the parser mode given.
func parseWith(fsys fs.FS, name string, mode parser.Mode) (*ast.File, error) {
	src, err := fs.ReadFile(fsys, name)
	if err != nil {
		return nil, diagnostics.Wrap(ProblemUnreadable, err, diagnostics.Field{Key: keyFile, Value: name})
	}
	parsed, err := parser.ParseFile(token.NewFileSet(), name, src, mode)
	if err != nil {
		return nil, diagnostics.Wrap(ProblemUnparsable, err, diagnostics.Field{Key: keyFile, Value: name})
	}
	return parsed, nil
}

// unquote returns a literal's value. The parser has already checked the
// literal's syntax, so Unquote cannot fail on it; if it ever did, the raw
// spelling is checked instead, which still contains any sentence.
func unquote(lit string) string {
	if s, err := strconv.Unquote(lit); err == nil {
		return s
	}
	return lit
}

package npm

// Checks on the sources themselves.  Coverage only means something if nothing
// can hide from it: not a file the compiler builds but the report skips, not a
// comment that turns measuring or type checking off, not code in the one file
// that is exempt.

import (
	"errors"
	"path"
	"regexp"
	"sort"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const (
	// barrel is the one source exempt from coverage, because it may hold
	// nothing but re-exports.
	barrel = "src/index.ts"
)

// walk returns every file under a top-level directory of the package, failing
// on anything that is not a plain directory or regular file.
func walk(v *kp.Verdict, list kp.Lister, top string) []string {
	var files []string
	var visit func(string)
	visit = func(dir string) {
		entries, err := list.List(dir)
		if err != nil {
			v.Fail("source-unreadable", err.Error())
			return
		}
		for _, e := range entries {
			name := path.Join(dir, e.Name)
			switch e.Kind {
			case kp.Dir:
				visit(name)
			case kp.File:
				files = append(files, name)
			default:
				v.Fail("not-a-regular-file", name+" is a "+string(e.Kind))
			}
		}
	}
	root, err := list.List(".")
	if err != nil {
		v.Fail("source-unreadable", err.Error())
		return nil
	}
	for _, e := range root {
		if e.Name != top {
			continue
		}
		if e.Kind != kp.Dir {
			v.Fail("not-a-regular-file", top+" is not a directory")
			return nil
		}
		visit(top)
		return files
	}
	v.Fail("source-unreadable", "there is no "+top+" directory")
	return nil
}

// judgeSources applies the rules for src/.
func judgeSources(v *kp.Verdict, read kp.Reader, list kp.Lister) {
	for _, f := range walk(v, list, "src") {
		if !strings.HasSuffix(f, ".ts") {
			v.Fail("not-a-source-file", f+" is not a .ts file")
			continue
		}
		data, err := read.ReadFile(f)
		if err != nil {
			v.Fail("source-unreadable", err.Error())
			continue
		}
		text := string(data)
		if strings.Contains(text, "node:coverage") {
			v.Fail("coverage-comment", f+" contains a node:coverage comment, which hides code from the coverage gate")
		}
		// The compiler honours these in any letter case.
		lower := strings.ToLower(text)
		for _, directive := range []string{"@ts-nocheck", "@ts-ignore", "@ts-expect-error"} {
			if strings.Contains(lower, directive) {
				v.Fail("type-check-comment", f+" contains "+directive)
			}
		}
		if err := staysInSrc(f, text); err != nil {
			v.Fail("import-leaves-src", f+": "+err.Error())
		}
		if f == barrel {
			if err := onlyReexports(text); err != nil {
				v.Fail("barrel-has-code", f+": "+err.Error())
			}
		}
	}
}

// A line comment ends at any of the language's line terminators.
var (
	space     = regexp.MustCompile("^(?:[ \t\r\n\f\v\u2028\u2029\ufeff]+|//[^\r\n\u2028\u2029]*|/\\*(?s:.*?)\\*/)")
	gap       = regexp.MustCompile("^[ \t\r\n]+")
	word      = regexp.MustCompile(`^[A-Za-z_$][A-Za-z0-9_$]*`)
	braces    = regexp.MustCompile(`^\{[^{}/"'` + "`" + `\\]*\}`)
	specifier = regexp.MustCompile("^(?:\"[^\"\\\\\r\n\u2028\u2029]*\"|'[^'\\\\\r\n\u2028\u2029]*')")
)

// onlyReexports accepts white space, comments and
//
//	export [type] * [as N] from "m";
//	export [type] { ... } from "m";
//
// and nothing else.  It is deliberately narrower than the language.
func onlyReexports(src string) error {
	rest := src
	take := func(re *regexp.Regexp) string {
		m := re.FindString(rest)
		rest = rest[len(m):]
		return m
	}
	blank := func() {
		for take(space) != "" {
		}
	}
	for blank(); rest != ""; blank() {
		bad := errors.New("only export ... from statements are allowed, at " + clip(rest))
		if take(word) != "export" {
			return bad
		}
		take(gap)
		star := strings.TrimPrefix(rest, "type")
		if len(star) < len(rest) {
			rest = star
			take(gap)
		}
		switch {
		case strings.HasPrefix(rest, "*"):
			rest = rest[1:]
			take(gap)
			saved := rest
			if take(word) == "as" {
				take(gap)
				if take(word) == "" {
					return bad
				}
				take(gap)
			} else {
				rest = saved
			}
		case take(braces) != "":
			take(gap)
		default:
			return bad
		}
		if take(word) != "from" {
			return bad
		}
		take(gap)
		from := take(specifier)
		if from == "" {
			return bad
		}
		if to := from[1 : len(from)-1]; !strings.HasPrefix(to, "./") || strings.Contains(to, "..") || strings.Contains(to, "%") {
			return errors.New("a re-export names a file of src/, starting ./ with no .., not " + clip(to))
		}
		take(gap)
		rest = strings.TrimPrefix(rest, ";")
	}
	return nil
}

// Imports.  The inputs are what keep other code out (only sources are staged
// beside the tests); this scan is a second, textual line.  It does not parse,
// so it reads comments too and errs towards refusing.
const interlude = `(?:\s|/\*(?s:.*?)\*/|//[^\n]*\n)*`

var (
	// import( and require( take one string literal and nothing computed.
	call        = regexp.MustCompile(`\b(?:import|require)` + interlude + `\(`)
	literalCall = regexp.MustCompile(`^` + interlude + "(?:\"[^\"\n]*\"|'[^'\n]*'|`[^`$\n]*`)" + interlude + `[),]`)
	// What follows "from" or a bare "import".
	named = regexp.MustCompile(`\b(?:from|import)` + interlude + `["']`)
)

// literals calls visit with what follows each quote up to its partner on the
// same line, escapes undone.  Every quote is tried, so no miscount of quotes
// in a comment or a pattern can hide a string.
func literals(text string, visit func(at int, value string) error) error {
	for i := 0; i < len(text); i++ {
		quote := text[i]
		if quote != '"' && quote != '\'' && quote != '`' {
			continue
		}
		var b strings.Builder
		for j := i + 1; j < len(text) && text[j] != '\n' && j-i < 4096; j++ {
			if text[j] == quote {
				if err := visit(i, b.String()); err != nil {
					return err
				}
				break
			}
			if text[j] != '\\' || j+1 == len(text) {
				b.WriteByte(text[j])
				continue
			}
			j++
			digits := ""
			switch {
			case text[j] == 'x' && j+2 < len(text):
				digits, j = text[j+1:j+3], j+2
			case text[j] == 'u' && j+1 < len(text) && text[j+1] == '{':
				if end := strings.IndexByte(text[j:], '}'); end > 2 {
					digits, j = text[j+2:j+end], j+end
				}
			case text[j] == 'u' && j+4 < len(text):
				digits, j = text[j+1:j+5], j+4
			default:
				b.WriteByte(text[j])
				continue
			}
			if n, err := strconv.ParseUint(digits, 16, 32); err == nil {
				b.WriteRune(rune(n))
			}
		}
	}
	return nil
}

// staysInSrc refuses a relative specifier that leads out of src/, a computed
// import, and a specifier that names a place rather than a package.
func staysInSrc(file, text string) error {
	for _, m := range call.FindAllStringIndex(text, -1) {
		if !literalCall.MatchString(text[m[1]:]) {
			return errors.New("import( and require( take one string literal, at " + clip(text[m[0]:]))
		}
	}
	specifiers := map[int]bool{}
	for _, m := range named.FindAllStringIndex(text, -1) {
		specifiers[m[1]-1] = true
	}
	return literals(text, func(at int, value string) error {
		relative := value == ".." || strings.HasPrefix(value, "./") || strings.HasPrefix(value, "../")
		if relative {
			to := path.Join(path.Dir(file), value)
			if (to != "src" && !strings.HasPrefix(to, "src/")) || strings.Contains(value, "%") {
				return errors.New(clip(value) + " leaves src/")
			}
			return nil
		}
		if specifiers[at] && (strings.HasPrefix(value, "/") || strings.HasPrefix(value, "#") ||
			strings.Contains(strings.TrimPrefix(value, "node:"), ":")) {
			return errors.New(clip(value) + " names a place, not a package")
		}
		return nil
	})
}

// forbidden in any test file.
var forbiddenInTests = []*regexp.Regexp{regexp.MustCompile(`TF_SABOTAGE`), regexp.MustCompile(`NEVER_PASS`),
	regexp.MustCompile(`\.(todo|skip)\b`)}

// Once a package tests with the test library, its tests also may not take
// hooks or assertions straight from the runtime, which sabotage cannot reach.
//
// TODO(KILN22 section 4.2): make this unconditional when the pilot package's
// tests have moved to that library.
var runtimeImport = regexp.MustCompile(`["'` + "`" + `]node:(test|assert)\b`)

const testLibrary = "@coding-adventures/test-bootstrap"

// judgeTestFiles requires the test files on disk to be the declared ones, with
// nothing in them that lets a run prove less than it shows.
func judgeTestFiles(v *kp.Verdict, a kp.Action, read kp.Reader, list kp.Lister) {
	banned := forbiddenInTests
	m, err := readManifest(read, "package.json")
	if err != nil {
		v.Fail("source-unreadable", "package.json cannot be read")
	}
	if m.Dependencies[testLibrary] != "" || m.DevDependencies[testLibrary] != "" {
		banned = append(append([]*regexp.Regexp(nil), banned...), runtimeImport)
	}
	var onDisk []string
	for _, f := range walk(v, list, "tests") {
		if strings.HasSuffix(f, ".test.ts") {
			onDisk = append(onDisk, f)
		}
		data, err := read.ReadFile(f)
		if err != nil {
			v.Fail("source-unreadable", err.Error())
			continue
		}
		for _, re := range banned {
			if found := re.Find(data); found != nil {
				v.Fail("forbidden-in-test", f+" contains "+string(found))
			}
		}
	}
	var declared []string
	for _, in := range a.Inputs {
		if strings.HasSuffix(in, ".test.ts") {
			declared = append(declared, in)
		}
	}
	sort.Strings(declared)
	sort.Strings(onDisk)
	for _, f := range onDisk {
		if !contains(declared, f) {
			v.Fail("test-file-undeclared", f+" is not a declared test file")
		}
	}
	for _, f := range declared {
		if !contains(onDisk, f) {
			v.Fail("test-file-missing", f+" is declared but not there")
		}
	}
}

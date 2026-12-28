package npm

// Checks on the sources themselves.  Coverage only means something if nothing
// can hide from it: not a file the compiler builds but the report skips, not a
// comment that turns measuring or type checking off, not code in the one file
// that is exempt.

import (
	"bytes"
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

// mapComment returns the name of a source map directive if the bytes hold one,
// in a comment, a string or anywhere else.  The runtime takes a script's map
// from such a comment, and a hand-written map can credit lines that never ran.
func mapComment(data []byte) string {
	for _, name := range []string{"sourceMappingURL", "sourceURL"} {
		if bytes.Contains(data, []byte(name)) {
			return name
		}
	}
	return ""
}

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
	// What a source may import by name.  A manifest that cannot be read allows
	// nothing.
	var allowed importable
	if m, err := readManifest(read, "package.json"); err == nil {
		if m.Redirects {
			v.Fail("manifest-redirects", `package.json may not have "exports" or "imports"`)
		}
		allowed = importableFrom(m)
	}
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
		judgeText(v, f, data)
		if found := mapComment(data); found != "" {
			v.Fail("source-map-comment", f+" contains "+found)
		}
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
		if err := staysInSrc(f, text, allowed); err != nil {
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
	literalCall = regexp.MustCompile(`^` + interlude + "(\"[^\"\n]*\"|'[^'\n]*'|`[^`$\n]*`)" + interlude + `[),]`)
	// What follows "from" or a bare "import".
	named = regexp.MustCompile(`\b(?:from|import)` + interlude + `["']`)
	// A directive that pulls a file into the compile.
	reference = regexp.MustCompile(`///\s*<reference[^>\n]*\bpath\s*=`)
)

// loaders make ways of loading that the scan would not see.
var loaders = []string{"createRequire", "getBuiltinModule"}

// npmName is a package name as the registry takes a new one.
var npmName = regexp.MustCompile(`^(@[a-z0-9][a-z0-9._~-]*/)?[a-z0-9][a-z0-9._~-]*$`)

// importable is what a source may name: the package itself, by exactly its own
// name, and anything inside a dependency.
type importable struct {
	self         string
	dependencies map[string]bool
}

// importableFrom takes from a manifest the names that are package names.
// "module" is left out: the runtime gives that name to its own module builtin,
// whatever is installed.
func importableFrom(m manifest) importable {
	out := importable{dependencies: map[string]bool{}}
	usable := func(name string) bool { return len(name) <= 214 && npmName.MatchString(name) && name != "module" }
	if usable(m.Name) {
		out.self = m.Name
	}
	for _, group := range []map[string]string{m.Dependencies, m.DevDependencies} {
		for name := range group {
			if usable(name) {
				out.dependencies[name] = true
			}
		}
	}
	return out
}

// packageName is the package a bare specifier names: its first segment, or two
// for a scoped one.
func packageName(specifier string) string {
	parts := strings.Split(specifier, "/")
	if strings.HasPrefix(specifier, "@") && len(parts) > 1 {
		return parts[0] + "/" + parts[1]
	}
	return parts[0]
}

// mayImport accepts a builtin by its "node:" name, the package's own name with
// nothing after it, or a path inside a dependency.  "node:module" makes
// loaders, so it is not among the builtins.
func mayImport(specifier string, allowed importable) bool {
	if strings.ContainsAny(specifier, "%\\\n\r") || contains(strings.Split(specifier, "/"), "..") {
		return false
	}
	if builtin, ok := strings.CutPrefix(specifier, "node:"); ok {
		return builtin != "" && builtin != "module" && !strings.Contains(builtin, ":")
	}
	name := packageName(specifier)
	if allowed.self != "" && name == allowed.self {
		return specifier == allowed.self
	}
	return allowed.dependencies[name]
}

// escape is a character written as \uXXXX or \u{X}.
var escape = regexp.MustCompile(`\\u(?:\{0*([0-9A-Fa-f]{1,6})\}|([0-9A-Fa-f]{4}))`)

// escapedName returns an escape that writes an ASCII letter, digit, "_" or "$".
// In a name that hides it from the searches here, and telling a name from a
// string needs a parser, so it is refused anywhere.
func escapedName(text string) string {
	for _, m := range escape.FindAllStringSubmatch(text, -1) {
		n, err := strconv.ParseUint(m[1]+m[2], 16, 32)
		if err == nil && n < 0x80 && len(word.FindString("a"+string(rune(n)))) == 2 {
			return m[0]
		}
	}
	return ""
}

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

// staysInSrc holds every specifier in a source, whether it follows "from", a
// bare "import", "import(" or "require(", to a file of src/, a builtin or a
// declared package.  A relative string anywhere must stay in src/ too.
func staysInSrc(file, text string, allowed importable) error {
	if found := escapedName(text); found != "" {
		return errors.New("a source may not write a letter, digit, _ or $ as " + found)
	}
	for _, loader := range loaders {
		if strings.Contains(text, loader) {
			return errors.New("a source may not use " + loader)
		}
	}
	if reference.MatchString(text) {
		return errors.New("a source may not reference a path")
	}
	specifiers := map[int]bool{} // where each specifier's quote is
	for _, m := range call.FindAllStringIndex(text, -1) {
		literal := literalCall.FindStringSubmatchIndex(text[m[1]:])
		if literal == nil {
			return errors.New("import( and require( take one string literal, at " + clip(text[m[0]:]))
		}
		specifiers[m[1]+literal[2]] = true
	}
	for _, m := range named.FindAllStringIndex(text, -1) {
		specifiers[m[1]-1] = true
	}
	read := map[int]bool{}
	err := literals(text, func(at int, value string) error {
		read[at] = true
		relative := value == "." || value == ".." || strings.HasPrefix(value, "./") || strings.HasPrefix(value, "../")
		if relative {
			to := path.Join(path.Dir(file), value)
			if (to != "src" && !strings.HasPrefix(to, "src/")) || strings.Contains(value, "%") {
				return errors.New(clip(value) + " leaves src/")
			}
			return nil
		}
		if specifiers[at] && !mayImport(value, allowed) {
			return errors.New(clip(value) + " is not a node: builtin or a declared dependency")
		}
		return nil
	})
	for at := range specifiers {
		if err == nil && !read[at] {
			return errors.New("a specifier cannot be read, at " + clip(text[at:]))
		}
	}
	return err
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

// judgeConfigText holds the configurations the action compiles with to the
// text rule.
func judgeConfigText(v *kp.Verdict, a kp.Action, read kp.Reader) {
	for _, in := range a.Inputs {
		if !isConfig(in) {
			continue
		}
		data, err := read.ReadFile(in)
		if err != nil {
			v.Fail("source-unreadable", err.Error())
			continue
		}
		judgeText(v, in, data)
	}
}

// judgeTestFiles requires every test file on disk to be run by some test action
// of the package, and this action's own to be there, with nothing in any of
// them that lets a run prove less than it shows.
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
		judgeText(v, f, data)
		if found := mapComment(data); found != "" {
			v.Fail("source-map-comment", f+" contains "+found)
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
		if !contains(declared, f) && !contains(a.PackageTests, f) {
			v.Fail("test-file-undeclared", f+" is not a declared test file")
		}
	}
	for _, f := range declared {
		if !contains(onDisk, f) {
			v.Fail("test-file-missing", f+" is declared but not there")
		}
	}
}

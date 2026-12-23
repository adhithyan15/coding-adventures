package npm

// Checks on the sources themselves.  Coverage only means something if nothing
// can hide from it: not a file the compiler builds but the report skips, not a
// comment that turns measuring or type checking off, not code in the one file
// that is exempt.

import (
	"encoding/json"
	"errors"
	"path"
	"regexp"
	"sort"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const (
	// barrel is the one source exempt from coverage, because it may hold
	// nothing but re-exports.
	barrel = "src/index.ts"
	// expectedTests, when a package has it, must say what the declaration says.
	expectedTests = "tests/expected-tests.txt"
)

// walk returns every file under a top-level directory of the package, failing
// on anything that is not a plain directory or regular file.
func walk(v *kp.Verdict, read kp.Reader, top string) []string {
	var files []string
	var visit func(string)
	visit = func(dir string) {
		entries, err := read.List(dir)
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
	root, err := read.List(".")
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
func judgeSources(v *kp.Verdict, read kp.Reader) {
	for _, f := range walk(v, read, "src") {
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
		if take(specifier) == "" {
			return bad
		}
		take(gap)
		rest = strings.TrimPrefix(rest, ";")
	}
	return nil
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
func judgeTestFiles(v *kp.Verdict, a kp.Action, read kp.Reader) {
	banned := forbiddenInTests
	var m manifest
	data, err := read.ReadFile("package.json")
	if err == nil {
		err = json.Unmarshal(data, &m)
	}
	if err != nil {
		v.Fail("source-unreadable", "package.json cannot be read")
	}
	if m.Dependencies[testLibrary] != "" || m.DevDependencies[testLibrary] != "" {
		banned = append(append([]*regexp.Regexp(nil), banned...), runtimeImport)
	}
	var onDisk []string
	for _, f := range walk(v, read, "tests") {
		if strings.HasSuffix(f, ".test.ts") {
			onDisk = append(onDisk, f)
		}
		data, err := read.ReadFile(f)
		if err != nil {
			v.Fail("source-unreadable", err.Error())
			continue
		}
		// The list of names is data, not a test.
		if f == expectedTests {
			judgeExpected(v, a, string(data))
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

// judgeExpected compares the package's own list of test names, one a line,
// with the declaration, in both directions.
func judgeExpected(v *kp.Verdict, a kp.Action, list string) {
	var names []string
	for _, line := range strings.Split(list, "\n") {
		if line = strings.TrimSuffix(line, "\r"); line != "" {
			names = append(names, line)
		}
	}
	sort.Strings(names)
	want := append([]string(nil), a.Tests...)
	sort.Strings(want)
	if len(names) == 0 || strings.Join(names, "\n") != strings.Join(want, "\n") {
		v.Fail("expected-list-differs", expectedTests+" and the declaration name different tests")
	}
}

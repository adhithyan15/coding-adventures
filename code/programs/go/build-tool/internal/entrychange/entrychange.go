// Package entrychange answers one question about a change: did it alter how
// some TypeScript package is reached from outside (CI-S26)?
//
// # Why it matters
//
// An in-repo consumer reaches a library through a `file:` dependency, and
// what it loads is decided by the library's package.json and file layout:
//
//	consumer ── import "lib" ──▶ lib/package.json  "exports": "./dist/index.js"
//	                                                  │
//	                                                  ▼
//	                             lib/dist/index.js    only there if somebody
//	                                                  built lib first
//
// Editing the inside of a function cannot break that route. Editing the
// entry fields, or adding and removing files under src/, can. So only those
// edits are worth the price of running every consumer from a clean tree.
//
// # The triggers
//
//	a package.json field          main module types typings exports type files
//	                              bin imports typesVersions browser name, the
//	                              "prepare" script, the set of file: specifiers
//	a file added or deleted       under src/ (test files excepted), or at a
//	                              path an entry field names, at base or head
//	a tsconfig*.json option       outDir rootDir declarationDir composite noEmit
//
// Fields are compared as compacted raw JSON, so key order counts: in
// "exports", the first matching condition wins, and swapping "import" with
// "default" changes what loads.
//
// Anything that cannot be read or parsed is a trigger. A detector that says
// "nothing changed" because it could not look would be a silent pass.
//
// The package is pure: the only way to a file is the reader the caller
// injects.
package entrychange

import (
	"bytes"
	"encoding/json"
	"errors"
	"io/fs"
	"path"
	"sort"
	"strings"
)

// Change is one path of the diff. Status is git's A, M or D; a rename is
// reported as D of the old path plus A of the new one.
type Change struct {
	Path   string // repository-relative, "/" separated
	Status byte
}

// Package is one TypeScript package or program directory.
type Package struct {
	Name string // the build tool's name, e.g. "typescript/directed-graph"
	Dir  string // repository-relative, "/" separated
}

// Reader returns one file's content at a revision. A file that does not
// exist there is an error matching fs.ErrNotExist; every other error means
// the file could not be read.
type Reader func(rev, path string) ([]byte, error)

// Trigger is one package whose way in changed, and why.
type Trigger struct {
	Package string
	Reasons []string // sorted, never empty
}

// entryFields are compared whole.
var entryFields = []string{
	"bin", "browser", "exports", "files", "imports", "main", "module",
	"name", "type", "types", "typesVersions", "typings",
}

// pathFields are the fields whose strings name files of the package.
var pathFields = []string{
	"bin", "browser", "exports", "files", "imports", "main", "module",
	"types", "typesVersions", "typings",
}

var dependencyFields = []string{
	"dependencies", "devDependencies", "optionalDependencies", "peerDependencies",
}

var tsconfigOptions = []string{"composite", "declarationDir", "noEmit", "outDir", "rootDir"}

// Detect returns the triggered packages, sorted by name. base and head are
// the revisions handed to read.
func Detect(changes []Change, packages []Package, base, head string, read Reader) []Trigger {
	var triggers []Trigger
	for _, pkg := range packages {
		own := changesIn(pkg, packages, changes)
		if len(own) == 0 {
			continue
		}
		d := detector{dir: pkg.Dir, base: base, head: head, read: read, reasons: map[string]bool{}}
		d.inspect(own)
		if len(d.reasons) == 0 {
			continue
		}
		reasons := make([]string, 0, len(d.reasons))
		for reason := range d.reasons {
			reasons = append(reasons, reason)
		}
		sort.Strings(reasons)
		triggers = append(triggers, Trigger{Package: pkg.Name, Reasons: reasons})
	}
	sort.Slice(triggers, func(i, j int) bool { return triggers[i].Package < triggers[j].Package })
	return triggers
}

// changesIn returns the changes whose innermost package directory is pkg's,
// with each path made relative to it.
func changesIn(pkg Package, packages []Package, changes []Change) []Change {
	var own []Change
	for _, change := range changes {
		relative, inside := strings.CutPrefix(change.Path, pkg.Dir+"/")
		if !inside {
			continue
		}
		nested := false
		for _, other := range packages {
			if len(other.Dir) > len(pkg.Dir) && strings.HasPrefix(change.Path, other.Dir+"/") {
				nested = true
			}
		}
		if !nested {
			own = append(own, Change{Path: relative, Status: change.Status})
		}
	}
	return own
}

type detector struct {
	dir, base, head string
	read            Reader
	reasons         map[string]bool
}

func (d *detector) inspect(changes []Change) {
	var moved []Change // added or deleted, the manifest aside
	for _, change := range changes {
		name := path.Base(change.Path)
		switch {
		case change.Path == "package.json":
			d.compareManifests()
		case strings.HasPrefix(name, "tsconfig") && strings.HasSuffix(name, ".json"):
			d.compareTsconfig(change.Path)
		}
		if change.Status == 'A' || change.Status == 'D' {
			moved = append(moved, change)
		}
	}
	if len(moved) == 0 {
		return
	}
	var sources []Change
	for _, change := range moved {
		if strings.HasPrefix(change.Path, "src/") && !IsTestFile(change.Path) {
			d.reasons[verb(change.Status)+" "+change.Path] = true
		} else {
			sources = append(sources, change)
		}
	}
	if len(sources) == 0 {
		return
	}
	var patterns []string
	for _, rev := range []string{d.base, d.head} {
		manifest, _, ok := d.manifest(rev, "package.json", false)
		if !ok {
			return // already recorded as unreadable
		}
		for _, field := range pathFields {
			patterns = append(patterns, paths(field, manifest[field])...)
		}
	}
	for _, change := range sources {
		for _, pattern := range patterns {
			if matches(pattern, change.Path) {
				d.reasons[verb(change.Status)+" entry path "+change.Path] = true
			}
		}
	}
}

func verb(status byte) string {
	if status == 'D' {
		return "deleted"
	}
	return "added"
}

// IsTestFile reports whether a package-relative path is a test, which no
// consumer imports.
func IsTestFile(name string) bool {
	segments := strings.Split(name, "/")
	for _, segment := range segments[:len(segments)-1] {
		if segment == "__tests__" || segment == "tests" || segment == "test" {
			return true
		}
	}
	base := segments[len(segments)-1]
	return strings.Contains(base, ".test.") || strings.Contains(base, ".spec.")
}

// manifest reads and parses one JSON object. A missing file is an empty
// object with present false. ok is false, with a reason recorded, when the
// file is there but cannot be understood.
func (d *detector) manifest(rev, name string, jsonc bool) (object map[string]json.RawMessage, present, ok bool) {
	data, err := d.read(rev, d.dir+"/"+name)
	if errors.Is(err, fs.ErrNotExist) {
		return map[string]json.RawMessage{}, false, true
	}
	side := "head"
	if rev == d.base {
		side = "base"
	}
	if err != nil {
		d.reasons[name+": unreadable at "+side] = true
		return nil, false, false
	}
	if jsonc {
		data = stripJSONC(data)
	}
	if err := json.Unmarshal(data, &object); err != nil || object == nil {
		d.reasons[name+": not a JSON object at "+side] = true
		return nil, false, false
	}
	return object, true, true
}

func (d *detector) compareManifests() {
	before, hadBefore, okBefore := d.manifest(d.base, "package.json", false)
	after, hasAfter, okAfter := d.manifest(d.head, "package.json", false)
	if !okBefore || !okAfter {
		return
	}
	if hadBefore != hasAfter {
		if hasAfter {
			d.reasons["package.json: added"] = true
		} else {
			d.reasons["package.json: deleted"] = true
		}
		return
	}
	for _, field := range entryFields {
		if compact(before[field]) != compact(after[field]) {
			d.reasons["package.json: "+field] = true
		}
	}
	if compact(member(before["scripts"], "prepare")) != compact(member(after["scripts"], "prepare")) {
		d.reasons["package.json: scripts.prepare"] = true
	}
	if fileSpecifiers(before) != fileSpecifiers(after) {
		d.reasons["package.json: file: dependencies"] = true
	}
}

func (d *detector) compareTsconfig(name string) {
	before, _, okBefore := d.manifest(d.base, name, true)
	after, _, okAfter := d.manifest(d.head, name, true)
	if !okBefore || !okAfter {
		return
	}
	for _, option := range tsconfigOptions {
		if compact(member(before["compilerOptions"], option)) != compact(member(after["compilerOptions"], option)) {
			d.reasons[name+": "+option] = true
		}
	}
}

// compact removes insignificant white space and nothing else: member order
// is kept. An absent member is "".
func compact(raw json.RawMessage) string {
	if raw == nil {
		return ""
	}
	var out bytes.Buffer
	if err := json.Compact(&out, raw); err != nil {
		return string(raw)
	}
	return out.String()
}

// member is one member of a raw JSON object, or nil.
func member(raw json.RawMessage, key string) json.RawMessage {
	var object map[string]json.RawMessage
	if json.Unmarshal(raw, &object) != nil {
		return nil
	}
	return object[key]
}

// fileSpecifiers is the sorted set of "name=file:..." dependencies.
func fileSpecifiers(manifest map[string]json.RawMessage) string {
	set := map[string]bool{}
	for _, field := range dependencyFields {
		var dependencies map[string]any
		if json.Unmarshal(manifest[field], &dependencies) != nil {
			continue
		}
		for name, value := range dependencies {
			if spec, ok := value.(string); ok && strings.HasPrefix(spec, "file:") {
				set[name+"="+spec] = true
			}
		}
	}
	all := make([]string, 0, len(set))
	for entry := range set {
		all = append(all, entry)
	}
	sort.Strings(all)
	return strings.Join(all, "\n")
}

// paths collects every file a field names: all string values, and for
// "browser" the keys too, since they name the files being replaced.
func paths(field string, raw json.RawMessage) []string {
	var value any
	if raw == nil || json.Unmarshal(raw, &value) != nil {
		return nil
	}
	var found []string
	add := func(s string) {
		if s = strings.TrimPrefix(path.Clean(s), "/"); s != "." {
			found = append(found, s)
		}
	}
	var walk func(any)
	walk = func(v any) {
		switch v := v.(type) {
		case string:
			add(v)
		case []any:
			for _, item := range v {
				walk(item)
			}
		case map[string]any:
			for key, item := range v {
				if field == "browser" {
					add(key)
				}
				walk(item)
			}
		}
	}
	walk(value)
	return found
}

// matches reports whether an entry field's string covers name. A "*" stands
// for any run of characters, "/" included, as in "exports" subpath patterns.
func matches(pattern, name string) bool {
	prefix, suffix, wildcard := strings.Cut(pattern, "*")
	if !wildcard {
		return pattern == name
	}
	return len(name) >= len(prefix)+len(suffix) &&
		strings.HasPrefix(name, prefix) && strings.HasSuffix(name, suffix)
}

// stripJSONC turns tsconfig's dialect (// and /* */ comments, trailing
// commas) into JSON. Strings are copied untouched.
func stripJSONC(data []byte) []byte {
	out := make([]byte, 0, len(data))
	for i := 0; i < len(data); i++ {
		switch c := data[i]; {
		case c == '"':
			start := i
			for i++; i < len(data) && data[i] != '"'; i++ {
				if data[i] == '\\' {
					i++
				}
			}
			out = append(out, data[start:min(i+1, len(data))]...)
		case c == '/' && i+1 < len(data) && data[i+1] == '/':
			for i < len(data) && data[i] != '\n' {
				i++
			}
			out = append(out, '\n')
		case c == '/' && i+1 < len(data) && data[i+1] == '*':
			end := bytes.Index(data[i+2:], []byte("*/"))
			if end < 0 {
				return append(out, data[i:]...) // unterminated: fail to parse
			}
			i += end + 3
			out = append(out, ' ')
		case c == '}' || c == ']':
			trimmed := bytes.TrimRight(out, " \t\r\n")
			if len(trimmed) > 0 && trimmed[len(trimmed)-1] == ',' {
				out = trimmed[:len(trimmed)-1]
			}
			out = append(out, c)
		default:
			out = append(out, c)
		}
	}
	return out
}

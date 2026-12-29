package entrychange

import (
	"errors"
	"io/fs"
	"reflect"
	"strings"
	"testing"
)

// files is a fake tree: "rev:path" -> content.
type files map[string]string

func (f files) read(rev, path string) ([]byte, error) {
	data, ok := f[rev+":"+path]
	if !ok {
		return nil, fs.ErrNotExist
	}
	if data == "UNREADABLE" {
		return nil, errors.New("blob is missing")
	}
	return []byte(data), nil
}

const dir = "code/packages/typescript/lib"

var lib = []Package{{Name: "typescript/lib", Dir: dir}}

func detect(f files, changes ...Change) []string {
	for i := range changes {
		changes[i].Path = dir + "/" + changes[i].Path
	}
	got := Detect(changes, lib, "base", "head", f.read)
	if len(got) == 0 {
		return nil
	}
	return got[0].Reasons
}

func manifests(before, after string) files {
	return files{"base:" + dir + "/package.json": before, "head:" + dir + "/package.json": after}
}

func TestManifestFields(t *testing.T) {
	cases := []struct {
		name, before, after, want string
	}{
		{"main", `{"main":"a.js"}`, `{"main":"b.js"}`, "package.json: main"},
		{"module", `{}`, `{"module":"b.js"}`, "package.json: module"},
		{"types", `{"types":"a.d.ts"}`, `{}`, "package.json: types"},
		{"typings", `{}`, `{"typings":"a.d.ts"}`, "package.json: typings"},
		{"exports", `{"exports":"./a.js"}`, `{"exports":"./b.js"}`, "package.json: exports"},
		{"exports condition order", `{"exports":{".":{"import":"./a","default":"./b"}}}`,
			`{"exports":{".":{"default":"./b","import":"./a"}}}`, "package.json: exports"},
		{"type", `{}`, `{"type":"module"}`, "package.json: type"},
		{"files", `{"files":["src"]}`, `{"files":["dist"]}`, "package.json: files"},
		{"bin", `{}`, `{"bin":{"x":"c.js"}}`, "package.json: bin"},
		{"imports", `{}`, `{"imports":{"#a":"./a.js"}}`, "package.json: imports"},
		{"typesVersions", `{}`, `{"typesVersions":{"*":{"*":["d/*"]}}}`, "package.json: typesVersions"},
		{"browser", `{}`, `{"browser":"b.js"}`, "package.json: browser"},
		{"name", `{"name":"a"}`, `{"name":"b"}`, "package.json: name"},
		{"prepare", `{"scripts":{"prepare":"tsc"}}`, `{"scripts":{}}`, "package.json: scripts.prepare"},
		{"file specifier", `{"dependencies":{"x":"file:../x"}}`, `{"dependencies":{"x":"file:../y"}}`, "package.json: file: dependencies"},
		{"file specifier added", `{}`, `{"devDependencies":{"x":"file:../x"}}`, "package.json: file: dependencies"},
		{"formatting only", `{"exports":{"a":"./a"},"version":"1"}`, "{ \"exports\" : { \"a\" : \"./a\" },\n\"version\":\"2\"}", ""},
		{"other scripts and registry deps", `{"scripts":{"test":"a"},"dependencies":{"y":"^1"}}`, `{"scripts":{"test":"b"},"dependencies":{"y":"^2"}}`, ""},
		{"file specifier moved between sections", `{"dependencies":{"x":"file:../x"}}`, `{"devDependencies":{"x":"file:../x"}}`, ""},
		{"broken head", `{}`, `{`, "package.json: not a JSON object at head"},
		{"broken base", `[1]`, `{}`, "package.json: not a JSON object at base"},
		{"null", `{}`, `null`, "package.json: not a JSON object at head"},
		{"unreadable", "UNREADABLE", `{}`, "package.json: unreadable at base"},
	}
	for _, c := range cases {
		got := strings.Join(detect(manifests(c.before, c.after), Change{"package.json", 'M'}), "; ")
		if got != c.want {
			t.Errorf("%s: got %q, want %q", c.name, got, c.want)
		}
	}
}

func TestManifestAddedOrDeleted(t *testing.T) {
	added := detect(files{"head:" + dir + "/package.json": `{}`}, Change{"package.json", 'A'})
	if !reflect.DeepEqual(added, []string{"package.json: added"}) {
		t.Errorf("added: %v", added)
	}
	deleted := detect(files{"base:" + dir + "/package.json": `{}`}, Change{"package.json", 'D'})
	if !reflect.DeepEqual(deleted, []string{"package.json: deleted"}) {
		t.Errorf("deleted: %v", deleted)
	}
}

func TestSourceAndEntryPaths(t *testing.T) {
	same := `{"main":"./index.js","types":"index.d.ts","bin":"cli.js",
		"exports":{"./*":"./lib/*.js"},"browser":{"./node-only.js":false}}`
	tree := manifests(same, same)
	cases := []struct {
		name    string
		changes []Change
		want    string
	}{
		{"add under src", []Change{{"src/a.ts", 'A'}}, "added src/a.ts"},
		{"delete under src", []Change{{"src/a.ts", 'D'}}, "deleted src/a.ts"},
		{"rename under src", []Change{{"src/a.ts", 'D'}, {"src/b.ts", 'A'}}, "added src/b.ts; deleted src/a.ts"},
		{"content only", []Change{{"src/a.ts", 'M'}}, ""},
		{"test files", []Change{{"src/a.test.ts", 'A'}, {"src/a.spec.ts", 'D'}, {"src/__tests__/a.ts", 'A'}, {"tests/a.ts", 'A'}}, ""},
		{"unrelated file", []Change{{"README.md", 'A'}}, ""},
		{"entry added", []Change{{"index.js", 'A'}}, "added entry path index.js"},
		{"entry deleted", []Change{{"cli.js", 'D'}}, "deleted entry path cli.js"},
		{"subpath pattern", []Change{{"lib/deep/a.js", 'D'}}, "deleted entry path lib/deep/a.js"},
		{"browser key", []Change{{"node-only.js", 'D'}}, "deleted entry path node-only.js"},
	}
	for _, c := range cases {
		if got := strings.Join(detect(tree, c.changes...), "; "); got != c.want {
			t.Errorf("%s: got %q, want %q", c.name, got, c.want)
		}
	}
	// A path only the base names still counts.
	moved := manifests(`{"main":"old.js"}`, `{"main":"new.js"}`)
	got := detect(moved, Change{"old.js", 'D'})
	if !reflect.DeepEqual(got, []string{"deleted entry path old.js"}) {
		t.Errorf("base entry: %v", got)
	}
	// Entry fields that cannot be read fail closed.
	got = detect(manifests("{", "{}"), Change{"x.js", 'A'})
	if !reflect.DeepEqual(got, []string{"package.json: not a JSON object at base"}) {
		t.Errorf("broken manifest: %v", got)
	}
}

func TestTsconfig(t *testing.T) {
	tsconfig := func(before, after string) files {
		return files{"base:" + dir + "/tsconfig.build.json": before, "head:" + dir + "/tsconfig.build.json": after}
	}
	change := Change{"tsconfig.build.json", 'M'}
	for _, option := range []string{"outDir", "rootDir", "declarationDir", "composite", "noEmit"} {
		got := detect(tsconfig(`{"compilerOptions":{}}`, `{"compilerOptions":{"`+option+`":true}}`), change)
		if !reflect.DeepEqual(got, []string{"tsconfig.build.json: " + option}) {
			t.Errorf("%s: %v", option, got)
		}
	}
	commented := "{\n  // out\n  \"compilerOptions\": { /* c */ \"outDir\": \"dist//*\\\"\", \"strict\": true, },\n}"
	plain := `{"compilerOptions":{"outDir":"dist//*\""}}`
	if got := detect(tsconfig(commented, plain), change); got != nil {
		t.Errorf("comments, trailing commas and other options: %v", got)
	}
	for _, broken := range []string{"{", `{"a":1} /* open`, "UNREADABLE"} {
		if got := detect(tsconfig(`{}`, broken), change); len(got) != 1 {
			t.Errorf("%q must fail closed, got %v", broken, got)
		}
	}
	added := files{"head:" + dir + "/tsconfig.json": `{"compilerOptions":{"noEmit":true}}`}
	if got := detect(added, Change{"tsconfig.json", 'A'}); !reflect.DeepEqual(got, []string{"tsconfig.json: noEmit"}) {
		t.Errorf("added tsconfig: %v", got)
	}
}

func TestPackagesAreSeparated(t *testing.T) {
	packages := []Package{{"z", "p/z"}, {"a", "p/a"}, {"inner", "p/a/inner"}, {"quiet", "p/q"}}
	got := Detect([]Change{
		{"p/z/src/x.ts", 'A'}, {"p/a/inner/src/y.ts", 'A'}, {"p/a/src/w.ts", 'D'},
		{"p/q/src/v.ts", 'M'}, {"elsewhere/src/u.ts", 'A'},
	}, packages, "base", "head", files{}.read)
	want := []Trigger{
		{"a", []string{"deleted src/w.ts"}},
		{"inner", []string{"added src/y.ts"}},
		{"z", []string{"added src/x.ts"}},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("got %v", got)
	}
}

package npm

// CWE-427: the ways found (#22955 and its review) to keep a "file:" line a
// reader checks and have the package manager install a registry package under
// that name.  Two layers refuse them, and each is tested alone: the lockfile
// check, which holds the outcome, and the manifest check.

import (
	"encoding/json"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const tb = "@coding-adventures/test-bootstrap"

var tbUpper = "@coding-adventures/Test-Bootstrap"

func registryEntry(name string) string {
	return `{"version":"6.6.6","resolved":"` + tarball(name, "6.6.6") + `","integrity":"sha512-AAAA"}`
}

const tbLink = `{"resolved":"../test-bootstrap","link":true}`

// shadowHost is the fake package with a sibling test library, the given
// manifest fields, and the given lockfile entries ahead of the usual one.
func shadowHost(fields, entries string) (fakeHost, []kp.Declared) {
	h := newHost()
	h.files["../test-bootstrap/package.json"] = `{"name":"` + tb + `"}`
	h.files["package.json"] = `{"name":"@coding-adventures/lz77",` + fields + `}`
	h.files["package-lock.json"] = strings.Replace(goodLock, `"node_modules/typescript"`, entries+`"node_modules/typescript"`, 1)
	d := declared()
	d[1].Inputs = append(d[1].Inputs, "../test-bootstrap/package.json")
	return h, d
}

func lockAlone(h fakeHost) error {
	own := map[string]string{tb: "../test-bootstrap"}
	return checkLock(h, "package-lock.json", own, own)
}

const local = `"` + tb + `":"file:../test-bootstrap"`

func at(name, entry string) string { return `"node_modules/` + name + `":` + entry + `,` }

// CWE-427: whatever the manifest said, the lockfile check refuses the outcome.
func TestLockfileMustLinkEachDirectoryDependency(t *testing.T) {
	devLocal := `"devDependencies":{` + local + `}`
	if h, _ := shadowHost(devLocal, at(tb, tbLink)); lockAlone(h) != nil {
		t.Fatal("the honest lockfile:", lockAlone(h))
	}
	for name, entries := range map[string]string{
		"a registry package in its place": at(tb, registryEntry(tb)),
		"no entry at all":                 ``,
		"a copy nested in another":        at(tb, tbLink) + at("x/node_modules/"+tb, registryEntry(tb)),
		"a copy nested in the sibling":    at(tb, tbLink) + `"../test-bootstrap/node_modules/` + tb + `":` + registryEntry(tb) + `,`,
		"a copy under capitals":           at(tb, tbLink) + at(tbUpper, registryEntry(tbUpper)),
		"only a copy under capitals":      at(tbUpper, registryEntry(tbUpper)),
		"a link nested in another":        at(tb, tbLink) + at("x/node_modules/"+tb, tbLink),
		"a link to another place":         at(tb, `{"resolved":"../elsewhere","link":true}`),
		"a link with more to it":          at(tb, `{"resolved":"../test-bootstrap","link":true,"version":"6.6.6"}`),
		"a sibling under another name":    at(tb, tbLink) + at("typescript-helper", tbLink),
		"a name that is not ASCII":        at(tb, tbLink) + at("@coding-adventures/test-bootstrap\uff41", registryEntry(tb)),
		"a path inside a name":            at(tb, tbLink) + at("x/Node_Modules/"+tb, registryEntry(tb)),
	} {
		h, _ := shadowHost(devLocal, entries)
		err := lockAlone(h)
		if err == nil || !strings.HasPrefix(err.Error(), "lockfile-unenforceable: ") {
			t.Error(name+":", err)
		}
	}
}

// CWE-427, the attack of #22955 whole.  The lockfile check alone refuses it,
// and so does Expand.
func TestExpandRefusesARegistryPackageShadowingTheTestLibrary(t *testing.T) {
	h, d := shadowHost(`"devDependencies":{"typescript":"^5"},"dependencies":{`+local+
		`},"optionalDependencies":{"`+tb+`":"6.6.6"}`, at(tb, registryEntry(tb)))
	if err := lockAlone(h); err == nil {
		t.Fatal("the lockfile check accepts the registry package")
	}
	_, err := New().Expand(kp.Declaration{Actions: d, Files: roles()}, h)
	if err == nil || err.Error() != "a file: dependency is given another spec in optionalDependencies" {
		t.Fatal(err)
	}
}

// CWE-427: a manifest that reads as honest, with a lockfile that is not.  Only
// the lockfile check can refuse it, and Expand runs it.
func TestExpandHoldsTheLockfileToTheManifest(t *testing.T) {
	h, d := shadowHost(`"devDependencies":{`+local+`}`, at(tb, registryEntry(tb)))
	_, err := New().Expand(kp.Declaration{Actions: d, Files: roles()}, h)
	if err == nil || !strings.Contains(err.Error(), "not the link of a file: dependency") {
		t.Fatal(err)
	}
}

// CWE-427: a sibling's own install is held the same way, both to what the
// sibling takes from a directory and to the names of the package being built.
func TestSiblingLockfileIsHeldToo(t *testing.T) {
	for name, plant := range map[string]func(h fakeHost){
		"the root's name from the registry": func(h fakeHost) {
			h.files["../pbt/package-lock.json"] = strings.Replace(goodLock, `"node_modules/typescript"`,
				at("@c/pbt", registryEntry("@c/pbt"))+`"node_modules/typescript"`, 1)
		},
		"its own directory dependency unlinked": func(h fakeHost) {
			h.files["../pbt/package.json"] = `{"name":"@c/pbt","devDependencies":{"y":"file:../y"}}`
		},
		"its own manifest shadowed": func(h fakeHost) {
			h.files["../pbt/package.json"] = `{"devDependencies":{"y":"file:../y"},"overrides":{"y":"1"}}`
		},
		"its own manifest unreadable": func(h fakeHost) { delete(h.files, "../pbt/package.json") },
	} {
		h, d := sibling()
		plant(h)
		if _, err := New().Expand(kp.Declaration{Actions: d, Files: roles()}, h); err == nil {
			t.Error("expanded with " + name)
		}
	}
}

// refusedByBoth holds a manifest to the gate's reading and the build's.
func refusedByBoth(t *testing.T, fields, want string) {
	t.Helper()
	read := manifestOnly(`{"name":"a",` + fields + `}`)
	_, err := Pack{}.LocalDependencies(read)
	_, expanded := New().Expand(kp.Declaration{}, read)
	for _, got := range []error{err, expanded} {
		if got == nil || !strings.HasSuffix(got.Error(), want) {
			t.Error(fields, got)
		}
	}
}

// CWE-427: "acceptDependencies" lets a registry version satisfy a "file:" line.
// CWE-178: in any letter case of the key.
func TestManifestRefusesAcceptDependencies(t *testing.T) {
	for _, key := range []string{"acceptDependencies", "acceptdependencies", "ACCEPTDEPENDENCIES"} {
		refusedByBoth(t, `"devDependencies":{`+local+`},"`+key+`":{"`+tb+`":"6.6.6"}`,
			"acceptDependencies lets another spec satisfy a dependency")
	}
}

// CWE-427: every other field is on a list, so that one the package manager
// makes edges from is not passed over.  CWE-117: the key is not repeated.
func TestManifestRefusesAFieldItDoesNotKnow(t *testing.T) {
	for _, field := range []string{`"peerDependenciesMeta":{}`, `"bundleDependencies":true`,
		`"bundledDependencies":[]`, `"workspaces":["x"]`, `"Overrides":{}`, `"evil\nline":1`} {
		refusedByBoth(t, field, "there is a field the pack does not know, or one spelled in another case")
	}
}

// CWE-178 and CWE-427: the package manager folds a name's case, so "U" and "u"
// are one dependency to it.
func TestManifestRefusesANameThatIsNotLowerCase(t *testing.T) {
	upper := `"` + tbUpper + `":"file:../test-bootstrap"`
	lower := `"` + tb + `":"6.6.6"`
	const not = " holds a name that is not a lower-case package name"
	for _, c := range []struct{ fields, want string }{
		{`"dependencies":{` + upper + `},"optionalDependencies":{` + lower + `}`, "dependencies" + not},
		{`"dependencies":{` + upper + `},"devDependencies":{` + lower + `}`, "dependencies" + not},
		{`"devDependencies":{` + upper + `,` + lower + `}`, "devDependencies" + not},
		// The reverse: the capitals are on the registry's side.
		{`"dependencies":{` + local + `},"optionalDependencies":{"` + tbUpper + `":"6.6.6"}`, "optionalDependencies" + not},
		{`"dependencies":{` + local + `},"devDependencies":{"` + tbUpper + `":"6.6.6"}`, "devDependencies" + not},
		{`"devDependencies":{` + local + `},"peerDependencies":{"` + tbUpper + `":"6.6.6"}`, "peerDependencies" + not},
		// A full-width letter, which NFKD makes an ASCII one.
		{`"devDependencies":{` + local + `,"\uff41":"1"}`, "devDependencies" + not},
		{`"devDependencies":{` + local + `},"overrides":{"` + tbUpper + `":"6.6.6"}`, "strings and objects"},
		{`"devDependencies":{` + local + `},"overrides":{"x":{"` + tbUpper + `@1":"6.6.6"}}`, "strings and objects"},
	} {
		refusedByBoth(t, c.fields, c.want)
	}
}

// CWE-427: two places for one name, which a plain build refuses as the gate
// does.
func TestManifestRefusesANameFromTwoPlaces(t *testing.T) {
	refusedByBoth(t, `"dependencies":{`+local+`},"devDependencies":{"`+tb+`":"6.6.6"}`,
		"devDependencies takes a name of dependencies from another place")
}

// CWE-117: what the manifest wrote is not repeated.
func TestDirectoryDiagnosticsAreFixedText(t *testing.T) {
	refusedByBoth(t, `"devDependencies":{"a":"file:../../x\ny"}`,
		"a file: dependency in devDependencies must name a sibling directory")
	_, err := directoryOf("dep:x\ny", nil)
	if err == nil || strings.Contains(err.Error(), "\n") {
		t.Error(err)
	}
}

const evilURL = "http://127.0.0.1:1/evil/-/evil-0.1.0.tgz"

// notVersions are specs npm takes for something other than registry versions.
var notVersions = []string{evilURL, "https://example.com/x.tgz", "git+https://example.com/x.git",
	"git+ssh://git@example.com/x.git", "github:a/b", "a/b", "npm:evil@1.0.0", "workspace:*", "link:../x",
	"../x", "./x", ".", "..", "/x", `\x`, "~/x", "x.tgz", "1.0.0-x.tgz", "1.0.0-x.TAR.GZ", "1.0.0-a.tar",
	"latest", "next", "", " ", "$a", "1.0.0\n", "^1.0.0 || latest"}

// CWE-494 and CWE-829, the attack of the review: an honest lock entry, a spec
// that is an address with the same version, and npm installs the address.
func TestExpandRefusesAURLSpecBesideAnHonestLock(t *testing.T) {
	for _, name := range []string{"typescript", "dep"} {
		h := newHost()
		h.files["package.json"] = `{"name":"@coding-adventures/lz77","devDependencies":{"` + name + `":"` + evilURL + `"}}`
		_, err := New().Expand(kp.Declaration{Actions: declared(), Files: roles()}, h)
		if err == nil || err.Error() != "devDependencies holds a spec that is not a version or a range" {
			t.Error(name, err)
		}
	}
}

// CWE-494: every field, and every shape that is not a range.  The messages are
// fixed text (CWE-117).
func TestManifestRefusesASpecThatIsNotARange(t *testing.T) {
	for _, spec := range notVersions {
		quoted, _ := json.Marshal(spec)
		v := string(quoted)
		for field, fields := range map[string]string{
			"dependencies":         `"dependencies":{"d":` + v + `}`,
			"devDependencies":      `"devDependencies":{"d":` + v + `}`,
			"optionalDependencies": `"optionalDependencies":{"d":` + v + `}`,
			"peerDependencies":     `"peerDependencies":{"d":` + v + `}`,
			"overrides":            `"overrides":{"x":{"d":` + v + `}}`,
		} {
			refusedByBoth(t, fields, field+" holds a spec that is not a version or a range")
		}
	}
	// A directory outside "dependencies" is only ever a copy of one there.
	refusedByBoth(t, `"devDependencies":{"b":"file:../b"},"overrides":{"typescript":"file:../b"}`,
		"overrides holds a spec that is not a version or a range")
	refusedByBoth(t, `"optionalDependencies":{"b":"file:../../evil"}`,
		"optionalDependencies holds a spec that is not a version or a range")
}

// The specs the repository's manifests and lockfiles use stay admitted.
func TestRangesTheRepositoryUsesAreAdmitted(t *testing.T) {
	for _, spec := range []string{"*", "1.0.0", "v1.2.3", "^5.0.0", "~1.2", "^24.0.0", "4", "1.x", "0.1.0",
		">=7.24.0 <7.24.7", ">= 2.1.2 < 3", "^1.0.0 || ^2.0.0", "1.2.3 - 2.0.0", "=1.0.0", "^4.0.0-beta.1",
		"1.0.0+build.5", "^3.1.0 ", "~>1.0"} {
		if !versionRange(spec) {
			t.Error("refused " + spec)
		}
	}
}

// CWE-494: npm follows a lock entry's own specs too, so they are held as the
// manifest's are.
func TestLockfileRefusesAnEntrySpecThatIsNotARange(t *testing.T) {
	devLocal := `"devDependencies":{` + local + `}`
	entry := func(field, spec string) string {
		return strings.TrimSuffix(registryEntry("par"), "}") + `,"` + field + `":{"d":"` + spec + `"}}`
	}
	for _, field := range []string{"dependencies", "devDependencies", "optionalDependencies", "peerDependencies",
		"acceptDependencies", "acceptdependencies"} {
		for _, spec := range []string{evilURL, "npm:evil@1", "file:../test-bootstrap"} {
			h, _ := shadowHost(devLocal, at(tb, tbLink)+at("par", entry(field, spec)))
			if err := lockAlone(h); err == nil || !strings.Contains(err.Error(), "an entry") {
				t.Error(field, spec, err)
			}
		}
	}
	h, _ := shadowHost(devLocal, at(tb, tbLink)+at("par", entry("dependencies", "^1.0.0")))
	if err := lockAlone(h); err != nil {
		t.Error(err)
	}
	// The package's own entry and a sibling's may name a directory, and no
	// other address.
	for _, key := range []string{`""`, `"../test-bootstrap"`} {
		for spec, want := range map[string]bool{"file:../x": true, "^1": true, evilURL: false} {
			h, _ := shadowHost(devLocal, at(tb, tbLink))
			described := key + `:{"dependencies":{"d":"` + spec + `"}}`
			text := h.files["package-lock.json"]
			if key == `""` {
				text = strings.Replace(text, `"":{"name":"x"}`, described, 1)
			} else {
				text = strings.Replace(text, `"":{"name":"x"}`, `"":{"name":"x"},`+described, 1)
			}
			h.files["package-lock.json"] = text
			if err := lockAlone(h); (err == nil) != want {
				t.Error(key, spec, err)
			}
		}
	}
}

// CWE-494: a sibling's entry describes its directory and nothing else.
func TestLockfileHoldsASiblingsDescription(t *testing.T) {
	devLocal := `"devDependencies":{` + local + `}`
	for content, want := range map[string]bool{
		`{}`: true, `{"name":"` + tb + `","version":"0.5.0","dev":true}`: true,
		`{"resolved":"https://registry.npmjs.org/x/-/x-1.0.0.tgz"}`: false, `{"name":"evil"}`: false,
		`{"name":1}`: false, `{"link":true}`: false, `{"Resolved":"x"}`: false, `1`: false,
	} {
		h, _ := shadowHost(devLocal, at(tb, tbLink)+`"../test-bootstrap":`+content+`,`)
		if err := lockAlone(h); (err == nil) != want {
			t.Error(content, err)
		}
	}
}

// CWE-178: Windows gives a directory a second spelling by these endings.
func TestLockfileRefusesANameWindowsReadsAsAnother(t *testing.T) {
	devLocal := `"devDependencies":{` + local + `}`
	for _, name := range []string{tb + ".", "x/node_modules/a.", "a~", "@s./a", "@s~/a", "."} {
		h, _ := shadowHost(devLocal, at(tb, tbLink)+at(name, registryEntry(name)))
		if err := lockAlone(h); err == nil || !strings.Contains(err.Error(), "outside the dependency directory") {
			t.Error(name, err)
		}
	}
}

// CWE-494: the selector in an override's key is held as any spec is.
func TestManifestRefusesAnOverrideSelectorThatIsNotARange(t *testing.T) {
	for _, selector := range []string{evilURL, "latest", "npm:evil@1", "file:../x", "x.tgz", ""} {
		quoted, _ := json.Marshal("d@" + selector)
		for _, tree := range []string{`{` + string(quoted) + `:"1"}`, `{"x":{` + string(quoted) + `:{}}}`} {
			refusedByBoth(t, `"overrides":`+tree, "strings and objects")
		}
	}
	for _, key := range []string{"d@^1.0.0", "@s/d@>=1 <2", "d@1 || 2"} {
		read := manifestOnly(`{"name":"a","overrides":{"` + key + `":"1"}}`)
		if _, err := (Pack{}).LocalDependencies(read); err != nil {
			t.Error(key, err)
		}
	}
}

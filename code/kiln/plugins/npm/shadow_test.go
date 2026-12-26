package npm

// CWE-427: the ways found (#22955 and its review) to keep a "file:" line a
// reader checks and have the package manager install a registry package under
// that name.  Two layers refuse them, and each is tested alone: the lockfile
// check, which holds the outcome, and the manifest check.

import (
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

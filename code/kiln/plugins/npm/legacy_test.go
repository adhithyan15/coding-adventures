package npm

import (
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

func TestLegacyEnvQuotesAndSlashesPaths(t *testing.T) {
	env := New().LegacyEnv(`C:\tmp dir\report.tap`, "/t/l.info")
	want := `--test-reporter=tap --test-reporter-destination="C:/tmp dir/report.tap"` +
		` --test-reporter=lcov --test-reporter-destination="/t/l.info"`
	if len(env) != 1 || env[0].Name != "NODE_OPTIONS" || env[0].Value != want {
		t.Fatalf("%+v", env)
	}
}

const legacyReport = "TAP version 13\n# Subtest: a\n    # Subtest: b\n    ok 1 - b\n" +
	"    # Subtest: c\n    not ok 2 - c\n    # Subtest: d\n    ok 3 - d # SKIP\n    1..3\n" +
	"not ok 1 - a\n  ---\n  type: 'suite'\n  ...\n1..1\n# tests 3\n"

const legacyCoverage = "SF:src/x.ts\nFNF:0\nFNH:0\nBRF:4\nBRH:3\nLF:10\nLH:10\nend_of_record\n"

func TestLegacyResultsReadsNamesAndCoverage(t *testing.T) {
	tests, cov, err := New().LegacyResults([]byte(legacyReport), []byte(legacyCoverage))
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, x := range tests {
		state := "fail"
		if x.Passed {
			state = "pass"
		}
		got = append(got, x.Name+"="+state)
	}
	if strings.Join(got, ",") != "a > b=pass,a > c=fail,a > d=fail" {
		t.Error(got)
	}
	if len(cov) != 1 || cov[0] != (kp.Coverage{File: "src/x.ts", Line: 10000, Branch: 7500}) {
		t.Error(cov)
	}
}

func TestLegacyResultsRefusesWhatItCannotRead(t *testing.T) {
	for name, in := range map[string][2][]byte{
		"no report":    {nil, []byte(legacyCoverage)},
		"no coverage":  {[]byte(legacyReport), nil},
		"bad report":   {[]byte("hello"), []byte(legacyCoverage)},
		"bad coverage": {[]byte(legacyReport), []byte("hello")},
	} {
		if _, _, err := New().LegacyResults(in[0], in[1]); err == nil {
			t.Error(name + ": accepted")
		}
	}
}

// manifestOnly is a reader that holds one package.json.
type manifestOnly string

func (m manifestOnly) ReadFile(string) ([]byte, error) { return []byte(m), nil }
func (manifestOnly) Glob(string) ([]string, error)     { return nil, nil }

func TestLocalDependenciesNamesEveryDirectoryDependency(t *testing.T) {
	got, err := Pack{}.LocalDependencies(manifestOnly(`{"name":"a","dependencies":{"b":"file:../b","r":"1.0.0"},
		"devDependencies":{"c":"file:../c/"}}`))
	if err != nil || len(got) != 2 || got["b"] != "../b" || got["c"] != "../c" {
		t.Fatal(got, err)
	}
	for _, bad := range []string{`not json`, `{"name":"a","dependencies":{"b":"file:../../b"}}`,
		`{"name":"a","dependencies":{"b":"9"},"devDependencies":{"b":"file:../b"}}`} {
		if _, err := (Pack{}).LocalDependencies(manifestOnly(bad)); err == nil {
			t.Error(bad + ": accepted")
		}
	}
}

// CWE-427: the "file:" line stays where a reader looks, and another field
// decides what npm installs.  The first case is the attack of #22955: the same
// "file:" spec moved to "dependencies", with an optional entry from the
// registry under the same name.
func TestLocalDependenciesRefusesAShadowedDirectoryDependency(t *testing.T) {
	const tb = "@coding-adventures/test-bootstrap"
	const local = `"` + tb + `":"file:../test-bootstrap"`
	const other = `"` + tb + `":"6.6.6"`
	for _, c := range []struct{ rest, field string }{
		{`"dependencies":{` + local + `},"optionalDependencies":{` + other + `}`, "optionalDependencies"},
		{`"devDependencies":{` + local + `},"optionalDependencies":{` + other + `}`, "optionalDependencies"},
		{`"devDependencies":{` + local + `},"peerDependencies":{` + other + `}`, "peerDependencies"},
		{`"devDependencies":{` + local + `},"overrides":{` + other + `}`, "overrides"},
		{`"devDependencies":{` + local + `},"overrides":{"` + tb + `@^0.1":"6.6.6"}`, "overrides"},
		{`"devDependencies":{` + local + `},"overrides":{"` + tb + `":{".":"6.6.6"}}`, "overrides"},
		{`"devDependencies":{` + local + `},"overrides":{"x":{"y@1":{` + other + `}}}`, "overrides"},
		{`"devDependencies":{` + local + `},"overrides":{"` + tb + `":"$` + tb + `"}`, "overrides"},
	} {
		read := manifestOnly(`{"name":"a",` + c.rest + `}`)
		// The diagnostic is fixed text: no name and no value (CWE-117).
		want := "a file: dependency is given another spec in " + c.field
		if _, err := (Pack{}).LocalDependencies(read); err == nil || err.Error() != want {
			t.Error(c.rest, err)
		}
		// Expand, which decides what runs, refuses it too.
		if _, err := (Pack{}).Expand(kp.Declaration{}, read); err == nil || err.Error() != want {
			t.Error("expand: "+c.rest, err)
		}
	}
}

// CWE-427, the other side: a further field that repeats the same spec, or
// speaks of another name, shadows nothing.
func TestLocalDependenciesAllowsFieldsThatShadowNothing(t *testing.T) {
	got, err := Pack{}.LocalDependencies(manifestOnly(`{"name":"a","devDependencies":{"b":"file:../b","r":"1"},
		"optionalDependencies":{"b":"file:../b","o":"2"},"peerDependencies":{"r":"*"},
		"overrides":{"r":"2","b":{"x":"1"},"x":{".":"3","b":"file:../b"},"b@1":{}}}`))
	if err != nil || len(got) != 1 || got["b"] != "../b" {
		t.Fatal(got, err)
	}
}

// CWE-20: a field the check cannot read is refused, not passed over.
func TestLocalDependenciesRefusesAFieldItCannotRead(t *testing.T) {
	for _, bad := range []string{`"optionalDependencies":[]`, `"peerDependencies":{"b":1}`,
		`"overrides":"b"`, `"overrides":{"b":1}`, `"overrides":{"x":{"b":null}}`} {
		if _, err := (Pack{}).LocalDependencies(manifestOnly(`{"name":"a",` + bad + `}`)); err == nil {
			t.Error(bad + ": accepted")
		}
	}
}

// CWE-427, the attack of #22955 whole: the lockfile holds the registry's
// package under the sibling's name, and the lockfile check accepts it, since
// an entry under its own name from the registry is what every entry looks
// like.  Only the manifest check stands between this and the install.
func TestExpandRefusesARegistryPackageShadowingTheTestLibrary(t *testing.T) {
	const tb = "@coding-adventures/test-bootstrap"
	h := newHost()
	h.files["../test-bootstrap/package.json"] = `{"name":"` + tb + `"}`
	h.files["package.json"] = `{"name":"@coding-adventures/lz77","devDependencies":{"typescript":"^5"},` +
		`"dependencies":{"` + tb + `":"file:../test-bootstrap"},"optionalDependencies":{"` + tb + `":"6.6.6"}}`
	h.files["package-lock.json"] = strings.Replace(goodLock, `"node_modules/typescript"`,
		`"node_modules/`+tb+`":{"version":"6.6.6","resolved":"`+tarball(tb, "6.6.6")+
			`","integrity":"sha512-AAAA"},"node_modules/typescript"`, 1)
	if err := checkLock(h, "package-lock.json", map[string]string{"test-bootstrap": "../test-bootstrap"}); err != nil {
		t.Fatal("the premise: the lockfile alone passes:", err)
	}
	d := declared()
	d[1].Inputs = append(d[1].Inputs, "../test-bootstrap/package.json")
	_, err := New().Expand(kp.Declaration{Actions: d, Files: roles()}, h)
	if err == nil || err.Error() != "a file: dependency is given another spec in optionalDependencies" {
		t.Fatal(err)
	}
}

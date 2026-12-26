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

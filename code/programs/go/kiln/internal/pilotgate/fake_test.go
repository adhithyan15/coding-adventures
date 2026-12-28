package pilotgate

// The gate on in-memory trees.  The trees are loaded from this repository, so
// the controls are planted in the real marker, the real declarations and the
// real ci.yml; the pack is the real one.

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/kiln/plugins/npm"
	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

const (
	repo     = "../../../../../.."
	lz77     = "code/packages/typescript/lz77"
	markerAt = "code/kiln/owners/typescript/lz77.json"
	baseID   = "1111111111111111111111111111111111111111"
	headID   = "2222222222222222222222222222222222222222"
)

type tree map[string]string

func (t tree) Files(string, []string) ([]string, error) {
	var out []string
	for f := range t {
		out = append(out, f)
	}
	sort.Strings(out)
	return out, nil
}

func (t tree) Open(name string) (io.ReadCloser, error) {
	data, ok := t[name]
	if !ok {
		return nil, errors.New("no such file: " + name)
	}
	return io.NopCloser(strings.NewReader(data)), nil
}

func (t tree) clone() tree {
	out := tree{}
	for k, v := range t {
		out[k] = v
	}
	return out
}

func (t tree) edit(tb testing.TB, name, old, new string) {
	tb.Helper()
	if !strings.Contains(t[name], old) {
		tb.Fatalf("%s does not hold %q", name, old)
	}
	t[name] = strings.Replace(t[name], old, new, 1)
}

var loaded tree

// repository is a fresh copy of the files the gate reads.
func repository(t testing.TB) tree {
	t.Helper()
	if loaded != nil {
		return asShadow(loaded)
	}
	out := tree{}
	for _, root := range []string{lz77, "code/packages/typescript/test-bootstrap", "code/packages/typescript/pbt",
		"code/packages/typescript/fuzz", "code/specs/contracts/lz77", "code/kiln/owners",
		"code/packages/typescript/tsconfig.base.json", ciWorkflow, gateWorkflow,
		"code/programs/go/kiln/go.mod", gateSources[0], gateSources[1],
		gateSources[3], gateSources[4], historyWorkflow} {
		err := filepath.WalkDir(filepath.Join(repo, root), func(p string, d fs.DirEntry, err error) error {
			if err != nil {
				return err
			}
			if d.IsDir() {
				if n := d.Name(); n == "node_modules" || strings.HasPrefix(n, "dist") || n == "coverage" {
					return filepath.SkipDir
				}
				return nil
			}
			data, err := os.ReadFile(p)
			if err != nil {
				return err
			}
			rel, err := filepath.Rel(repo, p)
			if err != nil {
				return err
			}
			out[filepath.ToSlash(rel)] = string(data)
			return nil
		})
		if err != nil {
			t.Fatal(err)
		}
	}
	loaded = out
	return asShadow(loaded)
}

// asShadow is a copy whose lz77 marker says shadow, whatever the repository's
// says today, so that a test of a state move states both ends of it.  The
// repository's own marker is checked by [TestTheRepositoryValidates].
func asShadow(files tree) tree {
	out := files.clone()
	out[markerAt] = strings.Replace(out[markerAt], `"state":"`+repositoryState+`"`, `"state":"shadow"`, 1)
	return out
}

// repositoryState is where lz77 stands on the ladder of section 8.1.
const repositoryState = Native

// asCommitted is the repository with its own marker.
func asCommitted(t testing.TB) tree {
	t.Helper()
	out := repository(t)
	out.edit(t, markerAt, `"state":"shadow"`, `"state":"`+repositoryState+`"`)
	return out
}

func input(head, base tree, changed ...string) Input {
	return Input{Head: head, Base: base, Packs: []kp.Pack{jsonPack{}}, Changed: changed}
}

// jsonPack is the real pack, except that the older build's two files are JSON
// here, so that a test can write them down.
type jsonPack struct{ npm.Pack }

func (jsonPack) LegacyResults(report, coverage []byte) ([]kp.Test, []kp.Coverage, error) {
	var tests []kp.Test
	var covered []kp.Coverage
	if err := json.Unmarshal(report, &tests); err != nil {
		return nil, nil, err
	}
	return tests, covered, json.Unmarshal(coverage, &covered)
}

var measured = []kp.Coverage{{File: "src/lz77.ts", Line: 10000, Branch: 9900}}

// passingReport is what Kiln says when every declared action of the tree
// passes.
func passingReport(t testing.TB, files Tree, name string) pilot.Report {
	t.Helper()
	got, err := inspect([]kp.Pack{jsonPack{}}, files, name)
	if err != nil {
		t.Fatal(err)
	}
	r := pilot.Report{Schema: pilot.ReportSchema, Package: name, Pack: "npm", Passed: true}
	for _, a := range sortedDeclared(got.Declared) {
		ar := pilot.ActionReport{Name: a, Rule: got.Declared[a].Rule, Status: pilot.Passed}
		for _, test := range got.Declared[a].Tests {
			ar.Tests = append(ar.Tests, kp.Test{Name: test, Passed: true})
		}
		if len(ar.Tests) > 0 {
			ar.Coverage = measured
		}
		r.Actions = append(r.Actions, ar)
	}
	return r
}

type older struct {
	outcome OlderOutcome
	ran     *[]string
}

func (o older) Run(_ context.Context, dir string, lines []string, env func(string, string) []kp.Env) (OlderOutcome, error) {
	if o.ran != nil {
		*o.ran = append(*o.ran, dir)
		*o.ran = append(*o.ran, lines...)
	}
	if len(env("/r", "/c")) == 0 {
		return OlderOutcome{}, errors.New("no environment to report through")
	}
	return o.outcome, nil
}

func olderLike(t testing.TB, r pilot.Report) OlderOutcome {
	t.Helper()
	var tests []kp.Test
	for _, a := range r.Actions {
		tests = append(tests, a.Tests...)
	}
	var report, coverage bytes.Buffer
	if err := errors.Join(json.NewEncoder(&report).Encode(tests), json.NewEncoder(&coverage).Encode(measured)); err != nil {
		t.Fatal(err)
	}
	return OlderOutcome{Passed: true, Report: report.Bytes(), Coverage: coverage.Bytes()}
}

// config is a gate on two trees whose Kiln and BUILD agree.
func config(t testing.TB, head, base tree) Config {
	t.Helper()
	files := Overlay{Head: head, Base: base, Prefixes: JudgeSources([]kp.Pack{jsonPack{}})}
	report := passingReport(t, files, "typescript/lz77")
	return Config{
		Input: input(head, base),
		Judge: Judge{Base: baseID, BuiltFrom: baseID, BaseCheckout: baseID, Head: headID, HeadParent: baseID},
		OS:    "linux",
		Pilot: func(context.Context, string, Tree) (pilot.Report, error) { return report, nil },
		Older: older{outcome: olderLike(t, report)},
	}
}

func codes(failures []kp.Failure) string {
	var out []string
	for _, f := range failures {
		out = append(out, f.Code)
	}
	return strings.Join(out, " ")
}

func sum(data []byte) string {
	h := sha256.Sum256(data)
	return hex.EncodeToString(h[:])
}

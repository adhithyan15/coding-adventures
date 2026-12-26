package policyfix

import (
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"
)

// The helper returns the real lists, and D27's invariant holds in them:
// /sys/fs/selinux is never ephemeral, only absent-ok.
func TestListsAreTheRealPolicyAndKeepSELinuxAbsentOnly(t *testing.T) {
	e, a := Lists()
	var eph, absent []string
	if err := json.Unmarshal([]byte(e), &eph); err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal([]byte(a), &absent); err != nil {
		t.Fatal(err)
	}
	has := func(l []string, s string) bool {
		for _, x := range l {
			if x == s {
				return true
			}
		}
		return false
	}
	if !has(eph, "/proc/filesystems") || !has(absent, "/selinux") || !has(absent, "/sys/fs/selinux") {
		t.Fatalf("D27 entries missing: %s %s", e, a)
	}
	for _, x := range eph {
		if strings.Contains(x, "selinux") {
			t.Fatalf("%q must never be ephemeral", x)
		}
	}
}

// --- Failures are problems, and outside text stays out of them ------------

// realPolicyDir is where Lists reads the policy, for tests that copy part of
// it into a scratch directory.
func realPolicyDir(t *testing.T) string {
	t.Helper()
	_, here, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("cannot locate this test file")
	}
	return filepath.Join(append([]string{filepath.Dir(here)}, policyDirFromHere...)...)
}

// Each step of load fails with its own Problem. The cause (an os or parser
// error) is reachable through errors.Is and errors.As, the path is a field,
// and neither the path nor the cause's text is in Error().
func TestLoadFailuresAreProblemsWithoutOutsideText(t *testing.T) {
	policyDir := realPolicyDir(t)
	toolchains, err := os.ReadFile(filepath.Join(policyDir, toolchainsFile))
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name       string
		toolchains []byte // nil: leave the file out
		hostRoots  []byte
		want       Problem
		wantFile   string
		notExist   bool
	}{
		{"no toolchains", nil, nil, ProblemToolchainsUnreadable, toolchainsFile, true},
		{"bad toolchains", []byte("{"), nil, ProblemToolchainsInvalid, toolchainsFile, false},
		{"no host roots", toolchains, nil, ProblemHostRootsUnreadable, hostRootsFile, true},
		{"bad host roots", toolchains, []byte(`{"secret-marker": 1}`), ProblemHostRootsInvalid, hostRootsFile, false},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			dir := t.TempDir()
			for name, data := range map[string][]byte{toolchainsFile: c.toolchains, hostRootsFile: c.hostRoots} {
				if data != nil {
					if err := os.WriteFile(filepath.Join(dir, name), data, 0o600); err != nil {
						t.Fatal(err)
					}
				}
			}
			e, a, err := load(dir)
			if e != "" || a != "" || !errors.Is(err, c.want) {
				t.Fatalf("load = %q, %q, %v; want %v", e, a, err, c.want)
			}
			if errors.Is(err, fs.ErrNotExist) != c.notExist {
				t.Errorf("errors.Is(fs.ErrNotExist) = %v, want %v", !c.notExist, c.notExist)
			}
			var pe *Error
			if !errors.As(err, &pe) || pe.Err == nil || len(pe.Fields) != 1 ||
				pe.Fields[0].Key != keyPath || pe.Fields[0].Value != filepath.Join(dir, c.wantFile) {
				t.Fatalf("error = %+v", pe)
			}
			if err.Error() != English().Problem(c.want) {
				t.Errorf("Error() = %q, want the catalog sentence", err)
			}
			for _, leak := range []string{dir, pe.Err.Error(), "secret-marker"} {
				if strings.Contains(err.Error(), leak) {
					t.Errorf("Error() leaks %q", leak)
				}
			}
		})
	}
}

// mustLoad panics with the *Error itself, so a test that recovers can branch
// on the problem and still reach the cause.
func TestMustLoadPanicsWithTheProblem(t *testing.T) {
	defer func() {
		err, ok := recover().(error)
		if !ok || !errors.Is(err, ProblemToolchainsUnreadable) || !errors.Is(err, fs.ErrNotExist) {
			t.Fatalf("recovered %v", err)
		}
	}()
	mustLoad(t.TempDir())
	t.Fatal("mustLoad did not panic")
}

func TestCatalogAndCodes(t *testing.T) {
	if !diagnostics.MessagesComplete(English(), problemEnd) {
		t.Fatal("English catalog has a gap")
	}
	if !diagnostics.CodesValid(problemCodes[:], problemEnd) {
		t.Fatalf("codes = %q", problemCodes)
	}
	if ProblemHostRootsInvalid.String() != "host-roots-invalid" || Problem(200).String() != diagnostics.UnknownCode {
		t.Error("String")
	}
	if !strings.HasPrefix(ProblemNoSourceTree.Error(), "policyfix: ") {
		t.Errorf("Error = %q", ProblemNoSourceTree.Error())
	}
	fr := English()
	fr.Problems[ProblemHostRootsInvalid] = "le fichier host-roots.json n'est pas valide"
	if English().Problems[ProblemHostRootsInvalid] == fr.Problems[ProblemHostRootsInvalid] {
		t.Error("English() shares storage with its copies")
	}
}

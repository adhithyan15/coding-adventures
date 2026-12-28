// Package policyfix is test support: it hands out the `ephemeral` and
// `absent-ok` lists of the REAL code/kiln/legacy/host-roots.json, so every
// fixture repository that needs a host-roots.json of its own (with its own
// `roots`) carries exactly the committed policy for those two lists and cannot
// drift from it (KILN04 D27).
//
// Why it matters: ubuntu-26.04's libselinux-linked tools read /proc/filesystems
// and statfs /sys/fs/selinux and /selinux at start-up.  A fixture with a short
// hand-written list would fail on that image although the real policy allows
// it; a fixture that was MORE permissive than the real policy would hide a
// regression.  Deriving the lists removes both errors.
//
// Only tests import this package (TestNoProductionPackageImportsPolicyfix
// enforces it), and Lists panics when it cannot find the source tree.
package policyfix

import (
	"encoding/json"
	"os"
	"path/filepath"
	"runtime"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/legacy"
)

// Lists returns the real policy's ephemeral and absent-ok lists as JSON array
// text, ready to splice into a host-roots.json.  The file is read with the
// production parser (strict ordering and shape rules included).  It panics on
// any problem: a test fixture cannot continue without the real policy.  The
// panic value is an *Error (see diagnostics.go): its Problem says which step
// failed, and the os or parser error that caused it is kept as its cause.
func Lists() (ephemeral, absentOK string) {
	_, here, _, ok := runtime.Caller(0)
	if !ok {
		panic(diagnostics.Fail(ProblemNoSourceTree))
	}
	dir := filepath.Join(append([]string{filepath.Dir(here)}, policyDirFromHere...)...)
	return mustLoad(dir)
}

// mustLoad is load, panicking with its error.  It is split out so a test can
// point it at a directory without the policy and see the panic.
func mustLoad(dir string) (ephemeral, absentOK string) {
	e, a, err := load(dir)
	if err != nil {
		panic(err)
	}
	return e, a
}

// load reads the policy in dir.  Each failure is a Problem naming the step,
// wrapping the cause, with the file's path as a field and never in the text.
func load(dir string) (ephemeral, absentOK string, err error) {
	tcPath := filepath.Join(dir, toolchainsFile)
	tcData, err := os.ReadFile(tcPath)
	if err != nil {
		return "", "", diagnostics.Wrap(ProblemToolchainsUnreadable, err, pathField(tcPath))
	}
	tc, err := legacy.ParseToolchains(tcData)
	if err != nil {
		return "", "", diagnostics.Wrap(ProblemToolchainsInvalid, err, pathField(tcPath))
	}
	hrPath := filepath.Join(dir, hostRootsFile)
	data, err := os.ReadFile(hrPath)
	if err != nil {
		return "", "", diagnostics.Wrap(ProblemHostRootsUnreadable, err, pathField(hrPath))
	}
	hr, err := legacy.ParseHostRoots(data, tc)
	if err != nil {
		return "", "", diagnostics.Wrap(ProblemHostRootsInvalid, err, pathField(hrPath))
	}
	e, _ := json.Marshal(hr.Ephemeral)
	a, _ := json.Marshal(hr.AbsentOK)
	return string(e), string(a), nil
}

func pathField(path string) diagnostics.Field {
	return diagnostics.Field{Key: keyPath, Value: path}
}

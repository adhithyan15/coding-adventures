package npm

import (
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// sabotaged is a report of the two tests under never-pass.
func sabotaged(markers ...string) string {
	entry := func(n, name string) string {
		return "    not ok " + n + " - " + name + "\n      ---\n      failureType: 'testCodeFailure'\n" +
			"      error: '" + neverPassMessage + "'\n      ...\n"
	}
	out := "TAP version 13\n" + entry("1", "empty")
	if len(markers) > 0 {
		out += "    " + markers[0] + "\n"
	}
	out += entry("2", "single bytes")
	for _, m := range markers[min(1, len(markers)):] {
		out += "    " + m + "\n"
	}
	return out + "    1..2\nnot ok 1 - RoundTrip\n  ---\n  type: 'suite'\n  ...\n1..1\n"
}

const (
	first  = `# tf-never-pass: asserted "RoundTrip > empty"`
	second = `# tf-never-pass: asserted "RoundTrip > single bytes"`
)

func neverPass(out string) kp.Verdict {
	v := kp.Verdict{Passed: true}
	judgeNeverPass(&v, out, names)
	return v
}

func TestNeverPass(t *testing.T) {
	good := sabotaged(first, second)
	if v := neverPass(good); !v.Passed {
		t.Fatal(v.Failures)
	}
	change := func(old, new string) string { return strings.Replace(good, old, new, 1) }
	for name, c := range map[string]struct{ code, out string }{
		"a test that passes":   {"passed-under-never-pass", change("not ok 1 - empty", "ok 1 - empty")},
		"no marker":            {"no-asserted-marker", sabotaged(first)},
		"no assertion":         {"no-assertion", sabotaged(first, `# tf-never-pass: no-assertion "RoundTrip > single bytes"`)},
		"unreadable marker":    {"bad-marker", sabotaged(first, `# tf-never-pass: asserted single`)},
		"unknown kind":         {"bad-marker", sabotaged(first, `# tf-never-pass: maybe "x"`)},
		"duplicate marker":     {"bad-marker", sabotaged(first, second+"\n"+first)},
		"two asserted markers": {"bad-marker", sabotaged(first, second+"\n"+second)},
		"asserted and no-assertion": {"bad-marker",
			sabotaged(first, second+"\n"+`# tf-never-pass: no-assertion "RoundTrip > single bytes"`)},
		"a marker for another name": {"unexpected-marker", sabotaged(first, second+"\n"+`# tf-never-pass: asserted "x"`)},
		"skipped":                   {"skipped-or-todo", change("- empty", "- empty # SKIP")},
		"todo":                      {"skipped-or-todo", change("- empty", "- empty # TODO")},
		"a failed hook":             {"never-reached", change("'testCodeFailure'", "'hookFailed'")},
		"cancelled":                 {"never-reached", change("'testCodeFailure'", "'cancelledByParent'")},
		"another failure":           {"failed-for-another-reason", change("'"+neverPassMessage+"'", "'boom'")},
		"a test that vanished":      {"test-missing", "TAP version 13\n1..0\n"},
		"unparseable":               {"unparseable-output", "nothing"},
	} {
		t.Run(name, func(t *testing.T) { refused(t, neverPass(c.out), c.code) })
	}
	escaped := `# tf-never-pass: asserted "a \\"q\\" \# \\u2028"`
	v := neverPass("TAP version 13\n" + escaped + "\n" + escaped + "\n1..0\n")
	refused(t, v, "bad-marker")
}

// Until the run is wired, a declaration that asks for it must fail.
func TestSabotageRuleIsRefusedUntilJudged(t *testing.T) {
	d := append(declared(), kp.Declared{Name: "sabotage", Rule: "ts-never-pass", Uses: []string{"install"}})
	if _, err := New().Expand(kp.Declaration{Actions: d, Files: roles()}, newHost()); err == nil || !strings.Contains(err.Error(), "unknown rule") {
		t.Fatal(err)
	}
}

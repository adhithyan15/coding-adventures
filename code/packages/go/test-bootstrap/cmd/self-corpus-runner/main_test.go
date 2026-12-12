package main

import (
	"bytes"
	"strings"
	"testing"
)

func TestSelfCorpusRunnerNormalAndSabotage(t *testing.T) {
	var stdout, stderr bytes.Buffer
	if code := run(nil, &stdout, &stderr); code != 0 {
		t.Fatalf("normal run exited %d (stderr=%s)\n%s", code, stderr.String(), stdout.String())
	}
	out := stdout.String()
	if !strings.Contains(out, "TAP version 14\n# tf-lane: go\n# tf-seed: 0\n1..85\n") {
		t.Fatalf("unexpected TAP header/plan:\n%s", out)
	}
	if strings.Contains(out, "\nnot ok ") {
		t.Fatalf("normal run reported failure:\n%s", out)
	}

	stdout.Reset()
	stderr.Reset()
	if code := run([]string{"--sabotage", "always-pass"}, &stdout, &stderr); code != 1 {
		t.Fatalf("sabotage run exited %d, want 1", code)
	}
	sabOut := stdout.String()
	if !strings.Contains(sabOut, "\nnot ok ") {
		t.Fatalf("sabotage run did not emit not ok:\n%s", sabOut)
	}
	if strings.Contains(sabOut, "Bail out!") {
		t.Fatalf("sabotage run must not bail out:\n%s", sabOut)
	}

	stdout.Reset()
	stderr.Reset()
	if code := run([]string{"--bad-flag"}, &stdout, &stderr); code != 2 {
		t.Fatalf("bad arg exited %d, want 2", code)
	}
	if stdout.Len() != 0 {
		t.Fatalf("bad arg wrote to stdout: %q", stdout.String())
	}
}

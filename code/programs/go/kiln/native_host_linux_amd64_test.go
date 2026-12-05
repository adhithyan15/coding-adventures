//go:build linux && amd64

package main

import (
	"bytes"
	"testing"
)

func TestNativeBuildClosedHostSet(t *testing.T) {
	for _, tc := range []struct {
		os, arch string
		want     bool
	}{{"linux", "amd64", true}, {"android", "amd64", false}, {"linux", "arm64", false}, {"darwin", "amd64", false}, {"windows", "amd64", false}, {"", "", false}} {
		if got := nativeBuildHostSupported(tc.os, tc.arch); got != tc.want {
			t.Fatalf("host %s/%s: %v", tc.os, tc.arch, got)
		}
	}
}

func TestNativeBuildUnsupportedHostBeforeArguments(t *testing.T) {
	previous := nativeBuildPlatformOK
	nativeBuildPlatformOK = func() bool { return false }
	defer func() { nativeBuildPlatformOK = previous }()
	var out, errs bytes.Buffer
	if code := runNativeBuild([]string{"--not-a-real-flag"}, &out, &errs); code != 1 || out.Len() != 0 || errs.String() != "kiln: SANDBOX\n" {
		t.Fatalf("unsupported host reached flags/admission: code%d stdout%q stderr%q", code, out.String(), errs.String())
	}
}

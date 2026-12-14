package main

import (
	"os/exec"
	"runtime"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func TestBlogResponsiveAuditFixtureSelectsBlogOnly(t *testing.T) {
	rootBytes, err := exec.Command("git", "rev-parse", "--show-toplevel").Output()
	if err != nil {
		t.Fatalf("find repository root: %v", err)
	}
	root := strings.TrimSpace(string(rootBytes))
	packages, err := discovery.DiscoverPackages(root)
	if err != nil {
		t.Fatalf("discover packages: %v", err)
	}
	fixture := "code/sites/blog/fixtures/responsive/dark-only-overflow/site/index.html"
	selected, err := changedPackageRootsForPlatform([]string{fixture}, packages, root, runtime.GOOS)
	if err != nil {
		t.Fatalf("select package for Blog responsive fixture: %v", err)
	}
	if len(selected) != 1 || !selected["unknown/blog"] {
		t.Fatalf("responsive fixture selected %v; want only unknown/blog", selected)
	}
}

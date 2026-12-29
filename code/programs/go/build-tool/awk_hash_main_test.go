package main

import (
	"path/filepath"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

// Every package discovered in this repository can be hashed, so no change can
// stop a real build at HASH_PACKAGE_FAILED. -emit-plan does not hash, so it
// cannot show this.
func TestEveryRepositoryPackageHashes(t *testing.T) {
	root, err := filepath.Abs("../../../..")
	if err != nil {
		t.Fatal(err)
	}
	packages, err := discovery.DiscoverPackagesAllPlatforms(filepath.Join(root, "code"))
	if err != nil {
		t.Fatal(err)
	}
	for _, pkg := range packages {
		if _, err := hasher.HashPackage(pkg); err != nil {
			t.Errorf("%s: %v", pkg.Name, err)
		}
	}
	for language, toolchain := range map[string]string{"awk": "rust", "rust": "rust"} {
		if got := toolchainForPackageLanguage(language); got != toolchain {
			t.Errorf("toolchain for %s = %s", language, got)
		}
	}
}

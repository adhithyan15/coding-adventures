//go:build windows

package typeexports

import (
	"os"
	"path/filepath"
	"testing"
)

func TestWindowsPrivateParentReadsInheritedACL(t *testing.T) {
	parent, err := os.MkdirTemp("", "go-type-export-parent-")
	if err != nil {
		t.Fatal(err)
	}
	defer os.RemoveAll(parent)
	if !windowsPrivateParent(filepath.Clean(parent)) {
		t.Fatal("fresh per-user temporary directory ACL was not accepted")
	}
}

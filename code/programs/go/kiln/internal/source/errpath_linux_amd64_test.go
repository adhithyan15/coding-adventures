//go:build linux && amd64

package source

import (
	"io/fs"
	"os"
	"testing"
)

// Inventory.Close: the held root is named by the caller's dir (#22449).
func TestInventoryCloseErrorQuotesTheDirectory(t *testing.T) {
	t.Chdir(t.TempDir())
	if err := os.Mkdir(hostileName, 0o700); err != nil {
		t.Fatal(err)
	}
	i, err := OpenInventory(hostileName)
	if err != nil {
		t.Fatal(err)
	}
	if err := i.Close(); err != nil {
		t.Fatal(err)
	}
	f, err := os.Open(hostileName)
	if err != nil {
		t.Fatal(err)
	}
	f.Close()
	checkQuoted(t, i.Close(), fs.ErrClosed, f.Close())
}

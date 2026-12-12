//go:build !linux

package storageleveldbretaineddirectory

import (
	"errors"
	"os"
	"testing"
)

func TestUnsupportedCallsFailClosed(t *testing.T) {
	if directory, err := Open(nil); directory != nil || err != ErrNilRoot {
		t.Fatalf("Open(nil)=(%v,%v)", directory, err)
	}
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if directory != nil || err != ErrUnsupported {
		t.Fatalf("Open(root)=(%v,%v)", directory, err)
	}
	if file, err := (*Directory)(nil).CreateExclusive("x", 0o600); file != nil || !errors.Is(err, ErrUnsupported) {
		t.Fatalf("CreateExclusive=(%v,%v)", file, err)
	}
	if file, err := (*Directory)(nil).OpenRegular("x", ReadWrite); file != nil || !errors.Is(err, ErrUnsupported) {
		t.Fatalf("OpenRegular=(%v,%v)", file, err)
	}
	if err := (*Directory)(nil).UnlinkRegular("x"); !errors.Is(err, ErrUnsupported) {
		t.Fatalf("UnlinkRegular=(%v)", err)
	}
	if err := (*Directory)(nil).UnlinkRegular("bad/name"); err != ErrInvalidBasename {
		t.Fatalf("invalid UnlinkRegular=(%v), want invalid basename", err)
	}
	if err := (*Directory)(nil).Sync(); !errors.Is(err, ErrUnsupported) {
		t.Fatalf("Sync=%v", err)
	}
	listing, err := root.Open(".")
	if err != nil {
		t.Fatal(err)
	}
	entries, err := listing.ReadDir(-1)
	if closeErr := listing.Close(); err == nil {
		err = closeErr
	}
	if err != nil || len(entries) != 0 {
		t.Fatalf("unsupported filesystem effects: entries=%v err=%v", entries, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

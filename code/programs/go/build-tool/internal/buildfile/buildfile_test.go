package buildfile

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestReadRefusesWhatItShouldNotRead(t *testing.T) {
	root := t.TempDir()
	if err := os.WriteFile(filepath.Join(root, "BUILD"), []byte("0123456789"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(root, "dir"), 0o755); err != nil {
		t.Fatal(err)
	}
	data, err := ReadPath(root, filepath.Join(root, "BUILD"))
	if err != nil || string(data) != "0123456789" {
		t.Fatalf("got %q, %v", data, err)
	}
	for _, c := range []struct{ root, name, want string }{
		{root, "../BUILD", "inside the repository"},
		{root, "/etc/hosts", "inside the repository"},
		{root, "dir", "not a regular file"},
		{root, "BUILD", "larger than 9 bytes"},
		{root, "absent", "no such file"},
		{filepath.Join(root, "absent"), "BUILD", "absent"},
	} {
		if _, err := Read(c.root, c.name, 9); err == nil || !strings.Contains(err.Error(), c.want) {
			t.Errorf("Read(%q): got %v, want %q", c.name, err, c.want)
		}
	}
	if _, err := ReadPath("relative", filepath.Join(root, "BUILD")); err == nil {
		t.Error("a path that cannot be made relative to the root was read")
	}
}

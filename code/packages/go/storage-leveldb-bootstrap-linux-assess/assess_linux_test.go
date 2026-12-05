//go:build linux

package storageleveldbbootstraplinuxassess

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"testing"

	storageleveldbbootstrapassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	"golang.org/x/sys/unix"
)

func TestAssessRootCreatesOnlyLockAndReportsEmpty(t *testing.T) {
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	got, err := AssessRoot(root, 64, 1024)
	if err != nil || got.Projection != storageleveldbbootstrapassess.ProjectionEmpty {
		t.Fatalf("AssessRoot=(%+v,%v)", got, err)
	}
	entries, err := os.ReadDir(path)
	if err != nil || len(entries) != 1 || entries[0].Name() != "LOCK" {
		t.Fatalf("assessment namespace effects=%v err=%v", entries, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestAssessRootReadsCanonicalPrefixWithoutChangingData(t *testing.T) {
	plan, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	path := t.TempDir()
	want := bytes.Clone(plan.Manifest[:7])
	if err := os.WriteFile(filepath.Join(path, plan.ManifestName), want, 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	got, err := AssessRoot(root, 64, 1024)
	if err != nil || got.Projection != storageleveldbbootstrapassess.ProjectionManifestBytesPrefix {
		t.Fatalf("AssessRoot=(%+v,%v)", got, err)
	}
	data, err := os.ReadFile(filepath.Join(path, plan.ManifestName))
	if err != nil || !bytes.Equal(data, want) {
		t.Fatalf("manifest changed=%t err=%v", !bytes.Equal(data, want), err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestAssessRootReadsCanonicalMaterializedStages(t *testing.T) {
	plan, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name       string
		files      map[string][]byte
		projection storageleveldbbootstrapassess.Projection
	}{
		{name: "manifest complete", files: map[string][]byte{plan.ManifestName: plan.Manifest}, projection: storageleveldbbootstrapassess.ProjectionManifestComplete},
		{name: "manifest and empty wal", files: map[string][]byte{plan.ManifestName: plan.Manifest, plan.WALName: nil}, projection: storageleveldbbootstrapassess.ProjectionManifestAndEmptyWAL},
		{name: "current temp prefix", files: map[string][]byte{plan.ManifestName: plan.Manifest, plan.WALName: nil, "000001.dbtmp": plan.Current[:5]}, projection: storageleveldbbootstrapassess.ProjectionCurrentTempPrefix},
		{name: "current published", files: map[string][]byte{plan.ManifestName: plan.Manifest, plan.WALName: nil, plan.CurrentName: plan.Current}, projection: storageleveldbbootstrapassess.ProjectionCurrentPublished},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			path := t.TempDir()
			for name, data := range test.files {
				if err := os.WriteFile(filepath.Join(path, name), data, 0600); err != nil {
					t.Fatal(err)
				}
			}
			root, err := os.OpenRoot(path)
			if err != nil {
				t.Fatal(err)
			}
			got, err := AssessRoot(root, 64, 1024)
			if err != nil || got.Projection != test.projection {
				t.Fatalf("AssessRoot=(%+v,%v), want %s", got, err, test.projection)
			}
			for name, want := range test.files {
				actual, err := os.ReadFile(filepath.Join(path, name))
				if err != nil || !bytes.Equal(actual, want) {
					t.Fatalf("%s changed=%t err=%v", name, !bytes.Equal(actual, want), err)
				}
			}
			if err := root.Close(); err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestAssessRootUsesHeldDirectoryAfterRename(t *testing.T) {
	parent := t.TempDir()
	oldPath := filepath.Join(parent, "old")
	movedPath := filepath.Join(parent, "moved")
	if err := os.Mkdir(oldPath, 0700); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(oldPath)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(oldPath, movedPath); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(oldPath, 0700); err != nil {
		t.Fatal(err)
	}
	orphan := []byte("replacement directory must not be read")
	if err := os.WriteFile(filepath.Join(oldPath, "000007.log"), orphan, 0600); err != nil {
		t.Fatal(err)
	}
	got, err := AssessRoot(root, 64, 1024)
	if err != nil || got.Projection != storageleveldbbootstrapassess.ProjectionEmpty {
		t.Fatalf("AssessRoot on held original=(%+v,%v)", got, err)
	}
	if _, err := os.Stat(filepath.Join(movedPath, "LOCK")); err != nil {
		t.Fatalf("held original did not receive LOCK: %v", err)
	}
	if data, err := os.ReadFile(filepath.Join(oldPath, "000007.log")); err != nil || !bytes.Equal(data, orphan) {
		t.Fatalf("replacement directory changed: data=%q err=%v", data, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestAssessRootContentionPrecedesNamespaceReads(t *testing.T) {
	path := t.TempDir()
	ownerRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	owner, err := storageleveldbdirectorylock.Acquire(ownerRoot)
	if err != nil {
		t.Fatal(err)
	}
	contenderRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	got, err := AssessRoot(contenderRoot, -1, 1024)
	if !errors.Is(err, storageleveldbdirectorylock.ErrBusy) || got != (Assessment{}) {
		t.Fatalf("contended invalid-limit assessment=(%+v,%v)", got, err)
	}
	if err := contenderRoot.Close(); err != nil {
		t.Fatal(err)
	}
	if err := owner.Close(); err != nil {
		t.Fatal(err)
	}
	if err := ownerRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestAssessRootPreservesPlanErrorAndReleasesLease(t *testing.T) {
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	_, wantErr := storageleveldbbootstrapplan.Compose(-1, 1024)
	got, err := AssessRoot(root, -1, 1024)
	if err != wantErr || got != (Assessment{}) {
		t.Fatalf("invalid plan assessment=(%+v,%v), want exact %v", got, err, wantErr)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatalf("plan refusal leaked lease: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestAssessRootRejectsForeignAndNonregularReservedEntries(t *testing.T) {
	t.Run("foreign orphan bytes are unchanged", func(t *testing.T) {
		path := t.TempDir()
		orphan := []byte("preserve")
		if err := os.WriteFile(filepath.Join(path, "000007.log"), orphan, 0600); err != nil {
			t.Fatal(err)
		}
		root, err := os.OpenRoot(path)
		if err != nil {
			t.Fatal(err)
		}
		got, err := AssessRoot(root, 64, 1024)
		if err != nil || got.Projection != storageleveldbbootstrapassess.ProjectionUnrecognized {
			t.Fatalf("AssessRoot=(%+v,%v)", got, err)
		}
		data, err := os.ReadFile(filepath.Join(path, "000007.log"))
		if err != nil || !bytes.Equal(data, orphan) {
			t.Fatalf("orphan changed: %q %v", data, err)
		}
		if err := root.Close(); err != nil {
			t.Fatal(err)
		}
	})
	for _, kind := range []string{"symlink", "directory", "fifo"} {
		t.Run(kind, func(t *testing.T) {
			path := t.TempDir()
			name := "MANIFEST-000001"
			switch kind {
			case "symlink":
				outside := filepath.Join(t.TempDir(), "target")
				if err := os.WriteFile(outside, []byte("outside"), 0600); err != nil {
					t.Fatal(err)
				}
				if err := os.Symlink(outside, filepath.Join(path, name)); err != nil {
					t.Fatal(err)
				}
			case "directory":
				if err := os.Mkdir(filepath.Join(path, name), 0700); err != nil {
					t.Fatal(err)
				}
			case "fifo":
				if err := unix.Mkfifo(filepath.Join(path, name), 0600); err != nil {
					t.Fatal(err)
				}
			}
			root, err := os.OpenRoot(path)
			if err != nil {
				t.Fatal(err)
			}
			got, err := AssessRoot(root, 64, 1024)
			if err != nil || got.Projection != storageleveldbbootstrapassess.ProjectionUnrecognized {
				t.Fatalf("AssessRoot=(%+v,%v)", got, err)
			}
			if err := root.Close(); err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestAssessRootCapsFileReadAndRejectsOversizedBytes(t *testing.T) {
	path := t.TempDir()
	large := bytes.Repeat([]byte{'x'}, 1<<20)
	name := "MANIFEST-000001"
	if err := os.WriteFile(filepath.Join(path, name), large, 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	got, err := AssessRoot(root, 64, 1024)
	if err != nil || got.Projection != storageleveldbbootstrapassess.ProjectionUnrecognized {
		t.Fatalf("AssessRoot=(%+v,%v)", got, err)
	}
	info, err := os.Stat(filepath.Join(path, name))
	if err != nil || info.Size() != int64(len(large)) {
		t.Fatalf("oversized file changed: info=%v err=%v", info, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestVerifyIdentityDistinguishesChangedObject(t *testing.T) {
	before := unix.Stat_t{Dev: 7, Ino: 11}
	after := before
	if err := verifyIdentity(before, after); err != nil {
		t.Fatalf("same identity error=%v", err)
	}
	after.Ino++
	if err := verifyIdentity(before, after); err != ErrEntryChanged {
		t.Fatalf("changed identity error=%v, want ErrEntryChanged", err)
	}
}

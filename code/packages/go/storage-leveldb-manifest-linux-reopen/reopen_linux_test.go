//go:build linux

package storageleveldbmanifestlinuxreopen

import (
	"bytes"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"syscall"
	"testing"

	storageleveldbcurrentpointer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogtailrepair "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-tail-repair"
	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversioneditentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
)

func TestOpenUsesRetainedDirectoryIdentityAndReturnsCallerOwnedFile(t *testing.T) {
	parent := t.TempDir()
	original := filepath.Join(parent, "original")
	moved := filepath.Join(parent, "moved")
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	image := manifestImage(t, completeEdit("cmp"))
	pointerBytes, err := storageleveldbcurrentpointer.Encode(1)
	if err != nil {
		t.Fatal(err)
	}
	pointer, err := storageleveldbcurrentpointer.Decode(pointerBytes)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(original, "CURRENT"), pointerBytes, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(original, pointer.Name), image, 0o600); err != nil {
		t.Fatal(err)
	}
	borrowed, err := os.OpenRoot(original)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(borrowed)
	if err != nil {
		t.Fatal(err)
	}
	if err := borrowed.Close(); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(original, moved); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}

	opened, receipt, err := Open(directory, "cmp", standardLimits())
	if err != nil {
		t.Fatal(err)
	}
	if opened.Pointer != pointer || opened.File == nil || opened.Snapshot.Counters != (storageleveldbversionscalars.Counters{NextFileNumber: 100, LogNumber: 4, LastSequence: 77}) {
		t.Fatalf("opened=%#v", opened)
	}
	if receipt != (storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageReady, AppendEnd: int64(len(image))}) {
		t.Fatalf("receipt=%+v", receipt)
	}
	if current, err := os.ReadFile(filepath.Join(moved, "CURRENT")); err != nil || !bytes.Equal(current, pointerBytes) {
		t.Fatalf("CURRENT changed=%v err=%v", !bytes.Equal(current, pointerBytes), err)
	}
	if info, err := opened.File.Stat(); err != nil || !info.Mode().IsRegular() || info.Size() != int64(len(image)) {
		t.Fatalf("returned file stat=(%v,%v)", info, err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := opened.File.Stat(); err != nil {
		t.Fatalf("returned descriptor did not remain caller-owned after directory close: %v", err)
	}
	if err := opened.File.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(original, "CURRENT")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("replacement directory received CURRENT: %v", err)
	}
}

func TestOpenRepairsTornSelectedManifestOnly(t *testing.T) {
	directory, path, pointer := newRealDirectory(t, manifestImage(t, completeEdit("cmp")))
	valid, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	torn, err := storageleveldblogfragment.Encode(int64(len(valid)), storageleveldblogfragment.First, []byte("incomplete"))
	if err != nil {
		t.Fatal(err)
	}
	image := append(bytes.Clone(valid), torn...)
	if err := os.WriteFile(path, image, 0o600); err != nil {
		t.Fatal(err)
	}
	opened, receipt, err := Open(directory, "cmp", standardLimits())
	if err != nil {
		t.Fatal(err)
	}
	if opened.Pointer != pointer || receipt != (storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageReady, AppendEnd: int64(len(valid)), Truncated: true}) {
		t.Fatalf("opened pointer=%#v receipt=%+v", opened.Pointer, receipt)
	}
	if info, err := opened.File.Stat(); err != nil || info.Size() != int64(len(valid)) {
		t.Fatalf("repaired manifest stat=(%v,%v), size=%d", info, err, len(valid))
	}
	if err := opened.File.Close(); err != nil {
		t.Fatal(err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenRefusesSemanticFailureWithoutWritingOrReturningFile(t *testing.T) {
	image := manifestImage(t, completeEdit("cmp"))
	directory, path, _ := newRealDirectory(t, image)
	opened, receipt, err := Open(directory, "wrong-comparator", standardLimits())
	if err != storageleveldbversionscalars.ErrComparatorMismatch || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
		t.Fatalf("Open refusal=(%#v,%+v,%v)", opened, receipt, err)
	}
	got, err := os.ReadFile(path)
	if err != nil || !bytes.Equal(got, image) {
		t.Fatalf("refused manifest changed=%v err=%v", !bytes.Equal(got, image), err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenMalformedCurrentDoesNotOpenOrWriteManifest(t *testing.T) {
	image := manifestImage(t, completeEdit("cmp"))
	directory, path, _ := newRealDirectory(t, image)
	currentPath := filepath.Join(filepath.Dir(path), "CURRENT")
	if err := os.WriteFile(currentPath, []byte("not-a-pointer\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	opened, receipt, err := Open(directory, "cmp", standardLimits())
	if err == nil || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
		t.Fatalf("malformed CURRENT=(%#v,%+v,%v)", opened, receipt, err)
	}
	got, err := os.ReadFile(path)
	if err != nil || !bytes.Equal(got, image) {
		t.Fatalf("manifest changed=%v err=%v", !bytes.Equal(got, image), err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenMissingManifestReturnsRawNotExistAndNoReceiptProgress(t *testing.T) {
	parent := t.TempDir()
	root, err := os.OpenRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	if err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	pointer, err := storageleveldbcurrentpointer.Encode(9)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(parent, "CURRENT"), pointer, 0o600); err != nil {
		t.Fatal(err)
	}
	opened, receipt, err := Open(directory, "cmp", standardLimits())
	if !errors.Is(err, fs.ErrNotExist) || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
		t.Fatalf("missing manifest=(%#v,%+v,%v)", opened, receipt, err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenMissingCurrentReturnsRawNotExist(t *testing.T) {
	parent := t.TempDir()
	root, err := os.OpenRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	if err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	opened, receipt, err := Open(directory, "cmp", standardLimits())
	if !errors.Is(err, fs.ErrNotExist) || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
		t.Fatalf("missing CURRENT=(%#v,%+v,%v)", opened, receipt, err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenRefusesCurrentSymlinkWithoutFollowingIt(t *testing.T) {
	base := t.TempDir()
	pointer, err := storageleveldbcurrentpointer.Encode(1)
	if err != nil {
		t.Fatal(err)
	}
	actual := filepath.Join(base, "current-data")
	if err := os.WriteFile(actual, pointer, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(actual, filepath.Join(base, "CURRENT")); err != nil {
		t.Fatal(err)
	}
	manifest := manifestImage(t, completeEdit("cmp"))
	if err := os.WriteFile(filepath.Join(base, "MANIFEST-1"), manifest, 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	if err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	opened, receipt, err := Open(directory, "cmp", standardLimits())
	if !errors.Is(err, syscall.ELOOP) || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
		t.Fatalf("symlink CURRENT=(%#v,%+v,%v)", opened, receipt, err)
	}
	got, err := os.ReadFile(filepath.Join(base, "MANIFEST-1"))
	if err != nil || !bytes.Equal(got, manifest) {
		t.Fatalf("manifest changed=%v err=%v", !bytes.Equal(got, manifest), err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenClosesCorruptSelectedManifestOnFailure(t *testing.T) {
	corrupt := rawFrame(t, 0, []byte{0x7f})
	directory, path, _ := newRealDirectory(t, corrupt)
	opened, receipt, err := Open(directory, "cmp", standardLimits())
	if err != storageleveldbversioneditentry.ErrUnknownTag || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
		t.Fatalf("corrupt manifest=(%#v,%+v,%v)", opened, receipt, err)
	}
	assertNoOpenDescriptorFor(t, path)
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func FuzzOpenCurrentAdmission(f *testing.F) {
	for _, current := range [][]byte{[]byte("MANIFEST-000001\n"), nil, []byte("MANIFEST-000009\n"), []byte("not-current\n")} {
		f.Add(current)
	}
	f.Fuzz(func(t *testing.T, currentBytes []byte) {
		if len(currentBytes) > storageleveldbcurrentpointer.MaxPointerBytes {
			t.Skip()
		}
		base := t.TempDir()
		pointerBytes, err := storageleveldbcurrentpointer.Encode(1)
		if err != nil {
			t.Fatal(err)
		}
		pointer, err := storageleveldbcurrentpointer.Decode(pointerBytes)
		if err != nil {
			t.Fatal(err)
		}
		manifest := manifestImage(t, completeEdit("cmp"))
		if err := os.WriteFile(filepath.Join(base, "CURRENT"), currentBytes, 0o600); err != nil {
			t.Fatal(err)
		}
		manifestPath := filepath.Join(base, pointer.Name)
		if err := os.WriteFile(manifestPath, manifest, 0o600); err != nil {
			t.Fatal(err)
		}
		root, err := os.OpenRoot(base)
		if err != nil {
			t.Fatal(err)
		}
		directory, err := storageleveldbretaineddirectory.Open(root)
		if err != nil {
			t.Fatal(err)
		}
		_ = root.Close()

		opened, receipt, err := Open(directory, "cmp", standardLimits())
		if bytes.Equal(currentBytes, pointerBytes) {
			if err != nil || opened.Pointer != pointer || opened.File == nil || receipt.Stage != storageleveldblogtailrepair.StageReady {
				t.Fatalf("canonical CURRENT=(%#v,%+v,%v)", opened, receipt, err)
			}
			if err := opened.File.Close(); err != nil {
				t.Fatal(err)
			}
		} else if err == nil || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
			t.Fatalf("unadmitted CURRENT=(%#v,%+v,%v)", opened, receipt, err)
		}
		gotCurrent, err := os.ReadFile(filepath.Join(base, "CURRENT"))
		if err != nil || !bytes.Equal(gotCurrent, currentBytes) {
			t.Fatalf("CURRENT changed=%v err=%v", !bytes.Equal(gotCurrent, currentBytes), err)
		}
		gotManifest, err := os.ReadFile(manifestPath)
		if err != nil || !bytes.Equal(gotManifest, manifest) {
			t.Fatalf("manifest changed=%v err=%v", !bytes.Equal(gotManifest, manifest), err)
		}
		if err := directory.Close(); err != nil {
			t.Fatal(err)
		}
	})
}

func TestOpenRefusesSelectedSymlinkAndSpecialFileWithoutFollowing(t *testing.T) {
	valid := manifestImage(t, completeEdit("cmp"))
	for _, kind := range []string{"symlink", "directory"} {
		t.Run(kind, func(t *testing.T) {
			base := t.TempDir()
			pointerBytes, err := storageleveldbcurrentpointer.Encode(9)
			if err != nil {
				t.Fatal(err)
			}
			pointer, err := storageleveldbcurrentpointer.Decode(pointerBytes)
			if err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(base, "CURRENT"), pointerBytes, 0o600); err != nil {
				t.Fatal(err)
			}
			selected := filepath.Join(base, pointer.Name)
			var want error
			switch kind {
			case "symlink":
				target := filepath.Join(base, "target")
				if err := os.WriteFile(target, valid, 0o600); err != nil {
					t.Fatal(err)
				}
				if err := os.Symlink(target, selected); err != nil {
					t.Fatal(err)
				}
				want = syscall.ELOOP
			case "directory":
				if err := os.Mkdir(selected, 0o700); err != nil {
					t.Fatal(err)
				}
				want = syscall.EISDIR
			}
			root, err := os.OpenRoot(base)
			if err != nil {
				t.Fatal(err)
			}
			directory, err := storageleveldbretaineddirectory.Open(root)
			if err != nil {
				t.Fatal(err)
			}
			_ = root.Close()
			opened, receipt, err := Open(directory, "cmp", standardLimits())
			if !errors.Is(err, want) || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
				t.Fatalf("selected %s=(%#v,%+v,%v), want %v", kind, opened, receipt, err, want)
			}
			if kind == "symlink" {
				got, err := os.ReadFile(filepath.Join(base, "target"))
				if err != nil || !bytes.Equal(got, valid) {
					t.Fatalf("symlink target changed=%v err=%v", !bytes.Equal(got, valid), err)
				}
			}
			if err := directory.Close(); err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestOpenNilDirectoryPreservesLowerClosedError(t *testing.T) {
	opened, receipt, err := Open(nil, "cmp", standardLimits())
	if !errors.Is(err, fs.ErrClosed) || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
		t.Fatalf("nil directory=(%#v,%+v,%v)", opened, receipt, err)
	}
}

func newRealDirectory(t *testing.T, image []byte) (*storageleveldbretaineddirectory.Directory, string, storageleveldbcurrentpointer.Pointer) {
	t.Helper()
	base := t.TempDir()
	pointerBytes, err := storageleveldbcurrentpointer.Encode(1)
	if err != nil {
		t.Fatal(err)
	}
	pointer, err := storageleveldbcurrentpointer.Decode(pointerBytes)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(base, "CURRENT"), pointerBytes, 0o600); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(base, pointer.Name)
	if err := os.WriteFile(path, image, 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	return directory, path, pointer
}

func completeEdit(comparator string) storageleveldbversionedit.Edit {
	return storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte(comparator)},
		NextFileNumber: number(100),
		LogNumber:      number(4),
		LastSequence:   number(77),
	}
}

func number(value uint64) storageleveldbversionedit.OptionalNumber {
	return storageleveldbversionedit.OptionalNumber{Present: true, Value: value}
}

func manifestImage(t *testing.T, edits ...storageleveldbversionedit.Edit) []byte {
	t.Helper()
	var image []byte
	for _, edit := range edits {
		payload, err := storageleveldbversionedit.Encode(edit, 256, 4096)
		if err != nil {
			t.Fatal(err)
		}
		frame, err := storageleveldblogfragment.Encode(int64(len(image)), storageleveldblogfragment.Full, payload)
		if err != nil {
			t.Fatal(err)
		}
		image = append(image, frame...)
	}
	return image
}

func rawFrame(t *testing.T, offset int64, payload []byte) []byte {
	t.Helper()
	frame, err := storageleveldblogfragment.Encode(offset, storageleveldblogfragment.Full, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func assertNoOpenDescriptorFor(t *testing.T, path string) {
	t.Helper()
	wantInfo, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	want, ok := wantInfo.Sys().(*syscall.Stat_t)
	if !ok {
		t.Skip("file identity unavailable")
	}
	entries, err := os.ReadDir("/proc/self/fd")
	if err != nil {
		t.Skip("procfs descriptors unavailable")
	}
	for _, entry := range entries {
		info, err := os.Stat(filepath.Join("/proc/self/fd", entry.Name()))
		if err != nil {
			continue
		}
		got, ok := info.Sys().(*syscall.Stat_t)
		if ok && got.Dev == want.Dev && got.Ino == want.Ino {
			t.Fatalf("selected manifest descriptor remained open as fd %s", entry.Name())
		}
	}
}

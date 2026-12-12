package storagelsmrunstoreretaindirectory

import (
	"errors"
	"io/fs"
	"testing"

	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	storagelsmrunstore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-store"
)

func TestConstructorValidationWithoutFilesystemEffects(t *testing.T) {
	if _, err := New(nil, 1); !errors.Is(err, ErrNilDirectory) {
		t.Fatalf("New(nil, 1)=%v", err)
	}
	var directory storageleveldbretaineddirectory.Directory
	if _, err := New(&directory, 0); !errors.Is(err, ErrZeroNamespace) {
		t.Fatalf("New(zero token)=%v", err)
	}
	backend, err := New(&directory, 1)
	if err != nil || backend.namespace != 1 {
		t.Fatalf("New(valid token)=(%v, %v)", backend, err)
	}
}

func TestUnavailableRetainedDirectoryIsKnownNoEffect(t *testing.T) {
	var directory storageleveldbretaineddirectory.Directory
	backend, err := New(&directory, 1)
	if err != nil {
		t.Fatal(err)
	}
	file, outcome, err := backend.CreateExclusive(1)
	if file != nil || outcome != storagelsmrunstore.CreateNoEffect || err == nil {
		t.Fatalf("unavailable CreateExclusive() = (%v, %v, %v)", file, outcome, err)
	}
	if !errors.Is(err, fs.ErrClosed) && !errors.Is(err, storageleveldbretaineddirectory.ErrUnsupported) {
		t.Fatalf("unavailable lower error = %v, want closed or unsupported", err)
	}
}

func TestNilAndZeroValueBackendLifecycleRefusals(t *testing.T) {
	var nilBackend *Backend
	if file, outcome, err := nilBackend.CreateExclusive(1); file != nil || outcome != storagelsmrunstore.CreateNoEffect || err != ErrNilDirectory {
		t.Fatalf("nil CreateExclusive()=(%v,%v,%v)", file, outcome, err)
	}
	if file, size, err := nilBackend.Open(1); file != nil || size != 0 || err != ErrNilDirectory {
		t.Fatalf("nil Open()=(%v,%d,%v)", file, size, err)
	}
	if err := nilBackend.Remove(1); err != ErrNilDirectory {
		t.Fatalf("nil Remove()=%v", err)
	}

	var zero Backend
	if file, outcome, err := zero.CreateExclusive(1); file != nil || outcome != storagelsmrunstore.CreateNoEffect || err != ErrNilDirectory {
		t.Fatalf("zero CreateExclusive()=(%v,%v,%v)", file, outcome, err)
	}
	if file, size, err := zero.Open(1); file != nil || size != 0 || err != ErrNilDirectory {
		t.Fatalf("zero Open()=(%v,%d,%v)", file, size, err)
	}
	if err := zero.Remove(1); err != ErrNilDirectory {
		t.Fatalf("zero Remove()=%v", err)
	}
}

func FuzzGeneratedRunName(f *testing.F) {
	f.Add(uint64(1), uint64(1))
	f.Add(uint64(0xffff), uint64(0x123456789abcdef0))
	f.Add(^uint64(0), ^uint64(0))
	f.Fuzz(func(t *testing.T, namespace, id uint64) {
		if namespace == 0 || id == 0 {
			return
		}
		name := formatName(namespace, id)
		if len(name) != len(".lsmrun-")+16+1+16+len(".tmp") || name[0] != '.' || name[len(name)-4:] != ".tmp" {
			t.Fatalf("unexpected generated basename %q", name)
		}
		for index := range name {
			if name[index] == '/' || name[index] == '\\' || name[index] == 0 {
				t.Fatalf("generated path separator in %q", name)
			}
		}
		if name != formatName(namespace, id) {
			t.Fatalf("name changed for identical token and ID: %q", name)
		}
	})
}

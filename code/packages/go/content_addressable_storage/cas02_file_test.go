package content_addressable_storage

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"math"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"

	sha256pkg "github.com/adhithyan15/coding-adventures/code/packages/go/sha256"
)

// errNoFifo reports that the platform cannot create FIFOs for the test.
var errNoFifo = errors.New("no FIFO support")

func sha256Algorithm(t *testing.T) HashAlgorithm {
	t.Helper()
	alg, err := NewHashAlgorithm("sha256", 32, func(data []byte) []byte {
		sum := sha256pkg.Sum256(data)
		return sum[:]
	})
	if err != nil {
		t.Fatalf("NewHashAlgorithm: %v", err)
	}
	return alg
}

func fileFacade(t *testing.T, root string, maxBytes int) (*VerifiedCAS, *FileBackend) {
	t.Helper()
	backend, err := NewFileBackend(root, maxBytes)
	if err != nil {
		t.Fatalf("NewFileBackend: %v", err)
	}
	t.Cleanup(backend.Close)
	facade, err := NewVerifiedCAS(backend, sha256Algorithm(t))
	if err != nil {
		t.Fatalf("NewVerifiedCAS: %v", err)
	}
	return facade, backend
}

func TestFileRoundTrip(t *testing.T) {
	facade, _ := fileFacade(t, t.TempDir(), 1<<20)
	addr, err := facade.Put([]byte("file-backed bytes"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	got, err := facade.Get(addr)
	if err != nil {
		t.Fatalf("Get: %v", err)
	}
	if !bytes.Equal(got, []byte("file-backed bytes")) {
		t.Fatalf("round trip mismatch: %q", got)
	}
}

func TestFileLayoutMatchesSharedShape(t *testing.T) {
	root := t.TempDir()
	facade, _ := fileFacade(t, root, 1<<20)
	addr, err := facade.Put([]byte("layout"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	want := filepath.Join(root, "sha256", addr.Hex())
	if _, err := os.Stat(want); err != nil {
		t.Fatalf("shared layout missing at %s: %v", want, err)
	}
}

func TestFileDeduplicatesSameAddress(t *testing.T) {
	facade, _ := fileFacade(t, t.TempDir(), 1<<20)
	a, err := facade.Put([]byte("same"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	b, err := facade.Put([]byte("same"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	if !a.Equal(b) {
		t.Fatal("identical payloads gave different addresses")
	}
}

func TestFileMissingIsMissingObject(t *testing.T) {
	facade, _ := fileFacade(t, t.TempDir(), 1<<20)
	addr, _ := NewDigest("sha256", bytes.Repeat([]byte{0x07}, 32))
	if _, err := facade.Get(addr); err == nil {
		t.Fatal("missing read succeeded")
	} else {
		var missing *MissingObject
		if !errors.As(err, &missing) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

func TestFileCorruptExistingRefuses(t *testing.T) {
	root := t.TempDir()
	facade, _ := fileFacade(t, root, 1<<20)
	addr, err := facade.Put([]byte("genuine"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	if err := os.WriteFile(filepath.Join(root, "sha256", addr.Hex()), []byte("forged!"), 0o666); err != nil {
		t.Fatalf("poison: %v", err)
	}
	if _, err := facade.Get(addr); err == nil {
		t.Fatal("corrupt object accepted on get")
	} else {
		var corrupt *CorruptObject
		if !errors.As(err, &corrupt) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
	if _, err := facade.Put([]byte("genuine")); err == nil {
		t.Fatal("corrupt object accepted on put")
	} else {
		var corrupt *CorruptObject
		if !errors.As(err, &corrupt) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

func TestFileNoReplaceKeepsFirstBytes(t *testing.T) {
	root := t.TempDir()
	backend, err := NewFileBackend(root, 1<<20)
	if err != nil {
		t.Fatalf("NewFileBackend: %v", err)
	}
	t.Cleanup(backend.Close)
	addr, _ := NewDigest("sha256", bytes.Repeat([]byte{0x08}, 32))
	first, err := backend.PutIfAbsent(addr, []byte("first"))
	if err != nil {
		t.Fatalf("PutIfAbsent: %v", err)
	}
	second, err := backend.PutIfAbsent(addr, []byte("second"))
	if err != nil {
		t.Fatalf("PutIfAbsent: %v", err)
	}
	if !bytes.Equal(first, []byte("first")) || !bytes.Equal(second, []byte("first")) {
		t.Fatalf("overwrite happened: %q %q", first, second)
	}
}

func TestFileRootMustExistAsDirectory(t *testing.T) {
	if _, err := NewFileBackend(filepath.Join(t.TempDir(), "absent"), 1024); err == nil {
		t.Fatal("absent root accepted")
	}
	plain := filepath.Join(t.TempDir(), "file")
	if err := os.WriteFile(plain, []byte("x"), 0o666); err != nil {
		t.Fatalf("setup: %v", err)
	}
	if _, err := NewFileBackend(plain, 1024); err == nil {
		t.Fatal("file root accepted")
	}
	dir := t.TempDir()
	link := filepath.Join(t.TempDir(), "link")
	if err := os.Symlink(dir, link); err != nil {
		t.Fatalf("setup: %v", err)
	}
	if _, err := NewFileBackend(link, 1024); err == nil {
		t.Fatal("symlinked root accepted")
	}
}

func TestFileBoundMustBePositive(t *testing.T) {
	for _, max := range []int{0, -1} {
		if _, err := NewFileBackend(t.TempDir(), max); err == nil {
			t.Fatalf("max_bytes=%d accepted", max)
		} else {
			var backend *BackendError
			if !errors.As(err, &backend) {
				t.Fatalf("wrong error type: %T", err)
			}
		}
	}
}

func TestFilePutRefusesOversize(t *testing.T) {
	facade, _ := fileFacade(t, t.TempDir(), 4)
	if _, err := facade.Put([]byte("five!")); err == nil {
		t.Fatal("oversize put accepted")
	} else {
		var tooLarge *ObjectTooLarge
		if !errors.As(err, &tooLarge) {
			t.Fatalf("wrong error type: %T", err)
		}
		if tooLarge.Size != 5 || tooLarge.Max != 4 {
			t.Fatalf("witnessed size wrong: %+v", tooLarge)
		}
	}
}

func TestFileReadRefusesOversize(t *testing.T) {
	root := t.TempDir()
	planted, err := NewFileBackend(root, 1<<20)
	if err != nil {
		t.Fatalf("NewFileBackend: %v", err)
	}
	addr, _ := NewDigest("sha256", bytes.Repeat([]byte{0x09}, 32))
	if _, err := planted.PutIfAbsent(addr, []byte("way too long for the small bound")); err != nil {
		t.Fatalf("plant: %v", err)
	}
	small, err := NewFileBackend(root, 4)
	if err != nil {
		t.Fatalf("NewFileBackend: %v", err)
	}
	if _, err := small.Read(addr); err == nil {
		t.Fatal("oversize read accepted")
	} else {
		var tooLarge *ObjectTooLarge
		if !errors.As(err, &tooLarge) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

func TestFileSymlinkObjectRefuses(t *testing.T) {
	root := t.TempDir()
	victim := filepath.Join(t.TempDir(), "victim")
	if err := os.WriteFile(victim, []byte("secret"), 0o666); err != nil {
		t.Fatalf("setup: %v", err)
	}
	backend, err := NewFileBackend(root, 1<<20)
	if err != nil {
		t.Fatalf("NewFileBackend: %v", err)
	}
	t.Cleanup(backend.Close)
	addr, _ := NewDigest("sha256", bytes.Repeat([]byte{0x0a}, 32))
	namespace := filepath.Join(root, "sha256")
	if err := os.Mkdir(namespace, 0o777); err != nil {
		t.Fatalf("setup: %v", err)
	}
	if err := os.Symlink(victim, filepath.Join(namespace, addr.Hex())); err != nil {
		t.Fatalf("setup: %v", err)
	}
	if _, err := backend.Read(addr); err == nil {
		t.Fatal("symlinked object read succeeded")
	} else {
		var backendErr *BackendError
		if !errors.As(err, &backendErr) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

func TestFileFifoObjectRefusesWithoutHanging(t *testing.T) {
	root := t.TempDir()
	backend, err := NewFileBackend(root, 1<<20)
	if err != nil {
		t.Fatalf("NewFileBackend: %v", err)
	}
	t.Cleanup(backend.Close)
	addr, _ := NewDigest("sha256", bytes.Repeat([]byte{0x0c}, 32))
	namespace := filepath.Join(root, "sha256")
	if err := os.Mkdir(namespace, 0o777); err != nil {
		t.Fatalf("setup: %v", err)
	}
	if err := makeFifo(filepath.Join(namespace, addr.Hex())); err != nil {
		if errors.Is(err, errNoFifo) {
			t.Skipf("no FIFO support on %s", runtime.GOOS)
		}
		t.Fatalf("setup: %v", err)
	}
	done := make(chan error, 1)
	go func() {
		_, err := backend.Read(addr)
		done <- err
	}()
	select {
	case err := <-done:
		if err == nil {
			t.Fatal("FIFO object read succeeded")
		}
		var backendErr *BackendError
		if !errors.As(err, &backendErr) {
			t.Fatalf("wrong error type: %T", err)
		}
	case <-time.After(10 * time.Second):
		t.Fatal("read blocked on FIFO")
	}
}

func TestFileMaxIntBoundReadsSmallObjects(t *testing.T) {
	backend, err := NewFileBackend(t.TempDir(), math.MaxInt)
	if err != nil {
		t.Fatalf("NewFileBackend: %v", err)
	}
	t.Cleanup(backend.Close)
	addr, _ := NewDigest("sha256", bytes.Repeat([]byte{0x0d}, 32))
	if _, err := backend.PutIfAbsent(addr, []byte("tiny")); err != nil {
		t.Fatalf("PutIfAbsent: %v", err)
	}
	got, err := backend.Read(addr)
	if err != nil {
		t.Fatalf("Read: %v", err)
	}
	if !bytes.Equal(got, []byte("tiny")) {
		t.Fatalf("MaxInt bound misread: %q", got)
	}
}

func TestFileSymlinkNamespaceRefuses(t *testing.T) {
	root := t.TempDir()
	backend, err := NewFileBackend(root, 1<<20)
	if err != nil {
		t.Fatalf("NewFileBackend: %v", err)
	}
	t.Cleanup(backend.Close)
	if err := os.Symlink(t.TempDir(), filepath.Join(root, "sha256")); err != nil {
		t.Fatalf("setup: %v", err)
	}
	addr, _ := NewDigest("sha256", bytes.Repeat([]byte{0x0b}, 32))
	if _, err := backend.PutIfAbsent(addr, []byte("x")); err == nil {
		t.Fatal("symlinked namespace accepted put")
	} else {
		var backendErr *BackendError
		if !errors.As(err, &backendErr) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

func TestFileCloseRefusesAfterwards(t *testing.T) {
	facade, backend := fileFacade(t, t.TempDir(), 1<<20)
	addr, err := facade.Put([]byte("before close"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	backend.Close()
	backend.Close()
	if !backend.IsClosed() {
		t.Fatal("IsClosed false after close")
	}
	if _, err := facade.Get(addr); err == nil {
		t.Fatal("get after close succeeded")
	} else {
		var backendErr *BackendError
		if !errors.As(err, &backendErr) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
	if _, err := facade.Put([]byte("after close")); err == nil {
		t.Fatal("put after close succeeded")
	}
}

func TestFileLeavesNoStagingTemps(t *testing.T) {
	root := t.TempDir()
	facade, _ := fileFacade(t, root, 1<<20)
	if _, err := facade.Put([]byte("clean")); err != nil {
		t.Fatalf("Put: %v", err)
	}
	entries, err := os.ReadDir(filepath.Join(root, "sha256"))
	if err != nil {
		t.Fatalf("ReadDir: %v", err)
	}
	for _, entry := range entries {
		if strings.HasPrefix(entry.Name(), ".pending-") {
			t.Fatalf("staging temp left behind: %s", entry.Name())
		}
	}
	if len(entries) != 1 {
		t.Fatalf("namespace has %d entries, want 1", len(entries))
	}
}

func TestOpenBackendProfiles(t *testing.T) {
	memory, err := OpenBackend("memory", "", 0)
	if err != nil {
		t.Fatalf("memory: %v", err)
	}
	if _, ok := memory.(*MemoryBackend); !ok {
		t.Fatalf("memory returned %T", memory)
	}
	root := t.TempDir()
	file, err := OpenBackend("file", root, 1024)
	if err != nil {
		t.Fatalf("file: %v", err)
	}
	if _, ok := file.(*FileBackend); !ok {
		t.Fatalf("file returned %T", file)
	}
	auto, err := OpenBackend("auto", root, 1024)
	if err != nil {
		t.Fatalf("auto: %v", err)
	}
	if _, ok := auto.(*FileBackend); !ok {
		t.Fatalf("auto returned %T", auto)
	}
	if _, err := OpenBackend("file", "", 1024); err == nil {
		t.Fatal("missing root accepted")
	} else {
		var open *OpenError
		if !errors.As(err, &open) || open.Code != OpenMissingArg {
			t.Fatalf("wrong error: %v", err)
		}
	}
	if _, err := OpenBackend("file", root, 0); err == nil {
		t.Fatal("missing max accepted")
	} else {
		var open *OpenError
		if !errors.As(err, &open) || open.Code != OpenMissingArg {
			t.Fatalf("wrong error: %v", err)
		}
	}
	for _, profile := range []string{"linux", "macos", "bogus"} {
		if _, err := OpenBackend(profile, root, 1024); err == nil {
			t.Fatalf("profile %q accepted", profile)
		} else {
			var open *OpenError
			if !errors.As(err, &open) || open.Code != OpenUnknownProfile {
				t.Fatalf("wrong error: %v", err)
			}
		}
	}
	if _, err := OpenBackend("file", filepath.Join(root, "absent"), 1024); err == nil {
		t.Fatal("unbindable root accepted")
	} else {
		var open *OpenError
		var backend *BackendError
		if !errors.As(err, &open) || open.Code != OpenBindFailed {
			t.Fatalf("wrong error: %v", err)
		}
		if !errors.As(err, &backend) {
			t.Fatal("bind cause not retained")
		}
	}
}

type addressVector struct {
	ID        string `json:"id"`
	Sha256    string `json:"sha256"`
	InputUtf8 string `json:"input_utf8"`
	InputB64  string `json:"input_base64"`
}

func loadAddressVectors(t *testing.T) []addressVector {
	t.Helper()
	raw, err := os.ReadFile("../../../specs/fixtures/cas-addresses-v1/vectors.json")
	if err != nil {
		t.Skipf("SKIP: cas-addresses-v1 family not on this checkout (lands via the Rust CAS PR, which merges before the Go CAS PR): %v", err)
	}
	var family struct {
		Vectors []addressVector `json:"vectors"`
	}
	if err := json.Unmarshal(raw, &family); err != nil {
		t.Fatalf("vectors parse: %v", err)
	}
	if len(family.Vectors) == 0 {
		t.Fatal("no vectors in family")
	}
	return family.Vectors
}

func vectorInput(t *testing.T, v addressVector) []byte {
	t.Helper()
	if v.InputB64 != "" {
		raw, err := base64.StdEncoding.DecodeString(v.InputB64)
		if err != nil {
			t.Fatalf("vector %s base64: %v", v.ID, err)
		}
		return raw
	}
	return []byte(v.InputUtf8)
}

func TestConformanceAddressesV1(t *testing.T) {
	vectors := loadAddressVectors(t)
	backends := map[string]func(t *testing.T) ObjectBackend{
		"memory": func(t *testing.T) ObjectBackend { return NewMemoryBackend() },
		"file": func(t *testing.T) ObjectBackend {
			backend, err := NewFileBackend(t.TempDir(), 1<<20)
			if err != nil {
				t.Fatalf("NewFileBackend: %v", err)
			}
			t.Cleanup(backend.Close)
			return backend
		},
	}
	for name, open := range backends {
		facade, err := NewVerifiedCAS(open(t), sha256Algorithm(t))
		if err != nil {
			t.Fatalf("NewVerifiedCAS: %v", err)
		}
		for _, v := range vectors {
			addr, err := facade.Put(vectorInput(t, v))
			if err != nil {
				t.Fatalf("%s/%s put: %v", name, v.ID, err)
			}
			if addr.Hex() != v.Sha256 {
				t.Fatalf("%s/%s: got %s want %s", name, v.ID, addr.Hex(), v.Sha256)
			}
			got, err := facade.Get(addr)
			if err != nil {
				t.Fatalf("%s/%s get: %v", name, v.ID, err)
			}
			if !bytes.Equal(got, vectorInput(t, v)) {
				t.Fatalf("%s/%s round trip mismatch", name, v.ID)
			}
		}
	}
}

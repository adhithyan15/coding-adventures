package content_addressable_storage

import (
	"bytes"
	"errors"
	"strings"
	"testing"

	sha1pkg "github.com/adhithyan15/coding-adventures/code/packages/go/sha1"
)

// sha1Algorithm binds the repo's own sha1 lane as the test oracle.
func sha1Algorithm(t *testing.T) HashAlgorithm {
	t.Helper()
	alg, err := NewHashAlgorithm("sha1", 20, func(data []byte) []byte {
		sum := sha1pkg.Sum1(data)
		return sum[:]
	})
	if err != nil {
		t.Fatalf("NewHashAlgorithm: %v", err)
	}
	return alg
}

func TestDigestRoundTrip(t *testing.T) {
	d, err := NewDigest("sha1", bytes.Repeat([]byte{0xab}, 20))
	if err != nil {
		t.Fatalf("NewDigest: %v", err)
	}
	if d.Algorithm() != "sha1" {
		t.Fatalf("Algorithm: %q", d.Algorithm())
	}
	if got := d.Hex(); got != strings.Repeat("ab", 20) {
		t.Fatalf("Hex: %q", got)
	}
	back, err := DigestFromHex("sha1", d.Hex())
	if err != nil {
		t.Fatalf("DigestFromHex: %v", err)
	}
	if !back.Equal(d) {
		t.Fatal("round trip not equal")
	}
}

func TestDigestRejectsUppercaseHex(t *testing.T) {
	if _, err := DigestFromHex("sha1", strings.Repeat("AB", 20)); err == nil {
		t.Fatal("uppercase accepted")
	} else {
		var invalid *InvalidDigest
		if !errors.As(err, &invalid) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

func TestDigestRejectsOddAndInvalidHex(t *testing.T) {
	for _, enc := range []string{"abc", "zz", strings.Repeat("0", 129), "", "0"} {
		if _, err := DigestFromHex("sha1", enc); err == nil {
			t.Fatalf("encoding %q accepted", enc)
		}
	}
}

func TestDigestRejectsBadLengths(t *testing.T) {
	if _, err := NewDigest("sha1", nil); err == nil {
		t.Fatal("empty value accepted")
	}
	if _, err := NewDigest("sha1", make([]byte, 65)); err == nil {
		t.Fatal("65-byte value accepted")
	}
	if _, err := NewDigest("sha1", make([]byte, 1)); err != nil {
		t.Fatalf("1-byte value refused: %v", err)
	}
	if _, err := NewDigest("sha1", make([]byte, 64)); err != nil {
		t.Fatalf("64-byte value refused: %v", err)
	}
}

func TestDigestRejectsBadAlgorithmNames(t *testing.T) {
	for _, name := range []string{"", "SHA1", "sha1/", "../x", "0abc", strings.Repeat("a", 33), "has space", "sha1!"} {
		if _, err := NewDigest(name, []byte{0x00}); err == nil {
			t.Fatalf("algorithm %q accepted", name)
		}
	}
	for _, name := range []string{"a", "sha1", "sha-256", "my_algo2", strings.Repeat("a", 32)} {
		if _, err := NewDigest(name, []byte{0x00}); err != nil {
			t.Fatalf("algorithm %q refused: %v", name, err)
		}
	}
}

func TestDigestValueIsACopy(t *testing.T) {
	raw := []byte{0x01, 0x02}
	d, err := NewDigest("sha1", raw)
	if err != nil {
		t.Fatalf("NewDigest: %v", err)
	}
	raw[0] = 0xff
	if d.Value()[0] != 0x01 {
		t.Fatal("constructor aliased caller buffer")
	}
	d.Value()[0] = 0xff
	if d.Hex()[:2] != "01" {
		t.Fatal("accessor exposed mutable state")
	}
}

func TestHashAlgorithmValidation(t *testing.T) {
	if _, err := NewHashAlgorithm("SHA1", 20, func(b []byte) []byte { return b }); err == nil {
		t.Fatal("bad name accepted")
	}
	for _, size := range []int{0, 65, -1} {
		if _, err := NewHashAlgorithm("sha1", size, func(b []byte) []byte { return b }); err == nil {
			t.Fatalf("size %d accepted", size)
		}
	}
	if _, err := NewHashAlgorithm("sha1", 20, nil); err == nil {
		t.Fatal("nil provider accepted")
	}
}

func TestMemoryRoundTrip(t *testing.T) {
	alg := sha1Algorithm(t)
	backend := NewMemoryBackend()
	facade, err := NewVerifiedCAS(backend, alg)
	if err != nil {
		t.Fatalf("NewVerifiedCAS: %v", err)
	}
	addr, err := facade.Put([]byte("hello cas"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	if addr.Algorithm() != "sha1" || len(addr.Value()) != 20 {
		t.Fatalf("bad address shape: %v", addr)
	}
	got, err := facade.Get(addr)
	if err != nil {
		t.Fatalf("Get: %v", err)
	}
	if !bytes.Equal(got, []byte("hello cas")) {
		t.Fatalf("round trip mismatch: %q", got)
	}
}

func TestPutDeduplicatesSameAddress(t *testing.T) {
	alg := sha1Algorithm(t)
	facade, _ := NewVerifiedCAS(NewMemoryBackend(), alg)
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

func TestPutIfAbsentNeverOverwrites(t *testing.T) {
	backend := NewMemoryBackend()
	addr, err := NewDigest("sha1", bytes.Repeat([]byte{0x01}, 20))
	if err != nil {
		t.Fatalf("NewDigest: %v", err)
	}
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

func TestMemoryCopiesOnStoreAndReturn(t *testing.T) {
	backend := NewMemoryBackend()
	addr, _ := NewDigest("sha1", bytes.Repeat([]byte{0x02}, 20))
	payload := []byte("mutable")
	if _, err := backend.PutIfAbsent(addr, payload); err != nil {
		t.Fatalf("PutIfAbsent: %v", err)
	}
	payload[0] = 'X'
	got, err := backend.Read(addr)
	if err != nil {
		t.Fatalf("Read: %v", err)
	}
	if !bytes.Equal(got, []byte("mutable")) {
		t.Fatalf("store aliased caller buffer: %q", got)
	}
	got[0] = 'X'
	again, err := backend.Read(addr)
	if err != nil {
		t.Fatalf("Read: %v", err)
	}
	if !bytes.Equal(again, []byte("mutable")) {
		t.Fatalf("read exposed mutable state: %q", again)
	}
}

func TestMissingReadIsMissingObject(t *testing.T) {
	alg := sha1Algorithm(t)
	facade, _ := NewVerifiedCAS(NewMemoryBackend(), alg)
	addr, _ := NewDigest("sha1", bytes.Repeat([]byte{0x03}, 20))
	if _, err := facade.Get(addr); err == nil {
		t.Fatal("missing read succeeded")
	} else {
		var missing *MissingObject
		if !errors.As(err, &missing) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

func TestCorruptExistingObjectRefusesOnPut(t *testing.T) {
	alg := sha1Algorithm(t)
	backend := NewMemoryBackend()
	facade, _ := NewVerifiedCAS(backend, alg)
	payload := []byte("genuine")
	addr, err := facade.Put(payload)
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	// Poison the stored bytes behind the facade's back.
	backend.mu.Lock()
	backend.objects[memoryKey(addr)] = []byte("forged!")
	backend.mu.Unlock()
	if _, err := facade.Put(payload); err == nil {
		t.Fatal("corrupt existing object accepted on put")
	} else {
		var corrupt *CorruptObject
		if !errors.As(err, &corrupt) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

func TestCorruptExistingObjectRefusesOnGet(t *testing.T) {
	alg := sha1Algorithm(t)
	backend := NewMemoryBackend()
	facade, _ := NewVerifiedCAS(backend, alg)
	addr, err := facade.Put([]byte("genuine"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	backend.mu.Lock()
	backend.objects[memoryKey(addr)] = []byte("forged!")
	backend.mu.Unlock()
	if _, err := facade.Get(addr); err == nil {
		t.Fatal("corrupt existing object accepted on get")
	} else {
		var corrupt *CorruptObject
		if !errors.As(err, &corrupt) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

// spyBackend counts backend calls to prove pre-backend validation.
type spyBackend struct {
	reads int
	puts  int
	MemoryBackend
}

func (s *spyBackend) Read(address Digest) ([]byte, error) {
	s.reads++
	return s.MemoryBackend.Read(address)
}

func (s *spyBackend) PutIfAbsent(address Digest, data []byte) ([]byte, error) {
	s.puts++
	return s.MemoryBackend.PutIfAbsent(address, data)
}

func TestWrongAlgorithmFailsBeforeBackend(t *testing.T) {
	alg := sha1Algorithm(t)
	spy := &spyBackend{MemoryBackend: *NewMemoryBackend()}
	facade, _ := NewVerifiedCAS(spy, alg)
	other, _ := NewDigest("sha256", bytes.Repeat([]byte{0x04}, 32))
	if _, err := facade.Get(other); err == nil {
		t.Fatal("wrong-algorithm get succeeded")
	} else {
		var invalid *InvalidDigest
		if !errors.As(err, &invalid) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
	if spy.reads != 0 {
		t.Fatalf("backend read happened before validation: %d", spy.reads)
	}
	short, _ := NewDigest("sha1", bytes.Repeat([]byte{0x05}, 19))
	if _, err := facade.Get(short); err == nil {
		t.Fatal("wrong-length get succeeded")
	}
	if spy.reads != 0 {
		t.Fatalf("backend read happened before validation: %d", spy.reads)
	}
}

func TestMalformedProviderOutputRefuses(t *testing.T) {
	bad, err := NewHashAlgorithm("sha1", 20, func(data []byte) []byte { return []byte("short") })
	if err != nil {
		t.Fatalf("NewHashAlgorithm: %v", err)
	}
	facade, _ := NewVerifiedCAS(NewMemoryBackend(), bad)
	if _, err := facade.Put([]byte("x")); err == nil {
		t.Fatal("malformed provider output accepted")
	} else {
		var invalid *InvalidDigest
		if !errors.As(err, &invalid) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

// failingBackend returns a non-typed error to prove BackendError wrapping.
type failingBackend struct{ cause error }

func (f failingBackend) Read(address Digest) ([]byte, error) { return nil, f.cause }
func (f failingBackend) PutIfAbsent(address Digest, data []byte) ([]byte, error) {
	return nil, f.cause
}

func TestBackendFailureWrapsCause(t *testing.T) {
	alg := sha1Algorithm(t)
	cause := errors.New("disk exploded")
	facade, _ := NewVerifiedCAS(failingBackend{cause: cause}, alg)
	if _, err := facade.Put([]byte("x")); err == nil {
		t.Fatal("backend failure swallowed on put")
	} else {
		var wrapped *BackendError
		if !errors.As(err, &wrapped) {
			t.Fatalf("wrong error type: %T", err)
		}
		if !errors.Is(err, cause) {
			t.Fatal("cause not retained")
		}
	}
	addr, _ := NewDigest("sha1", bytes.Repeat([]byte{0x06}, 20))
	if _, err := facade.Get(addr); err == nil {
		t.Fatal("backend failure swallowed on get")
	} else {
		var wrapped *BackendError
		if !errors.As(err, &wrapped) {
			t.Fatalf("wrong error type: %T", err)
		}
	}
}

func TestNilBackendRefused(t *testing.T) {
	alg := sha1Algorithm(t)
	if _, err := NewVerifiedCAS(nil, alg); err == nil {
		t.Fatal("nil backend accepted")
	}
}

func TestGitShapedOpaqueObjects(t *testing.T) {
	alg := sha1Algorithm(t)
	facade, _ := NewVerifiedCAS(NewMemoryBackend(), alg)
	blob := []byte("blob 5\x00hello")
	addr, err := facade.Put(blob)
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	got, err := facade.Get(addr)
	if err != nil {
		t.Fatalf("Get: %v", err)
	}
	if !bytes.Equal(got, blob) {
		t.Fatal("git-shaped round trip mismatch")
	}
}

func TestAlgorithmInjection(t *testing.T) {
	sha1alg := sha1Algorithm(t)
	zeros, err := NewHashAlgorithm("zeros", 4, func(data []byte) []byte { return []byte{0, 0, 0, 0} })
	if err != nil {
		t.Fatalf("NewHashAlgorithm: %v", err)
	}
	a, err := NewVerifiedCAS(NewMemoryBackend(), sha1alg)
	if err != nil {
		t.Fatalf("NewVerifiedCAS: %v", err)
	}
	b, err := NewVerifiedCAS(NewMemoryBackend(), zeros)
	if err != nil {
		t.Fatalf("NewVerifiedCAS: %v", err)
	}
	addrA, err := a.Put([]byte("data"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	addrB, err := b.Put([]byte("data"))
	if err != nil {
		t.Fatalf("Put: %v", err)
	}
	if addrA.Algorithm() == addrB.Algorithm() {
		t.Fatal("injected algorithms not distinguished")
	}
	if _, err := a.Get(addrB); err == nil {
		t.Fatal("cross-algorithm get succeeded")
	}
}

// CAS02 reusable verified object-store brick (additive profile).
//
// This file implements the pure core of
// code/specs/CAS02-reusable-verified-object-store.md beside the legacy
// SHA-1 facade: content addresses, injected hash algorithms, the narrow
// backend protocol, the verifying facade and the in-memory backend. It
// imports no filesystem, legacy-adapter or environment packages.
//
// Go translations of the profile: missing reads return (nil,
// *MissingObject); all stored and returned byte slices are defensive
// copies, so callers can neither mutate the store nor observe each
// other's buffers; a panicking hash provider propagates as a host bug
// (never recovered into a typed error).
package content_addressable_storage

import (
	"bytes"
	"encoding/hex"
	"errors"
	"fmt"
	"sync"
)

// InvalidDigest reports an invalid address, algorithm, payload or provider
// output. It covers every refusal the profile attributes to malformed
// input rather than to stored state or the backend.
type InvalidDigest struct {
	Reason string
}

func (e *InvalidDigest) Error() string { return "cas02: invalid digest: " + e.Reason }

// MissingObject reports that the selected backend has no object at the
// address. Only an actual missing-key result becomes this error.
type MissingObject struct {
	Address Digest
}

func (e *MissingObject) Error() string {
	return "cas02: missing object: " + e.Address.Algorithm() + "/" + e.Address.Hex()
}

// CorruptObject reports stored bytes that fail facade verification:
// either they differ from the requested payload or they do not hash
// to the address.
type CorruptObject struct {
	Address Digest
	Detail  string
}

func (e *CorruptObject) Error() string {
	return "cas02: corrupt object: " + e.Address.Algorithm() + "/" + e.Address.Hex() + ": " + e.Detail
}

// BackendError wraps any backend failure that is not already one of the
// facade's typed errors, retaining its cause.
type BackendError struct {
	Op  string
	Err error
}

func (e *BackendError) Error() string { return "cas02: backend " + e.Op + " failed: " + e.Err.Error() }

// Unwrap returns the retained backend cause.
func (e *BackendError) Unwrap() error { return e.Err }

// ObjectTooLarge reports an object-size refusal (enforced by bounded
// adapters such as the filesystem backend).
type ObjectTooLarge struct {
	Size int
	Max  int
}

func (e *ObjectTooLarge) Error() string {
	return fmt.Sprintf("cas02: object too large: %d bytes exceeds %d", e.Size, e.Max)
}

// Digest is an immutable content address: an algorithm name plus exact
// value bytes. The zero value is not valid; construct with NewDigest or
// DigestFromHex.
type Digest struct {
	algorithm string
	value     []byte
}

func validAlgorithmName(name string) bool {
	if len(name) < 1 || len(name) > 32 {
		return false
	}
	if name[0] < 'a' || name[0] > 'z' {
		return false
	}
	for i := 1; i < len(name); i++ {
		c := name[i]
		if (c < 'a' || c > 'z') && (c < '0' || c > '9') && c != '_' && c != '-' {
			return false
		}
	}
	return true
}

// NewDigest builds a Digest after validating the algorithm name
// ([a-z][a-z0-9_-]{0,31}) and the value length (1 through 64 bytes).
// The value is copied.
func NewDigest(algorithm string, value []byte) (Digest, error) {
	if !validAlgorithmName(algorithm) {
		return Digest{}, &InvalidDigest{Reason: "algorithm must be a canonical lowercase identifier"}
	}
	if len(value) < 1 || len(value) > 64 {
		return Digest{}, &InvalidDigest{Reason: "digest must contain 1 through 64 immutable bytes"}
	}
	owned := make([]byte, len(value))
	copy(owned, value)
	return Digest{algorithm: algorithm, value: owned}, nil
}

// DigestFromHex builds a Digest from a canonical lowercase hex encoding.
// Uppercase, odd-length and invalid encodings are rejected, never repaired.
func DigestFromHex(algorithm, encoding string) (Digest, error) {
	if !validAlgorithmName(algorithm) {
		return Digest{}, &InvalidDigest{Reason: "algorithm must be a canonical lowercase identifier"}
	}
	if len(encoding) < 2 || len(encoding) > 128 || len(encoding)%2 != 0 {
		return Digest{}, &InvalidDigest{Reason: "digest encoding must be canonical lowercase hex"}
	}
	for i := 0; i < len(encoding); i++ {
		c := encoding[i]
		if (c < '0' || c > '9') && (c < 'a' || c > 'f') {
			return Digest{}, &InvalidDigest{Reason: "digest encoding must be canonical lowercase hex"}
		}
	}
	value, err := hex.DecodeString(encoding)
	if err != nil {
		return Digest{}, &InvalidDigest{Reason: "digest encoding must be canonical lowercase hex"}
	}
	return Digest{algorithm: algorithm, value: value}, nil
}

// Algorithm returns the digest's algorithm name.
func (d Digest) Algorithm() string { return d.algorithm }

// Value returns a defensive copy of the digest's value bytes.
func (d Digest) Value() []byte {
	owned := make([]byte, len(d.value))
	copy(owned, d.value)
	return owned
}

// Hex returns the canonical lowercase hex encoding of the value.
func (d Digest) Hex() string { return hex.EncodeToString(d.value) }

// Equal reports whether two digests carry the same algorithm and value.
func (d Digest) Equal(other Digest) bool {
	return d.algorithm == other.algorithm && bytes.Equal(d.value, other.value)
}

// HashAlgorithm is an explicitly injected, immutable hash description:
// a name, a digest size from 1 through 64, and the pure hash callable.
// No algorithm is ever selected implicitly.
type HashAlgorithm struct {
	name       string
	digestSize int
	hashBytes  func([]byte) []byte
}

// NewHashAlgorithm builds a HashAlgorithm, refusing invalid names,
// out-of-range sizes and a missing hash callable.
func NewHashAlgorithm(name string, digestSize int, hashBytes func([]byte) []byte) (HashAlgorithm, error) {
	if !validAlgorithmName(name) {
		return HashAlgorithm{}, &InvalidDigest{Reason: "algorithm must be a canonical lowercase identifier"}
	}
	if digestSize < 1 || digestSize > 64 {
		return HashAlgorithm{}, &InvalidDigest{Reason: "digest size must be an integer from 1 through 64"}
	}
	if hashBytes == nil {
		return HashAlgorithm{}, &InvalidDigest{Reason: "a hash provider must be supplied explicitly"}
	}
	return HashAlgorithm{name: name, digestSize: digestSize, hashBytes: hashBytes}, nil
}

// Name returns the algorithm name.
func (a HashAlgorithm) Name() string { return a.name }

// DigestSize returns the exact digest length in bytes.
func (a HashAlgorithm) DigestSize() int { return a.digestSize }

// Sum hashes data and returns the digest bytes. The provider must be
// deterministic and pure and return exactly DigestSize bytes; a wrong
// size is an InvalidDigest, while a panicking provider propagates.
func (a HashAlgorithm) Sum(data []byte) ([]byte, error) {
	sum := a.hashBytes(data)
	if len(sum) != a.digestSize {
		return nil, &InvalidDigest{Reason: "hash provider returned the wrong type or size"}
	}
	return sum, nil
}

// ObjectBackend is the narrow storage protocol: read an addressed object
// or insert one without replacing an existing entry. PutIfAbsent returns
// the actual stored bytes, newly inserted or already present.
type ObjectBackend interface {
	Read(address Digest) ([]byte, error)
	PutIfAbsent(address Digest, data []byte) ([]byte, error)
}

// MemoryBackend is a public, per-instance, in-memory ObjectBackend. It
// copies bytes on the way in and out, so stored objects are isolated
// from caller buffers. It is safe for concurrent use.
type MemoryBackend struct {
	mu      sync.Mutex
	objects map[string][]byte
}

// NewMemoryBackend builds an empty memory backend.
func NewMemoryBackend() *MemoryBackend {
	return &MemoryBackend{objects: make(map[string][]byte)}
}

func memoryKey(address Digest) string {
	return address.Algorithm() + "/" + address.Hex()
}

// Read returns a copy of the stored bytes or *MissingObject.
func (m *MemoryBackend) Read(address Digest) ([]byte, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	stored, ok := m.objects[memoryKey(address)]
	if !ok {
		return nil, &MissingObject{Address: address}
	}
	owned := make([]byte, len(stored))
	copy(owned, stored)
	return owned, nil
}

// PutIfAbsent inserts data under address without replacing an existing
// entry and returns a copy of the actual stored bytes.
func (m *MemoryBackend) PutIfAbsent(address Digest, data []byte) ([]byte, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	key := memoryKey(address)
	if stored, ok := m.objects[key]; ok {
		owned := make([]byte, len(stored))
		copy(owned, stored)
		return owned, nil
	}
	owned := make([]byte, len(data))
	copy(owned, data)
	m.objects[key] = owned
	again := make([]byte, len(data))
	copy(again, data)
	return again, nil
}

// VerifiedCAS is the verifying facade over an explicitly bound backend
// and hash algorithm. Every byte crossing it is verified.
type VerifiedCAS struct {
	backend   ObjectBackend
	algorithm HashAlgorithm
}

// NewVerifiedCAS binds a backend and algorithm into a facade. A nil
// backend is refused; there is no default backend.
func NewVerifiedCAS(backend ObjectBackend, algorithm HashAlgorithm) (*VerifiedCAS, error) {
	if backend == nil {
		return nil, &BackendError{Op: "bind", Err: fmt.Errorf("backend does not implement the object protocol")}
	}
	return &VerifiedCAS{backend: backend, algorithm: algorithm}, nil
}

// isTyped reports whether err is already one of the facade's typed
// errors, which pass through unwrapped.
func isTyped(err error) bool {
	var invalid *InvalidDigest
	var missing *MissingObject
	var corrupt *CorruptObject
	var tooLarge *ObjectTooLarge
	var backend *BackendError
	return err == nil ||
		errors.As(err, &invalid) ||
		errors.As(err, &missing) ||
		errors.As(err, &corrupt) ||
		errors.As(err, &tooLarge) ||
		errors.As(err, &backend)
}

// Put derives the address, inserts without replacing, then verifies the
// stored bytes both equal the payload and hash to the address. Existing
// corrupt objects are errors, never silent cache hits.
func (c *VerifiedCAS) Put(data []byte) (Digest, error) {
	sum, err := c.algorithm.Sum(data)
	if err != nil {
		return Digest{}, err
	}
	address, err := NewDigest(c.algorithm.Name(), sum)
	if err != nil {
		return Digest{}, err
	}
	stored, err := c.backend.PutIfAbsent(address, data)
	if err != nil {
		if isTyped(err) {
			return Digest{}, err
		}
		return Digest{}, &BackendError{Op: "put_if_absent", Err: err}
	}
	if !bytes.Equal(stored, data) {
		return Digest{}, &CorruptObject{Address: address, Detail: "stored bytes differ from the requested payload"}
	}
	rehash, err := c.algorithm.Sum(stored)
	if err != nil {
		return Digest{}, err
	}
	if !bytes.Equal(rehash, address.Value()) {
		return Digest{}, &CorruptObject{Address: address, Detail: "stored bytes do not hash to the address"}
	}
	return address, nil
}

// Get verifies the address against the selected algorithm before any
// backend call, then reads and re-verifies the returned bytes.
func (c *VerifiedCAS) Get(address Digest) ([]byte, error) {
	if address.Algorithm() != c.algorithm.Name() {
		return nil, &InvalidDigest{Reason: "address does not match the selected hash algorithm"}
	}
	if len(address.Value()) != c.algorithm.DigestSize() {
		return nil, &InvalidDigest{Reason: "address does not match the selected hash algorithm"}
	}
	data, err := c.backend.Read(address)
	if err != nil {
		if isTyped(err) {
			return nil, err
		}
		return nil, &BackendError{Op: "read", Err: err}
	}
	rehash, err := c.algorithm.Sum(data)
	if err != nil {
		return nil, err
	}
	if !bytes.Equal(rehash, address.Value()) {
		return nil, &CorruptObject{Address: address, Detail: "stored bytes do not hash to the address"}
	}
	return data, nil
}

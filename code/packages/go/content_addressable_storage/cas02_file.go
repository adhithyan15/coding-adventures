// CAS02 explicit filesystem adapter: FileBackend plus the backend factory.
//
// Objects live at <root>/<algorithm>/<hex>. Publication stages a private
// exclusively created `.pending-N` temporary (flushed to disk), then
// hard-links it to the final name without replacing an existing entry;
// only the adapter's own temporary is ever removed. The root must
// already exist as a real directory — no implicit ancestors, no
// environment-derived root. Reads are bounded streaming reads: at most
// max+1 bytes are ever allocated, so a concurrently growing file trips
// the bound instead of exhausting memory.
//
// The adapter pins the root (verified as a directory on every
// operation) and refuses symlinks at the object and namespace
// positions. A planted intermediate symlink above the root redirects
// within hex-named files only, and the facade re-hash rejects wrong
// bytes as corrupt. Concurrent same-address writers serialize with
// first-publish-winning bytes; same-address writers always carry
// identical bytes (the address derives from content), so the race is
// unobservable short of hash collision, which the spec assumes away.
//
// Deployment requirement: restrict store-root writes to the owner.
// Every residual check-then-act window needs directory-write access.
package content_addressable_storage

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strconv"
	"sync"
)

// stageAttempts bounds the exclusive-create retry for staging files.
const stageAttempts = 64

// FileBackend is an application-selected filesystem ObjectBackend. The
// zero value is not usable; construct with NewFileBackend. It is safe
// for concurrent use.
type FileBackend struct {
	mu       sync.Mutex
	root     string
	maxBytes int
	counter  uint64
	closed   bool
}

// NewFileBackend binds an explicitly existing root directory and a
// positive byte bound. Binding failures are *BackendError: they describe
// the binding, never an address.
func NewFileBackend(root string, maxBytes int) (*FileBackend, error) {
	if maxBytes <= 0 {
		return nil, &BackendError{Op: "bind", Err: errors.New("max_object_bytes must be a positive integer")}
	}
	backend := &FileBackend{root: root, maxBytes: maxBytes}
	if _, err := backend.liveRoot(); err != nil {
		return nil, err
	}
	return backend, nil
}

// Close releases the binding; repeat safely. Operations after close refuse.
func (b *FileBackend) Close() {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.closed = true
}

// IsClosed reports whether Close has been called.
func (b *FileBackend) IsClosed() bool {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.closed
}

func (b *FileBackend) liveRoot() (string, error) {
	b.mu.Lock()
	closed := b.closed
	b.mu.Unlock()
	if closed {
		return "", &BackendError{Op: "bind", Err: errors.New("file backend is closed")}
	}
	info, err := os.Lstat(b.root)
	if err != nil {
		return "", &BackendError{Op: "bind", Err: fmt.Errorf("backend root is unavailable: %w", err)}
	}
	if !info.IsDir() || info.Mode()&os.ModeSymlink != 0 {
		return "", &BackendError{Op: "bind", Err: errors.New("backend root must be an existing directory")}
	}
	return b.root, nil
}

func (b *FileBackend) namespaceDir(address Digest) (string, error) {
	root, err := b.liveRoot()
	if err != nil {
		return "", err
	}
	dir := filepath.Join(root, address.Algorithm())
	if err := os.Mkdir(dir, 0o777); err != nil && !errors.Is(err, os.ErrExist) {
		return "", &BackendError{Op: "namespace", Err: fmt.Errorf("namespace creation failed: %w", err)}
	}
	info, err := os.Lstat(dir)
	if err != nil {
		return "", &BackendError{Op: "namespace", Err: fmt.Errorf("namespace is unavailable: %w", err)}
	}
	if !info.IsDir() || info.Mode()&os.ModeSymlink != 0 {
		return "", &BackendError{Op: "namespace", Err: errors.New("namespace is not a directory")}
	}
	return dir, nil
}

// readFile returns the object bytes and whether the entry exists. Missing
// entries report found=false with no error; anything else exceptional is
// a typed refusal.
//
// The Lstat pre-check only classifies the fast paths (absent entry,
// static non-file). Authority comes from the no-follow open plus the
// fstat of the opened descriptor: a symlink swapped in after Lstat
// refuses at open (ELOOP) instead of being followed, and a FIFO swapped
// in opens non-blocking only to be refused as non-regular.
func (b *FileBackend) readFile(path string) (data []byte, found bool, err error) {
	info, err := os.Lstat(path)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return nil, false, nil
		}
		return nil, false, &BackendError{Op: "read", Err: fmt.Errorf("object stat failed: %w", err)}
	}
	if !info.Mode().IsRegular() {
		return nil, false, &BackendError{Op: "read", Err: errors.New("object is not a regular file")}
	}
	file, err := openObjectFile(path)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return nil, false, nil
		}
		return nil, false, &BackendError{Op: "read", Err: fmt.Errorf("object open failed: %w", err)}
	}
	defer file.Close()
	if info, err := file.Stat(); err != nil {
		return nil, false, &BackendError{Op: "read", Err: fmt.Errorf("object stat failed: %w", err)}
	} else if !info.Mode().IsRegular() {
		return nil, false, &BackendError{Op: "read", Err: errors.New("object is not a regular file")}
	}
	var out bytes.Buffer
	n, err := io.CopyN(&out, file, readLimit(b.maxBytes))
	if err != nil && !errors.Is(err, io.EOF) {
		return nil, false, &BackendError{Op: "read", Err: fmt.Errorf("object read failed: %w", err)}
	}
	if n > int64(b.maxBytes) {
		// Size is the witnessed capped count (max+1), not the true
		// length: learning the true length would require an
		// unbounded read, defeating the bound.
		return nil, false, &ObjectTooLarge{Size: int(n), Max: b.maxBytes}
	}
	return out.Bytes(), true, nil
}

// readLimit is max+1 saturated so maxBytes=MaxInt cannot overflow the
// copy bound into a silent empty read.
func readLimit(maxBytes int) int64 {
	const maxInt64 = int64(^uint64(0) >> 1)
	if uint64(maxBytes) >= uint64(maxInt64) {
		return maxInt64
	}
	return int64(maxBytes) + 1
}

// Read returns a copy of the stored bytes, *MissingObject for absent
// addresses, or a typed refusal.
func (b *FileBackend) Read(address Digest) ([]byte, error) {
	root, err := b.liveRoot()
	if err != nil {
		return nil, err
	}
	data, found, err := b.readFile(filepath.Join(root, address.Algorithm(), address.Hex()))
	if err != nil {
		return nil, err
	}
	if !found {
		return nil, &MissingObject{Address: address}
	}
	return data, nil
}

// PutIfAbsent inserts data without replacing an existing entry and
// returns the actual stored bytes.
func (b *FileBackend) PutIfAbsent(address Digest, data []byte) ([]byte, error) {
	if len(data) > b.maxBytes {
		return nil, &ObjectTooLarge{Size: len(data), Max: b.maxBytes}
	}
	namespace, err := b.namespaceDir(address)
	if err != nil {
		return nil, err
	}
	finalPath := filepath.Join(namespace, address.Hex())
	if existing, found, err := b.readFile(finalPath); err != nil {
		return nil, err
	} else if found {
		return existing, nil
	}
	for range stageAttempts {
		b.mu.Lock()
		b.counter++
		next := b.counter
		b.mu.Unlock()
		staged := filepath.Join(namespace, ".pending-"+strconv.FormatUint(next, 10))
		stagedFile, err := os.OpenFile(staged, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o666)
		if err != nil {
			if errors.Is(err, os.ErrExist) {
				continue
			}
			return nil, &BackendError{Op: "put_if_absent", Err: fmt.Errorf("object staging failed: %w", err)}
		}
		_, writeErr := stagedFile.Write(data)
		syncErr := stagedFile.Sync()
		closeErr := stagedFile.Close()
		if writeErr != nil || syncErr != nil {
			os.Remove(staged)
			cause := writeErr
			if cause == nil {
				cause = syncErr
			}
			_ = closeErr
			return nil, &BackendError{Op: "put_if_absent", Err: fmt.Errorf("object staging failed: %w", cause)}
		}
		if closeErr != nil {
			os.Remove(staged)
			return nil, &BackendError{Op: "put_if_absent", Err: fmt.Errorf("object staging failed: %w", closeErr)}
		}
		// Shrink the publication race: re-check before linking.
		if raced, found, err := b.readFile(finalPath); err != nil {
			os.Remove(staged)
			return nil, err
		} else if found {
			os.Remove(staged)
			return raced, nil
		}
		if err := os.Link(staged, finalPath); err != nil {
			if errors.Is(err, os.ErrExist) {
				os.Remove(staged)
				existing, found, readErr := b.readFile(finalPath)
				if readErr != nil {
					return nil, readErr
				}
				if !found {
					return nil, &BackendError{Op: "put_if_absent", Err: errors.New("published object vanished")}
				}
				return existing, nil
			}
			os.Remove(staged)
			return nil, &BackendError{Op: "put_if_absent", Err: fmt.Errorf("object publication failed: %w", err)}
		}
		os.Remove(staged)
		owned := make([]byte, len(data))
		copy(owned, data)
		return owned, nil
	}
	return nil, &BackendError{Op: "put_if_absent", Err: errors.New("could not stage object after 64 attempts")}
}

// OpenError codes for backend-profile selection failures.
const (
	// OpenUnknownProfile names a profile this lane does not expose.
	OpenUnknownProfile = "unknown-profile"
	// OpenMissingArg reports a required selection argument not supplied.
	OpenMissingArg = "missing-arg"
	// OpenBindFailed reports the selected backend refusing to bind.
	OpenBindFailed = "bind"
)

// OpenError reports a backend-profile selection failure. Bind failures
// retain the backend cause.
type OpenError struct {
	Code    string
	Message string
	Cause   error
}

func (e *OpenError) Error() string { return "cas02: open backend: " + e.Message }

// Unwrap returns the retained bind cause, if any.
func (e *OpenError) Unwrap() error { return e.Cause }

// OpenBackend returns an ObjectBackend for a profile without touching
// backends. Profiles are `memory`, `file` and `auto` (this host's file
// backend). The `linux`/`macos` names are rejected with direction: this
// lane exposes one portable file backend, not per-host profiles.
func OpenBackend(profile, root string, maxBytes int) (ObjectBackend, error) {
	switch profile {
	case "memory":
		return NewMemoryBackend(), nil
	case "file", "auto":
		if root == "" {
			return nil, &OpenError{Code: OpenMissingArg, Message: "file backend requires an explicit root"}
		}
		if maxBytes == 0 {
			return nil, &OpenError{Code: OpenMissingArg, Message: "file backend requires explicit max_bytes"}
		}
		backend, err := NewFileBackend(root, maxBytes)
		if err != nil {
			return nil, &OpenError{Code: OpenBindFailed, Message: "file backend refused to bind", Cause: err}
		}
		return backend, nil
	case "linux", "macos":
		return nil, &OpenError{
			Code:    OpenUnknownProfile,
			Message: fmt.Sprintf("Go exposes one portable file backend; use \"file\", not %q.", profile),
		}
	default:
		return nil, &OpenError{Code: OpenUnknownProfile, Message: fmt.Sprintf("unknown backend profile: %q.", profile)}
	}
}

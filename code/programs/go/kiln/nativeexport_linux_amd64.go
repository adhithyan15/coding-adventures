//go:build linux && amd64

package main

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"os"
	"syscall"
	"unicode/utf8"
)

// nativeExportDirectory is the explicitly selected command-line adapter, not
// a CAS. The caller owns this initially empty transport directory's lifetime.
// Every output name remains data: the only created leaf names are flat ordinals
// in the sorted receipt's order. No arbitrary caller file is ever removed.
type nativeExportDirectory struct {
	path     string
	root     *os.File
	identity nativeFileIdentity
}

func nativeExportOrdinal(index int) string { return fmt.Sprintf("%06d.blob", index) }

func openNativeExportDirectory(name string, excludedRoots []string) (*nativeExportDirectory, error) {
	if err := validateNativeAbsolutePath(name); err != nil {
		return nil, err
	}
	for _, root := range excludedRoots {
		overlap, err := nativePathsOverlap(name, root)
		if err != nil {
			return nil, err
		}
		if overlap {
			return nil, errors.New("export directory overlaps an excluded root")
		}
	}
	fd, canonical, err := openNativeDirectoryPath(name)
	if err != nil {
		return nil, err
	}
	sink := &nativeExportDirectory{path: canonical, root: os.NewFile(uintptr(fd), canonical)}
	sink.identity, err = nativeIdentityForFD(fd)
	if err == nil {
		err = sink.checkEmpty()
	}
	if err != nil {
		return nil, errors.Join(err, sink.Close())
	}
	return sink, nil
}

func (s *nativeExportDirectory) Close() error {
	if s.root == nil {
		return nil
	}
	root := s.root
	s.root = nil
	return root.Close()
}

func (s *nativeExportDirectory) checkStable() error {
	if s.root == nil {
		return errors.New("export directory binding is closed")
	}
	held, err := nativeIdentityForFD(int(s.root.Fd()))
	if err != nil {
		return err
	}
	if held != s.identity {
		return errors.New("held export directory identity changed")
	}
	return compareNativeDirectoryPath(s.path, s.identity)
}

func (s *nativeExportDirectory) checkEmpty() error {
	if err := s.checkStable(); err != nil {
		return err
	}
	// Open "." through the held root to obtain a separate directory stream.
	// dup would share its directory offset; that could incorrectly skip a late
	// entry on the second emptiness check. One name is enough to refuse, so
	// hostile directory size cannot dictate host allocation.
	fd, err := syscall.Openat(int(s.root.Fd()), ".", syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return err
	}
	dir := os.NewFile(uintptr(fd), ".")
	names, readErr := dir.Readdirnames(1)
	closeErr := dir.Close()
	if len(names) != 0 {
		return errors.Join(errors.New("export directory is not empty"), closeErr)
	}
	if readErr != nil && !errors.Is(readErr, io.EOF) {
		return errors.Join(readErr, closeErr)
	}
	return closeErr
}

func validateNativeDelivery(products []nativeOutputProduct) error {
	if len(products) > maxNativeDeclaredOutputs {
		return errors.New("too many exported products")
	}
	total := int64(0)
	for index, item := range products {
		if item.Name == "" || !utf8.ValidString(item.Name) || len(item.Name) > maxNativeOutputPathBytes || (index > 0 && products[index-1].Name >= item.Name) {
			return errors.New("export product names must be bounded, unique and sorted")
		}
		if item.Size < 0 || item.Size > maxNativeOutputBytes || item.Size > maxNativeOutputTotalBytes-total {
			return errors.New("export product size exceeds its bounds")
		}
		if len(item.SHA256) != 64 || !nativeLowerHex(item.SHA256) || item.Reader == nil {
			return errors.New("invalid export product identity or reader")
		}
		total += item.Size
	}
	return nil
}

func (s *nativeExportDirectory) Deliver(products []nativeOutputProduct) (retErr error) {
	// Closing the held directory is part of successful delivery, before the
	// coordinator can publish a receipt. The outer application also defers
	// Close for every prepublication failure, where Deliver is never called.
	defer func() { retErr = errors.Join(retErr, s.Close()) }()
	if err := validateNativeDelivery(products); err != nil {
		return err
	}
	if err := s.checkEmpty(); err != nil {
		return err
	}
	for index, item := range products {
		if err := s.checkStable(); err != nil {
			return err
		}
		fd, err := syscall.Openat(int(s.root.Fd()), nativeExportOrdinal(index), syscall.O_WRONLY|syscall.O_CREAT|syscall.O_EXCL|syscall.O_NOFOLLOW|syscall.O_CLOEXEC|syscall.O_NONBLOCK, 0o600)
		if err != nil {
			return err
		}
		file := os.NewFile(uintptr(fd), nativeExportOrdinal(index))
		if err := writeNativeExportProduct(file, item); err != nil {
			return err
		}
	}
	return s.checkStable()
}

// writeNativeExportProduct needs only an explicitly supplied writer and reader.
// The native adapter opens the exclusive regular file; tests inject a writer
// that refuses, short-writes or fails close. A fixed-size buffer avoids adding
// an artifact-sized allocation to the already bounded retained build bundle.
func writeNativeExportProduct(dst io.WriteCloser, item nativeOutputProduct) (retErr error) {
	defer func() { retErr = errors.Join(retErr, dst.Close()) }()
	hash := sha256.New()
	var chunk [32 << 10]byte
	remaining := item.Size
	for remaining > 0 {
		count := int64(len(chunk))
		if remaining < count {
			count = remaining
		}
		n, readErr := io.ReadFull(item.Reader, chunk[:count])
		if n > 0 {
			hash.Write(chunk[:n])
			written, writeErr := dst.Write(chunk[:n])
			if writeErr != nil {
				return writeErr
			}
			if written != n {
				return io.ErrShortWrite
			}
			remaining -= int64(n)
		}
		if readErr != nil {
			return readErr
		}
	}
	var extra [1]byte
	n, err := item.Reader.Read(extra[:])
	if n != 0 || !errors.Is(err, io.EOF) {
		return errors.New("export product reader did not end at its declared size")
	}
	if hex.EncodeToString(hash.Sum(nil)) != item.SHA256 {
		return errors.New("export product bytes do not match their declared digest")
	}
	return nil
}

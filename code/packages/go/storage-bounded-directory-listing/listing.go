// Package storageboundeddirectorylisting collects a bounded directory stream
// into detached, lexically sorted names without materializing an unbounded
// listing slice.
package storageboundeddirectorylisting

import (
	"errors"
	"io"
	"io/fs"
	"reflect"
	"sort"
	"strings"
)

var (
	ErrNilOpenFunc     = errors.New("bounded directory listing: nil open function")
	ErrNilStream       = errors.New("bounded directory listing: nil stream")
	ErrNilEntry        = errors.New("bounded directory listing: nil entry")
	ErrEntryLimit      = errors.New("bounded directory listing: entry limit exceeded")
	ErrReadDirProtocol = errors.New("bounded directory listing: ReadDir exceeded requested batch")
)

// Stream is one owned positive-batch directory stream. The caller transfers
// the stream to Collect whenever OpenFunc returns a nonnil stream, including
// when OpenFunc also returns an error. Collect closes that stream exactly once.
type Stream interface {
	ReadDir(n int) ([]fs.DirEntry, error)
	Close() error
}

// OpenFunc opens one directory stream. It must return a stream whose ReadDir
// method honors each positive requested batch size. Collect fails closed if a
// stream returns more entries than requested.
type OpenFunc func() (Stream, error)

const readDirBatchSize = 128

// Collect reads at most maxEntries directory entries from one owned stream.
// It probes at most one entry past the cap to distinguish exact exhaustion
// from overflow, preserves duplicate names, and returns detached names sorted
// lexically. A zero cap succeeds for an empty stream and refuses its first
// entry. It does not preallocate from maxEntries.
//
// Ordering is: nil opener, open error, nil stream, read protocol violation,
// raw non-EOF read error, admitted nil entry, count overflow, no progress,
// then close error. An open error remains primary even if a stream was
// returned, but that stream is closed once. A positive ReadDir result may
// include io.EOF; its entries are processed before EOF completes the listing.
// A non-EOF read error takes precedence over entries returned in the same
// result. If the stream exceeds the requested batch, ErrReadDirProtocol takes
// precedence over that read error and no returned entry is inspected.
//
// Names are published only after clean EOF and successful Close. The bound is
// on entry count, plus one bounded probe and one requested batch. Individual
// name byte lengths are bounded by the caller's stream/source contract.
// Close is deferred after stream ownership begins, including when ReadDir or
// an admitted entry's Name method panics.
func Collect(open OpenFunc, maxEntries uint64) (names []string, err error) {
	if open == nil {
		return nil, ErrNilOpenFunc
	}
	stream, openErr := open()
	if isNil(stream) {
		if openErr != nil {
			return nil, openErr
		}
		return nil, ErrNilStream
	}
	defer func() {
		closeErr := stream.Close()
		if err != nil {
			names = nil
			return
		}
		if closeErr != nil {
			names = nil
			err = closeErr
		}
	}()
	if openErr != nil {
		return nil, openErr
	}

	names, err = collect(stream, maxEntries)
	if err != nil {
		return nil, err
	}
	sort.Strings(names)
	return names, nil
}

func collect(stream Stream, maxEntries uint64) ([]string, error) {
	names := make([]string, 0)
	var count uint64
	for {
		remaining := maxEntries - count
		request := readDirBatchSize
		if remaining < uint64(readDirBatchSize-1) {
			request = int(remaining) + 1
		}
		entries, readErr := stream.ReadDir(request)
		if len(entries) > request {
			return nil, ErrReadDirProtocol
		}
		if readErr != nil && readErr != io.EOF {
			return nil, readErr
		}
		for _, entry := range entries {
			if count == maxEntries {
				return nil, ErrEntryLimit
			}
			if isNil(entry) {
				return nil, ErrNilEntry
			}
			names = append(names, strings.Clone(entry.Name()))
			count++
		}
		if readErr == io.EOF {
			return names, nil
		}
		if len(entries) == 0 {
			return nil, io.ErrNoProgress
		}
	}
}

func isNil(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	switch reflected.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Ptr, reflect.Slice:
		return reflected.IsNil()
	default:
		return false
	}
}

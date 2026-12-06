package storageleveldbcurrentread

import (
	"bytes"
	"errors"
	"io"
	"os"
	"path/filepath"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldbcurrentpointer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer"
)

type readResult struct {
	count int
	err   error
	data  []byte
}

type observedReader struct {
	results []readResult
	calls   int
	offset  int64
	sizes   []int
}

func (reader *observedReader) ReadAt(destination []byte, offset int64) (int, error) {
	reader.calls++
	reader.offset = offset
	reader.sizes = append(reader.sizes, len(destination))
	result := reader.results[reader.calls-1]
	copy(destination, result.data)
	return result.count, result.err
}

func TestReadValidatesBeforeIOAndUsesOneExactRead(t *testing.T) {
	deviceError := errors.New("device error")
	joinedError := errors.Join(io.EOF, deviceError)
	for _, test := range []struct {
		name     string
		reader   io.ReaderAt
		size     int64
		want     storageleveldbcurrentpointer.Pointer
		wantErr  error
		wantCall int
	}{
		{"nil reader wins", nil, -1, storageleveldbcurrentpointer.Pointer{}, storageexactreadat.ErrNilReader, 0},
		{"negative size", &observedReader{}, -1, storageleveldbcurrentpointer.Pointer{}, ErrNegativeFileSize, 0},
		{"oversize", &observedReader{}, storageleveldbcurrentpointer.MaxPointerBytes + 1, storageleveldbcurrentpointer.Pointer{}, storageleveldbcurrentpointer.ErrTooLarge, 0},
		{"empty malformed", &observedReader{}, 0, storageleveldbcurrentpointer.Pointer{}, storageleveldbcurrentpointer.ErrMalformed, 0},
		{"valid", &observedReader{results: []readResult{{count: len("MANIFEST-000042\n"), data: []byte("MANIFEST-000042\n")}}}, int64(len("MANIFEST-000042\n")), storageleveldbcurrentpointer.Pointer{Name: "MANIFEST-000042", Number: 42}, nil, 1},
		{"full exact EOF accepted", &observedReader{results: []readResult{{count: len("MANIFEST-1\n"), err: io.EOF, data: []byte("MANIFEST-1\n")}}}, int64(len("MANIFEST-1\n")), storageleveldbcurrentpointer.Pointer{Name: "MANIFEST-1", Number: 1}, nil, 1},
		{"device error identity", &observedReader{results: []readResult{{count: 2, err: deviceError}}}, 3, storageleveldbcurrentpointer.Pointer{}, deviceError, 1},
		{"full joined EOF and device error", &observedReader{results: []readResult{{count: 11, err: joinedError, data: []byte("MANIFEST-1\n")}}}, 11, storageleveldbcurrentpointer.Pointer{}, joinedError, 1},
		{"short nil error", &observedReader{results: []readResult{{count: 2}}}, 3, storageleveldbcurrentpointer.Pointer{}, storageexactreadat.ErrShortRead, 1},
		{"impossible count", &observedReader{results: []readResult{{count: 4}}}, 3, storageleveldbcurrentpointer.Pointer{}, storageexactreadat.ErrInvalidReadSize, 1},
		{"malformed after read", &observedReader{results: []readResult{{count: 4, data: []byte("bad\n")}}}, 4, storageleveldbcurrentpointer.Pointer{}, storageleveldbcurrentpointer.ErrMalformed, 1},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Read(test.reader, test.size)
			if err != test.wantErr || got != test.want {
				t.Fatalf("Read = %#v, %v; want %#v, %v", got, err, test.want, test.wantErr)
			}
			if observed, ok := test.reader.(*observedReader); ok {
				if observed.calls != test.wantCall {
					t.Fatalf("calls = %d; want %d", observed.calls, test.wantCall)
				}
				if test.wantCall != 0 && (observed.offset != 0 || len(observed.sizes) != 1 || observed.sizes[0] != int(test.size)) {
					t.Fatalf("read trace offset=%d sizes=%v", observed.offset, observed.sizes)
				}
			}
		})
	}
}

func TestReadPreservesSpellingAndOwnsName(t *testing.T) {
	input := []byte("MANIFEST-000000000000000000000000000000000000000000000000000001\n")
	reader := &observedReader{results: []readResult{{count: len(input), data: input}}}
	wantName := string(input[:len(input)-1])
	got, err := Read(reader, int64(len(input)))
	if err != nil || got.Name != wantName || got.Number != 1 {
		t.Fatalf("Read = %#v, %v", got, err)
	}
	for index := range input {
		input[index] ^= 0xff
	}
	if got.Name != wantName {
		t.Fatal("returned descriptor name aliases read buffer")
	}
}

func TestReadRealCurrentFiles(t *testing.T) {
	for _, content := range [][]byte{
		[]byte("MANIFEST-000001\n"),
		[]byte("MANIFEST-000000000000000000000000000000000000000000000000000001\n"),
	} {
		path := filepath.Join(t.TempDir(), "CURRENT")
		if err := os.WriteFile(path, content, 0o600); err != nil {
			t.Fatal(err)
		}
		file, err := os.Open(path)
		if err != nil {
			t.Fatal(err)
		}
		info, err := file.Stat()
		if err != nil {
			t.Fatal(err)
		}
		got, readErr := Read(file, info.Size())
		closeErr := file.Close()
		if readErr != nil || closeErr != nil {
			t.Fatalf("Read/Close = %v/%v", readErr, closeErr)
		}
		if got.Name != string(bytes.TrimSuffix(content, []byte{'\n'})) || got.Number != 1 {
			t.Fatalf("real file pointer = %#v", got)
		}
	}
}

func FuzzRead(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("MANIFEST-1\n"), []byte("MANIFEST-0\n"), []byte("CURRENT\n"),
		[]byte("MANIFEST-18446744073709551615\n"), []byte("MANIFEST-18446744073709551616\n"),
		bytes.Repeat([]byte{'x'}, storageleveldbcurrentpointer.MaxPointerBytes+1),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, content []byte) {
		got, err := Read(bytes.NewReader(content), int64(len(content)))
		if err != nil {
			if got != (storageleveldbcurrentpointer.Pointer{}) ||
				(err != storageleveldbcurrentpointer.ErrTooLarge && err != storageleveldbcurrentpointer.ErrMalformed && err != storageleveldbcurrentpointer.ErrInvalidDescriptorNumber) {
				t.Fatalf("Read refusal = %#v, %v", got, err)
			}
			return
		}
		if got.Number == 0 {
			t.Fatalf("admitted zero descriptor: %#v", got)
		}
	})
}

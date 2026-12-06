package storageexactwriteat

import (
	"errors"
	"io"
	"math"
	"testing"
)

type writerResult struct {
	n     int
	err   error
	calls int
	off   int64
	data  []byte
}

func (w *writerResult) WriteAt(data []byte, offset int64) (int, error) {
	w.calls++
	w.off = offset
	w.data = data
	return w.n, w.err
}

type typedNilWriter struct{ called bool }

func (w *typedNilWriter) WriteAt([]byte, int64) (int, error) {
	if w == nil {
		return 0, errTypedNilCalled
	}
	w.called = true
	return 0, nil
}

var errTypedNilCalled = errors.New("typed nil method called")

func TestWriteCountErrorMatrix(t *testing.T) {
	deviceErr := errors.New("device fault")
	source := []byte("four")
	cases := []struct {
		name string
		n    int
		err  error
		want error
	}{
		{"full nil", 4, nil, nil},
		{"short nil", 3, nil, ErrShortWrite},
		{"zero nil", 0, nil, ErrShortWrite},
		{"negative count with fault", -1, deviceErr, ErrInvalidWriteSize},
		{"large count with fault", 5, deviceErr, ErrInvalidWriteSize},
		{"short count with fault", 2, deviceErr, deviceErr},
		{"zero count with fault", 0, deviceErr, deviceErr},
		{"full count with fault", 4, deviceErr, deviceErr},
		{"full count with EOF", 4, io.EOF, io.EOF},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			writer := &writerResult{n: tc.n, err: tc.err}
			err := Write(writer, source, 17)
			if err != tc.want {
				t.Fatalf("Write() error = %v, want exact %v", err, tc.want)
			}
			if writer.calls != 1 || writer.off != 17 || len(writer.data) != len(source) {
				t.Fatalf("WriteAt trace calls=%d offset=%d source=%q", writer.calls, writer.off, writer.data)
			}
		})
	}
}

func TestWriteValidatesRangeBeforeDispatch(t *testing.T) {
	writer := &writerResult{n: 1}
	cases := []struct {
		name   string
		source []byte
		offset int64
		want   error
	}{
		{"negative offset", []byte{1}, -1, ErrNegativeOffset},
		{"overflow", []byte{1}, math.MaxInt64, ErrOffsetOverflow},
		{"nil writer before range", []byte{1}, -1, ErrNilWriter},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			var target io.WriterAt = writer
			if tc.name == "nil writer before range" {
				target = nil
			}
			before := writer.calls
			if err := Write(target, tc.source, tc.offset); err != tc.want {
				t.Fatalf("Write() error = %v, want %v", err, tc.want)
			}
			if writer.calls != before {
				t.Fatalf("invalid range performed a write: %d -> %d", before, writer.calls)
			}
		})
	}
	if err := Write(writer, nil, math.MaxInt64); err != nil {
		t.Fatalf("empty write at maximum valid offset = %v", err)
	}
	if writer.calls != 0 {
		t.Fatalf("empty write called WriterAt %d times", writer.calls)
	}
}

func TestWritePreservesWriterErrorAndBorrowedBytes(t *testing.T) {
	source := []byte{0, 0xff, 7}
	writer := &writerResult{n: len(source)}
	if err := Write(writer, source, 9); err != nil {
		t.Fatal(err)
	}
	if len(writer.data) != len(source) || &writer.data[0] != &source[0] {
		t.Fatal("WriteAt did not receive the supplied borrowed source")
	}
	source[0] = 42
	if writer.data[0] != 42 {
		t.Fatal("test writer did not observe source mutation")
	}
}

func TestWriteTypedNilFollowsMethodBehavior(t *testing.T) {
	var writer *typedNilWriter
	var target io.WriterAt = writer
	if err := Write(target, []byte{1}, 0); err != errTypedNilCalled {
		t.Fatalf("typed nil writer error = %v, want exact method error", err)
	}
}

func FuzzWrite(F *testing.F) {
	F.Add([]byte{1, 2, 3}, uint64(0))
	F.Add([]byte{0xff}, uint64(math.MaxInt64))
	F.Add([]byte{}, uint64(math.MaxInt64))
	F.Fuzz(func(t *testing.T, source []byte, rawOffset uint64) {
		if len(source) > 2048 {
			t.Skip()
		}
		offset := int64(rawOffset & math.MaxInt64)
		writer := &writerResult{n: len(source)}
		err := Write(writer, source, offset)
		if len(source) == 0 {
			if err != nil || writer.calls != 0 {
				t.Fatalf("empty write = %v, calls %d", err, writer.calls)
			}
			return
		}
		if uint64(len(source)) > uint64(math.MaxInt64-offset) {
			if err != ErrOffsetOverflow || writer.calls != 0 {
				t.Fatalf("overflow = %v, calls %d", err, writer.calls)
			}
			return
		}
		if err != nil || writer.calls != 1 || writer.off != offset {
			t.Fatalf("valid write = %v, calls %d, offset %d", err, writer.calls, writer.off)
		}
	})
}

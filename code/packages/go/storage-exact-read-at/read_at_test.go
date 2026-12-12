package storageexactreadat

import (
	"errors"
	"io"
	"math"
	"testing"
)

type traceReader struct {
	calls   int
	offset  int64
	buffer  []byte
	count   int
	err     error
	changed byte
}

func (r *traceReader) ReadAt(destination []byte, offset int64) (int, error) {
	r.calls++
	r.offset = offset
	r.buffer = destination
	if len(destination) > 0 {
		destination[0] = r.changed
	}
	return r.count, r.err
}

func TestReadCountAndErrorCrossProduct(t *testing.T) {
	deviceFault := errors.New("disk fault")
	wrappedEOF := errors.Join(io.EOF, errors.New("wrapped boundary"))
	joinedEOFFault := errors.Join(io.EOF, deviceFault)
	cases := []struct {
		name      string
		count     int
		readErr   error
		wantError error
	}{
		{"short without error", 2, nil, ErrShortRead},
		{"short EOF", 2, io.EOF, io.EOF},
		{"short wrapped EOF", 2, wrappedEOF, wrappedEOF},
		{"short device fault", 2, deviceFault, deviceFault},
		{"full without error", 4, nil, nil},
		{"full exact EOF", 4, io.EOF, nil},
		{"full wrapped EOF", 4, wrappedEOF, wrappedEOF},
		{"full joined EOF and fault", 4, joinedEOFFault, joinedEOFFault},
		{"full device fault", 4, deviceFault, deviceFault},
		{"negative count before reader error", -1, deviceFault, ErrInvalidReadSize},
		{"excess count before reader error", 5, deviceFault, ErrInvalidReadSize},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			reader := &traceReader{count: tc.count, err: tc.readErr, changed: 0xa5}
			destination := []byte{1, 2, 3, 4}
			err := Read(reader, destination, 123)
			if err != tc.wantError {
				t.Fatalf("error = %v, want exact %v", err, tc.wantError)
			}
			if reader.calls != 1 || reader.offset != 123 || len(reader.buffer) != len(destination) {
				t.Fatalf("trace = calls:%d offset:%d length:%d", reader.calls, reader.offset, len(reader.buffer))
			}
			if len(reader.buffer) > 0 && &reader.buffer[0] != &destination[0] {
				t.Fatal("ReaderAt did not receive the caller's destination")
			}
			if destination[0] != 0xa5 {
				t.Fatal("destination changes from ReaderAt were not retained")
			}
		})
	}
}

func TestReadValidationOrderAndEmptyRanges(t *testing.T) {
	t.Run("nil reader before invalid range", func(t *testing.T) {
		if err := Read(nil, []byte{1}, -1); err != ErrNilReader {
			t.Fatalf("error = %v, want ErrNilReader", err)
		}
	})
	t.Run("negative offset", func(t *testing.T) {
		reader := &traceReader{}
		if err := Read(reader, []byte{1}, -1); err != ErrNegativeOffset || reader.calls != 0 {
			t.Fatalf("error = %v, calls = %d", err, reader.calls)
		}
	})
	t.Run("exclusive end overflow", func(t *testing.T) {
		reader := &traceReader{}
		if err := Read(reader, []byte{1}, math.MaxInt64); err != ErrOffsetOverflow || reader.calls != 0 {
			t.Fatalf("error = %v, calls = %d", err, reader.calls)
		}
	})
	t.Run("exact maximum end is representable", func(t *testing.T) {
		reader := &traceReader{count: 1}
		destination := []byte{0}
		if err := Read(reader, destination, math.MaxInt64-1); err != nil || reader.calls != 1 {
			t.Fatalf("error = %v, calls = %d", err, reader.calls)
		}
	})
	t.Run("empty at maximum offset", func(t *testing.T) {
		reader := &traceReader{}
		if err := Read(reader, nil, math.MaxInt64); err != nil || reader.calls != 0 {
			t.Fatalf("error = %v, calls = %d", err, reader.calls)
		}
	})
	t.Run("empty nil reader still refuses", func(t *testing.T) {
		if err := Read(nil, nil, 0); err != ErrNilReader {
			t.Fatalf("error = %v, want ErrNilReader", err)
		}
	})
}

func TestCallsAreIndependentAndUseEachDestination(t *testing.T) {
	reader := &traceReader{count: 2, changed: 0x5a}
	first := []byte{0, 0}
	second := []byte{0, 0}
	if err := Read(reader, first, 40); err != nil {
		t.Fatal(err)
	}
	if err := Read(reader, second, 80); err != nil {
		t.Fatal(err)
	}
	if reader.calls != 2 || reader.offset != 80 || &reader.buffer[0] != &second[0] {
		t.Fatalf("second call trace: calls:%d offset:%d", reader.calls, reader.offset)
	}
	if first[0] != 0x5a || second[0] != 0x5a {
		t.Fatalf("destinations = %x and %x", first, second)
	}
}

func TestReadSuccessAllocatesNothing(t *testing.T) {
	reader := &traceReader{count: 4}
	destination := make([]byte, 4)
	allocations := testing.AllocsPerRun(1_000, func() {
		if err := Read(reader, destination, 100); err != nil {
			panic(err)
		}
	})
	if allocations != 0 {
		t.Fatalf("Read allocated %v objects", allocations)
	}
}

func FuzzReadRangeAndSingleCall(f *testing.F) {
	f.Add(int64(0), uint8(4), int16(4), uint8(0))
	f.Add(int64(math.MaxInt64), uint8(1), int16(1), uint8(1))
	f.Add(int64(-1), uint8(2), int16(-1), uint8(2))
	f.Fuzz(func(t *testing.T, offset int64, size uint8, count int16, errorMode uint8) {
		if size > 64 {
			size %= 64
		}
		destination := make([]byte, int(size))
		var readErr error
		switch errorMode % 4 {
		case 1:
			readErr = io.EOF
		case 2:
			readErr = errors.New("fuzz fault")
		case 3:
			readErr = errors.Join(io.EOF, errors.New("fuzz joined fault"))
		}
		reader := &traceReader{count: int(count), err: readErr}
		err := Read(reader, destination, offset)
		validRange := offset >= 0 && int64(len(destination)) <= math.MaxInt64-offset
		if offset < 0 {
			if err != ErrNegativeOffset || reader.calls != 0 {
				t.Fatalf("negative range: %v calls %d", err, reader.calls)
			}
			return
		}
		if !validRange {
			if err != ErrOffsetOverflow || reader.calls != 0 {
				t.Fatalf("overflow range: %v calls %d", err, reader.calls)
			}
			return
		}
		if len(destination) == 0 {
			if err != nil || reader.calls != 0 {
				t.Fatalf("empty range: %v calls %d", err, reader.calls)
			}
			return
		}
		if reader.calls != 1 {
			t.Fatalf("valid nonempty range made %d calls", reader.calls)
		}
	})
}

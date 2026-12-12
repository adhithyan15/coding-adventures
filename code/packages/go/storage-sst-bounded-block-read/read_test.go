package storagesstboundedblockread

import (
	"bytes"
	"errors"
	"io"
	"math"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
)

type readCall struct {
	offset int64
	length int
	calls  int
	data   []byte
	count  int
	err    error
}

func (r *readCall) ReadAt(p []byte, off int64) (int, error) {
	r.calls++
	r.offset = off
	r.length = len(p)
	if r.data != nil {
		n := copy(p, r.data)
		return n, r.err
	}
	return r.count, r.err
}

func TestReadExactExtentAndDetachedPayload(t *testing.T) {
	frame, err := storagesstblocktrailer.Encode([]byte("payload"))
	if err != nil {
		t.Fatal(err)
	}
	file := append([]byte("prefix!"), frame...)
	file = append(file, []byte("outside")...)
	reader := bytes.NewReader(file)
	got, err := Read(reader, storagesstblockhandle.Handle{Offset: 7, Size: 7}, int64(7+len(frame)))
	if err != nil || !bytes.Equal(got, []byte("payload")) {
		t.Fatalf("Read() = %q, %v", got, err)
	}
	file[7] ^= 0xff
	if string(got) != "payload" {
		t.Fatal("returned payload aliases the file buffer")
	}
}

func TestReadOneExactCallAtEOF(t *testing.T) {
	frame, err := storagesstblocktrailer.Encode([]byte("edge"))
	if err != nil {
		t.Fatal(err)
	}
	reader := &readCall{data: frame, err: io.EOF}
	got, err := Read(reader, storagesstblockhandle.Handle{Offset: 12, Size: 4}, 12+int64(len(frame)))
	if err != nil || string(got) != "edge" {
		t.Fatalf("Read() = %q, %v", got, err)
	}
	if reader.calls != 1 || reader.offset != 12 || reader.length != len(frame) {
		t.Fatalf("read trace = calls:%d offset:%d length:%d", reader.calls, reader.offset, reader.length)
	}
}

func TestReadLargeSignedOffsetWithoutNarrowing(t *testing.T) {
	frame, err := storagesstblocktrailer.Encode([]byte("edge"))
	if err != nil {
		t.Fatal(err)
	}
	offset := int64(math.MaxInt64 - int64(len(frame)))
	reader := &readCall{data: frame}
	got, err := Read(reader, storagesstblockhandle.Handle{Offset: uint64(offset), Size: 4}, math.MaxInt64)
	if err != nil || string(got) != "edge" {
		t.Fatalf("Read() = %q, %v", got, err)
	}
	if reader.calls != 1 || reader.offset != offset || reader.length != len(frame) {
		t.Fatalf("large-offset trace = calls:%d offset:%d length:%d", reader.calls, reader.offset, reader.length)
	}
}

func TestReadFaultsReturnNoPartialBytes(t *testing.T) {
	fault := errors.New("device read fault")
	cases := []struct {
		name   string
		reader *readCall
		want   error
	}{
		{"short nil", &readCall{count: 2}, ErrShortRead},
		{"short EOF", &readCall{count: 2, err: io.EOF}, io.EOF},
		{"short fault", &readCall{count: 2, err: fault}, fault},
		{"full fault", &readCall{data: []byte("123456789"), err: fault}, fault},
		{"invalid count", &readCall{count: 10}, ErrInvalidReadSize},
	}
	joined := errors.Join(io.EOF, fault)
	cases = append(cases, struct {
		name   string
		reader *readCall
		want   error
	}{"full EOF plus device fault", &readCall{data: []byte("123456789"), err: joined}, joined})
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Read(tc.reader, storagesstblockhandle.Handle{Offset: 0, Size: 4}, 9)
			if err != tc.want {
				t.Fatalf("error = %v, want exact error %v", err, tc.want)
			}
			if got != nil {
				t.Fatalf("failed read returned bytes %q", got)
			}
			if tc.reader.calls != 1 {
				t.Fatalf("ReadAt calls = %d, want one", tc.reader.calls)
			}
		})
	}
}

func TestReadPreflightAndDecodeErrors(t *testing.T) {
	if ErrNilReader != storageexactreadat.ErrNilReader || ErrShortRead != storageexactreadat.ErrShortRead || ErrInvalidReadSize != storageexactreadat.ErrInvalidReadSize {
		t.Fatal("public sentinels are not identical to storage-exact-read-at sentinels")
	}
	t.Run("nil reader", func(t *testing.T) {
		got, err := Read(nil, storagesstblockhandle.Handle{}, 5)
		if !errors.Is(err, ErrNilReader) || got != nil {
			t.Fatalf("Read(nil) = %v, %v", got, err)
		}
	})
	t.Run("invalid extent makes no read", func(t *testing.T) {
		reader := &readCall{data: make([]byte, 10)}
		got, err := Read(reader, storagesstblockhandle.Handle{Offset: 4, Size: 4}, 5)
		if !errors.Is(err, storagesstblockextent.ErrOutsideRegion) || got != nil || reader.calls != 0 {
			t.Fatalf("preflight = %v, %v, calls %d", got, err, reader.calls)
		}
	})
	for _, tc := range []struct {
		name  string
		frame []byte
		want  error
	}{
		{"bad type", []byte{1, 2, 0, 0, 1, 1, 0, 0, 0}, storagesstblocktrailer.ErrUnsupportedType},
		{"bad checksum", []byte{1, 2, 0, 0, 0, 1, 0, 0, 0}, storagesstblocktrailer.ErrChecksumMismatch},
	} {
		t.Run(tc.name, func(t *testing.T) {
			reader := &readCall{data: tc.frame}
			got, err := Read(reader, storagesstblockhandle.Handle{Offset: 0, Size: 4}, 9)
			if !errors.Is(err, tc.want) || got != nil {
				t.Fatalf("decode = %v, %v", got, err)
			}
		})
	}
}

func FuzzReadReturnsOnlyValidatedOwnedPayload(f *testing.F) {
	f.Add([]byte("a valid frame"), uint64(0), uint64(13), int64(18))
	f.Add([]byte{}, uint64(0), uint64(0), int64(5))
	f.Fuzz(func(t *testing.T, frame []byte, offset, size uint64, regionEnd int64) {
		if len(frame) > storagesstblocktrailer.MaxPayloadBytes+5 {
			frame = frame[:storagesstblocktrailer.MaxPayloadBytes+5]
		}
		reader := bytes.NewReader(frame)
		payload, err := Read(reader, storagesstblockhandle.Handle{Offset: offset, Size: size}, regionEnd)
		if err != nil && payload != nil {
			t.Fatalf("failure returned partial payload %q", payload)
		}
	})
}

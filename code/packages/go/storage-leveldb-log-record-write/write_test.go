package storageleveldblogrecordwrite

import (
	"bytes"
	"encoding/binary"
	"errors"
	"hash/crc32"
	"io"
	"math"
	"math/bits"
	"os"
	"testing"

	storageexactwriteat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

const referenceMaskDelta uint32 = 0xa282ead8

type writeCall struct {
	offset int64
	data   []byte
}

type recordingWriter struct {
	base      int64
	image     []byte
	calls     []writeCall
	failAt    int
	failCount int
	failError error
}

func (writer *recordingWriter) WriteAt(data []byte, offset int64) (int, error) {
	writer.calls = append(writer.calls, writeCall{offset: offset, data: bytes.Clone(data)})
	n := len(data)
	var err error
	if len(writer.calls) == writer.failAt {
		n, err = writer.failCount, writer.failError
	}
	if n >= 0 && n <= len(data) && offset >= writer.base {
		start := offset - writer.base
		if start <= int64(len(writer.image)) && int64(n) <= int64(len(writer.image))-start {
			copy(writer.image[int(start):int(start)+n], data[:n])
		}
	}
	return n, err
}

var errDevice = errors.New("device refusal")

func TestAppendAllStartingRemaindersAgainstIndependentWireWriter(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	for remainder := int64(0); remainder < block; remainder++ {
		offset := 2*block + remainder
		payload := []byte{byte(remainder), byte(remainder >> 8), 0xa7}
		assertAppendMatchesReference(t, offset, payload)
	}
}

func TestAppendEmptySplitAndTrailerPaddingCases(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	cases := []struct {
		name    string
		offset  int64
		payload []byte
	}{
		{"empty-nil", 0, nil},
		{"empty-nonnil", 5, []byte{}},
		{"one-byte-trailer", block - 1, []byte("x")},
		{"six-byte-trailer", block - 6, []byte("x")},
		{"seven-byte-header", block - storageleveldblogfragment.HeaderBytes, []byte("x")},
		{"exact-block-full", block - storageleveldblogfragment.MaxPayloadBytes - storageleveldblogfragment.HeaderBytes, bytes.Repeat([]byte{0x11}, storageleveldblogfragment.MaxPayloadBytes)},
		{"first-then-last", block - storageleveldblogfragment.HeaderBytes, bytes.Repeat([]byte{0x42}, storageleveldblogfragment.MaxPayloadBytes+1)},
		{"multiple-blocks", 10, bytes.Repeat([]byte{0xd3}, 2*storageleveldblogfragment.MaxPayloadBytes+9)},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) { assertAppendMatchesReference(t, test.offset, test.payload) })
	}
}

func TestAppendPlansBeforeAnyWriteAndNilWriterPrecedence(t *testing.T) {
	if end, err := Append(nil, -1, nil); end != 0 || err != storageexactwriteat.ErrNilWriter {
		t.Fatalf("nil writer precedence = (%d,%v)", end, err)
	}
	for _, input := range [][2]int64{{-1, 0}, {math.MaxInt64 - 1, 0}, {math.MaxInt64 - 8, 2}} {
		writer := &recordingWriter{base: input[0], image: make([]byte, 64)}
		end, err := Append(writer, input[0], make([]byte, int(input[1])))
		if err == nil || end != 0 || len(writer.calls) != 0 {
			t.Errorf("Append(%d,%d)=(%d,%v), calls=%d", input[0], input[1], end, err, len(writer.calls))
		}
	}
	var nilReceiver *typedNilWriter
	if end, err := Append(nilReceiver, 0, nil); end != 0 || err != errTypedNil {
		t.Fatalf("typed nil writer = (%d,%v), want its method error", end, err)
	}
}

func TestAppendStopsAtEveryExactWriteFailureWithExactPrefix(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	offset := block - 3
	payload := bytes.Repeat([]byte{0x6c}, storageleveldblogfragment.MaxPayloadBytes+11)
	operations, end := referenceAppend(offset, payload)
	for stage, operation := range operations {
		for _, failure := range []struct {
			name  string
			count func(int) int
			err   error
			want  error
		}{
			{"partial-with-error", func(n int) int { return n / 2 }, errDevice, errDevice},
			{"full-count-with-error", func(n int) int { return n }, errDevice, errDevice},
			{"short-without-error", func(n int) int { return n - 1 }, nil, storageexactwriteat.ErrShortWrite},
			{"negative-count", func(int) int { return -1 }, nil, storageexactwriteat.ErrInvalidWriteSize},
			{"oversized-count", func(n int) int { return n + 1 }, nil, storageexactwriteat.ErrInvalidWriteSize},
		} {
			t.Run(failure.name+"-"+itoa(stage+1), func(t *testing.T) {
				writer := &recordingWriter{base: offset, image: make([]byte, int(end-offset)), failAt: stage + 1, failCount: failure.count(len(operation.data)), failError: failure.err}
				gotEnd, err := Append(writer, offset, payload)
				if err != failure.want || gotEnd != 0 || len(writer.calls) != stage+1 {
					t.Fatalf("Append refusal=(%d,%v), calls=%d want err=%v calls=%d", gotEnd, err, len(writer.calls), failure.want, stage+1)
				}
				wantPrefix := make([]byte, len(writer.image))
				for index := 0; index < stage; index++ {
					copyAt(wantPrefix, offset, operations[index])
				}
				if failure.count(len(operation.data)) >= 0 && failure.count(len(operation.data)) <= len(operation.data) {
					prefix := operation
					prefix.data = prefix.data[:failure.count(len(operation.data))]
					copyAt(wantPrefix, offset, prefix)
				}
				if !bytes.Equal(writer.image, wantPrefix) {
					t.Fatalf("persisted prefix differs at stage %d", stage+1)
				}
			})
		}
	}
}

func TestAppendReopensRealFileAtExactExtent(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	offset := block - 4
	payload := bytes.Repeat([]byte("LevelDB"), 6000)
	path := t.TempDir() + "/log"
	file, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	end, err := Append(file, offset, payload)
	if err != nil {
		file.Close()
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	actual, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	operations, wantEnd := referenceAppend(offset, payload)
	want := make([]byte, int(wantEnd))
	for _, operation := range operations {
		copyAt(want, 0, operation)
	}
	if end != wantEnd || !bytes.Equal(actual, want) {
		t.Fatalf("real file end=%d want=%d len=%d expected=%d", end, wantEnd, len(actual), len(want))
	}
}

func TestAppendDoesNotRetainPayload(t *testing.T) {
	payload := []byte("caller-owned data")
	copyPayload := bytes.Clone(payload)
	writer := &recordingWriter{image: make([]byte, 128)}
	if _, err := Append(writer, 0, payload); err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(payload, copyPayload) {
		t.Fatal("Append mutated the caller's payload")
	}
	payload[0] ^= 0xff
	if bytes.Equal(payload, writer.image[:len(payload)]) {
		t.Fatal("output observation unexpectedly aliases caller payload")
	}
}

func FuzzAppendReference(f *testing.F) {
	f.Add(uint16(0), []byte("record"))
	f.Add(uint16(storageleveldblogfragment.BlockBytes-1), []byte("x"))
	f.Add(uint16(storageleveldblogfragment.BlockBytes-7), []byte("two"))
	f.Fuzz(func(t *testing.T, remainder uint16, payload []byte) {
		if len(payload) > 4096 {
			t.Skip()
		}
		offset := int64(remainder % storageleveldblogfragment.BlockBytes)
		assertAppendMatchesReference(t, offset, payload)
	})
}

type typedNilWriter struct{}

var errTypedNil = errors.New("typed nil writer method")

func (*typedNilWriter) WriteAt([]byte, int64) (int, error) { return 0, errTypedNil }

func assertAppendMatchesReference(t *testing.T, offset int64, payload []byte) {
	t.Helper()
	operations, end := referenceAppend(offset, payload)
	writer := &recordingWriter{base: offset, image: make([]byte, int(end-offset))}
	gotEnd, err := Append(writer, offset, payload)
	if err != nil || gotEnd != end {
		t.Fatalf("Append(%d,len=%d)=(%d,%v), want end %d", offset, len(payload), gotEnd, err, end)
	}
	if len(writer.calls) != len(operations) {
		t.Fatalf("Append made %d writes, want %d", len(writer.calls), len(operations))
	}
	wantImage := make([]byte, len(writer.image))
	for i, operation := range operations {
		if writer.calls[i].offset != operation.offset || !bytes.Equal(writer.calls[i].data, operation.data) {
			t.Fatalf("call %d=(offset %d,data %x), want (offset %d,data %x)", i, writer.calls[i].offset, writer.calls[i].data, operation.offset, operation.data)
		}
		copyAt(wantImage, offset, operation)
	}
	if !bytes.Equal(writer.image, wantImage) {
		t.Fatal("persisted bytes differ from independent writer")
	}
}

type referenceOperation struct {
	offset int64
	data   []byte
}

func referenceAppend(offset int64, payload []byte) ([]referenceOperation, int64) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	const header = int64(storageleveldblogfragment.HeaderBytes)
	const capacity = int64(storageleveldblogfragment.MaxPayloadBytes)
	operations := make([]referenceOperation, 0, 8)
	remaining := int64(len(payload))
	payloadOffset := 0
	first := true
	for {
		padding := int64(0)
		space := block - offset%block
		if space < header {
			padding = space
			operations = append(operations, referenceOperation{offset: offset, data: make([]byte, int(padding))})
			offset += padding
			space = block
		}
		available := space - header
		var typ storageleveldblogfragment.Type
		var chunk int64
		if len(payload) == 0 {
			typ = storageleveldblogfragment.Full
		} else if first && remaining <= available {
			typ = storageleveldblogfragment.Full
			chunk = remaining
		} else if first {
			typ = storageleveldblogfragment.First
			chunk = available
		} else if remaining <= capacity {
			typ = storageleveldblogfragment.Last
			chunk = remaining
		} else {
			typ = storageleveldblogfragment.Middle
			chunk = capacity
		}
		frame := independentFrame(typ, payload[payloadOffset:payloadOffset+int(chunk)])
		operations = append(operations, referenceOperation{offset: offset, data: frame})
		payloadOffset += int(chunk)
		remaining -= chunk
		if typ == storageleveldblogfragment.Full || typ == storageleveldblogfragment.Last {
			return operations, offset + int64(len(frame))
		}
		first = false
		offset += space
	}
}

func independentFrame(typ storageleveldblogfragment.Type, payload []byte) []byte {
	frame := make([]byte, storageleveldblogfragment.HeaderBytes+len(payload))
	binary.LittleEndian.PutUint16(frame[4:6], uint16(len(payload)))
	frame[6] = byte(typ)
	copy(frame[storageleveldblogfragment.HeaderBytes:], payload)
	checksumInput := frame[6:]
	checksum := crc32.Checksum(checksumInput, crc32.MakeTable(crc32.Castagnoli))
	masked := bits.RotateLeft32(checksum, 17) + referenceMaskDelta
	binary.LittleEndian.PutUint32(frame[:4], masked)
	return frame
}

func copyAt(destination []byte, base int64, operation referenceOperation) {
	start := operation.offset - base
	copy(destination[int(start):int(start)+len(operation.data)], operation.data)
}

func itoa(value int) string {
	if value < 10 {
		return string(rune('0' + value))
	}
	return string([]byte{byte('0' + value/10), byte('0' + value%10)})
}

var _ io.WriterAt = (*recordingWriter)(nil)

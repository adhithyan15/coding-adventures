package storagebplusrootpage

import (
	"bytes"
	"encoding/binary"
	"errors"
	"hash/crc32"
	"testing"

	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

func TestRootPageExactIndependentFrameAndZeroIdentity(t *testing.T) {
	page, err := Encode(32, 0)
	if err != nil {
		t.Fatal(err)
	}
	want := independentFrame(0)
	if !bytes.Equal(page, want) {
		t.Fatalf("framed bytes differ:\n got %x\nwant %x", page, want)
	}
	root, err := Decode(page)
	if err != nil || root != (Root{Present: true, PageID: 0}) {
		t.Fatalf("page zero lost presence: %#v %v", root, err)
	}
	blank, err := Decode(make([]byte, 32))
	if err != nil || blank != (Root{}) {
		t.Fatalf("blank catalog: %#v %v", blank, err)
	}
}

func TestRootPageMaximumIDAndWidth(t *testing.T) {
	const maxID int64 = 9_007_199_254_740_990
	page, err := Encode(65_536, maxID)
	if err != nil {
		t.Fatal(err)
	}
	if len(page) != 65_536 {
		t.Fatalf("wrong maximum width: %d", len(page))
	}
	root, err := Decode(page)
	if err != nil || root != (Root{Present: true, PageID: maxID}) {
		t.Fatalf("maximum root: %#v %v", root, err)
	}
	if !bytes.Equal(page[32:], make([]byte, len(page)-32)) {
		t.Fatal("encoder did not zero-fill page padding")
	}
}

func TestRootWidthPrecedesIDAndChecksBothInclusiveEnds(t *testing.T) {
	for _, width := range []int64{-1, 31, 65_537} {
		if page, err := Encode(width, -1); page != nil || !errors.Is(err, ErrRootWidth) {
			t.Fatalf("width %d precedence: %x %v", width, page, err)
		}
	}
	for _, width := range []int64{32, 65_536} {
		page, err := Encode(width, 1)
		if err != nil || len(page) != int(width) {
			t.Fatalf("valid endpoint %d: len=%d err=%v", width, len(page), err)
		}
	}
	for _, width := range []int{31, 65_537} {
		if root, err := Decode(make([]byte, width)); !errors.Is(err, ErrRootWidth) || root != (Root{}) {
			t.Fatalf("decode width %d: %#v %v", width, root, err)
		}
	}
}

func TestRootIDAndHeaderErrorsAreZeroValues(t *testing.T) {
	for _, id := range []int64{-1, 9_007_199_254_740_991} {
		if page, err := Encode(32, id); page != nil || !errors.Is(err, ErrRootID) {
			t.Fatalf("bad id %d: %x %v", id, page, err)
		}
	}
	for _, mutate := range []func([]byte){
		func(p []byte) { p[12] ^= 1 },
		func(p []byte) { p[16] = 2 },
		func(p []byte) { p[17] = 1 },
		func(p []byte) { p[19] = 1 },
	} {
		frame := independentFrame(0)
		mutate(frame)
		refreshCRC(frame)
		page := make([]byte, 64)
		copy(page, frame)
		root, err := Decode(page)
		if !errors.Is(err, ErrRootHeader) || root != (Root{}) {
			t.Fatalf("bad frame header returned %#v %v", root, err)
		}
	}
}

func TestRootPreservesOuterFrameErrors(t *testing.T) {
	for _, tc := range []struct {
		at    int
		value byte
		want  error
	}{
		{0, 'X', storagerecordframe.ErrMagic},
		{4, 2, storagerecordframe.ErrVersion},
		{5, 1, storagerecordframe.ErrReserved},
		{8, 8, storagerecordframe.ErrPayloadLength},
	} {
		frame := independentFrame(2)
		frame[tc.at] = tc.value
		refreshCRC(frame)
		root, err := Decode(frame)
		if !errors.Is(err, tc.want) || root != (Root{}) {
			t.Fatalf("outer frame error at %d: %#v %v want %v", tc.at, root, err, tc.want)
		}
	}
}

func TestRootWireRangeAndFrameErrors(t *testing.T) {
	frame := independentFrame(0)
	binary.LittleEndian.PutUint64(frame[20:28], 0)
	refreshCRC(frame)
	page := make([]byte, 32)
	copy(page, frame)
	root, err := Decode(page)
	if !errors.Is(err, ErrRootID) || root != (Root{}) {
		t.Fatalf("zero wire accepted: %#v %v", root, err)
	}
	frame = independentFrame(0)
	binary.LittleEndian.PutUint64(frame[20:28], maximumPageWire+1)
	refreshCRC(frame)
	copy(page, frame)
	root, err = Decode(page)
	if !errors.Is(err, ErrRootID) || root != (Root{}) {
		t.Fatalf("out-of-range wire accepted: %#v %v", root, err)
	}

	frame = independentFrame(0)
	frame[12] ^= 1
	page = make([]byte, 32)
	copy(page, frame)
	root, err = Decode(page)
	if !errors.Is(err, storagerecordframe.ErrChecksum) || root != (Root{}) {
		t.Fatalf("checksum error lost: %#v %v", root, err)
	}
}

func TestRootPaddingCheckedBeforeZeroOrMalformedPrefix(t *testing.T) {
	page := make([]byte, 40)
	page[39] = 1
	root, err := Decode(page)
	if !errors.Is(err, ErrRootPadding) || root != (Root{}) {
		t.Fatalf("nonzero blank padding: %#v %v", root, err)
	}
	page = make([]byte, 40)
	page[0] = 1
	page[39] = 1
	root, err = Decode(page)
	if !errors.Is(err, ErrRootPadding) || root != (Root{}) {
		t.Fatalf("padding did not precede prefix decode: %#v %v", root, err)
	}
}

func TestRootPageInputAndOutputOwnership(t *testing.T) {
	encoded, err := Encode(48, 9)
	if err != nil {
		t.Fatal(err)
	}
	backing := append([]byte{0xa5, 0x5a}, encoded...)
	backing = append(backing, 0x55)
	view := backing[2 : 2+len(encoded)]
	root, err := Decode(view)
	if err != nil || root != (Root{Present: true, PageID: 9}) {
		t.Fatalf("sliced root: %#v %v", root, err)
	}
	view[0] ^= 0xff
	if root != (Root{Present: true, PageID: 9}) {
		t.Fatal("decoded root changed with source view")
	}
	page, err := Encode(48, 11)
	if err != nil {
		t.Fatal(err)
	}
	original := append([]byte(nil), page...)
	if !bytes.Equal(original[:32], independentFrame(11)) || !bytes.Equal(original[32:], make([]byte, 16)) {
		t.Fatal("encoded page differs from independent frame and padding model")
	}
	page[0] ^= 0xff
	if !bytes.Equal(original[:32], independentFrame(11)) {
		t.Fatal("encoded page shared its backing storage")
	}
}

func TestMaximumWireEncodingIsPortable(t *testing.T) {
	const maxID int64 = 9_007_199_254_740_990
	page, err := Encode(32, maxID)
	if err != nil {
		t.Fatal(err)
	}
	wire := binary.LittleEndian.Uint64(page[20:28])
	if wire != 9_007_199_254_740_991 {
		t.Fatalf("wrong max wire: %d", wire)
	}
	if got := binary.LittleEndian.Uint32(page[28:32]); got != independentCRC(page[:28]) {
		t.Fatalf("checksum differs from independent CRC32C: %08x", got)
	}
}

func independentFrame(pageID int64) []byte {
	frame := make([]byte, 32)
	copy(frame[:4], "DBRF")
	frame[4] = 1
	binary.LittleEndian.PutUint32(frame[8:12], 16)
	copy(frame[12:16], "DBRT")
	frame[16] = 1
	binary.LittleEndian.PutUint64(frame[20:28], uint64(pageID)+1)
	binary.LittleEndian.PutUint32(frame[28:32], independentCRC(frame[:28]))
	return frame
}

func independentCRC(data []byte) uint32 {
	return crc32.Checksum(data, crc32.MakeTable(crc32.Castagnoli))
}
func refreshCRC(frame []byte) {
	binary.LittleEndian.PutUint32(frame[28:32], independentCRC(frame[:28]))
}

func TestZeroWireIDMutationWitness(t *testing.T) {
	frame := independentFrame(0)
	binary.LittleEndian.PutUint64(frame[20:28], 0)
	refreshCRC(frame)
	page := make([]byte, 32)
	copy(page, frame)
	root, err := Decode(page)
	if !errors.Is(err, ErrRootID) || root != (Root{}) {
		t.Fatalf("zero wire ID accepted or not typed: %#v %v", root, err)
	}
}

func TestNonzeroPaddingMutationWitness(t *testing.T) {
	page, err := Encode(64, 3)
	if err != nil {
		t.Fatal(err)
	}
	page[63] = 1
	root, err := Decode(page)
	if !errors.Is(err, ErrRootPadding) || root != (Root{}) {
		t.Fatalf("nonzero padding ignored: %#v %v", root, err)
	}
}

func FuzzRootRoundTrip(f *testing.F) {
	f.Add(int64(32), int64(0), byte(0))
	f.Add(int64(64), int64(9), byte(0))
	f.Add(int64(65_536), int64(9_007_199_254_740_990), byte(1))
	f.Add(int64(31), int64(-1), byte(1))
	f.Fuzz(func(t *testing.T, width, id int64, pad byte) {
		page, err := Encode(width, id)
		if width < minimumPageWidth || width > storageMaximumPageBytes {
			if !errors.Is(err, ErrRootWidth) || page != nil {
				t.Fatalf("width disposition %d: %v", width, err)
			}
			return
		}
		if id < 0 || uint64(id) >= maximumPageWire {
			if !errors.Is(err, ErrRootID) || page != nil {
				t.Fatalf("ID disposition %d: %v", id, err)
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		want := Root{Present: true, PageID: id}
		got, err := Decode(page)
		if err != nil || got != want {
			t.Fatalf("round trip got %#v err=%v want %#v", got, err, want)
		}
		if width > frameWidth {
			page[len(page)-1] = pad
			got, err = Decode(page)
			if pad != 0 && (!errors.Is(err, ErrRootPadding) || got != (Root{})) {
				t.Fatalf("padding disposition: %#v %v", got, err)
			}
		}
	})
}

const storageMaximumPageBytes int64 = 65_536

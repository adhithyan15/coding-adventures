package storageleveldblogblockcursor

import (
	"bytes"
	"encoding/binary"
	"errors"
	"hash/crc32"
	"math"
	"math/bits"
	"testing"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

const referenceMaskDelta uint32 = 0xa282ead8

func TestNewValidationOrderZeroAndDetachedObservation(t *testing.T) {
	tooLarge := make([]byte, storageleveldblogfragment.BlockBytes+1)
	if cursor, err := New(-1, tooLarge); cursor.Offset() != 0 || !errors.Is(err, ErrInvalidBlockStart) {
		t.Fatalf("invalid-start precedence=(offset %d, err %v)", cursor.Offset(), err)
	}
	if cursor, err := New(0, tooLarge); cursor.Offset() != 0 || !errors.Is(err, ErrBlockTooLarge) {
		t.Fatalf("oversize=(offset %d, err %v)", cursor.Offset(), err)
	}
	lastAligned := int64(math.MaxInt64) - int64(math.MaxInt64)%storageleveldblogfragment.BlockBytes
	overflowLength := int(math.MaxInt64-lastAligned) + 1
	if cursor, err := New(lastAligned, make([]byte, overflowLength)); cursor.Offset() != 0 || !errors.Is(err, ErrExtentOverflow) {
		t.Fatalf("overflow=(offset %d, err %v)", cursor.Offset(), err)
	}
	if cursor, err := New(1, nil); cursor.Offset() != 0 || !errors.Is(err, ErrInvalidBlockStart) {
		t.Fatalf("unaligned start=(offset %d, err %v)", cursor.Offset(), err)
	}
	zero := Cursor{}
	for range 2 {
		if item, ok, err := zero.Next(); !isZeroItem(item) || ok || err != nil || zero.Offset() != 0 {
			t.Fatalf("zero cursor=(%+v,%v,%v), offset %d", item, ok, err, zero.Offset())
		}
	}

	frame := referenceFrame(storageleveldblogfragment.Full, []byte("detached"))
	input := bytes.Clone(frame)
	cursor, err := New(3*storageleveldblogfragment.BlockBytes, input)
	if err != nil {
		t.Fatal(err)
	}
	input[storageleveldblogfragment.HeaderBytes] ^= 0xff
	item, ok, err := cursor.Next()
	if err != nil || !ok || item.Offset != 3*storageleveldblogfragment.BlockBytes || !bytes.Equal(item.Fragment.Payload, []byte("detached")) {
		t.Fatalf("detached input item=(%+v,%v,%v)", item, ok, err)
	}
	item.Fragment.Payload[0] ^= 0xff
	if cursor.Offset() != 3*storageleveldblogfragment.BlockBytes+int64(len(frame)) {
		t.Fatalf("next offset=%d", cursor.Offset())
	}
}

func TestWalksEveryFragmentTypeAtAbsoluteOffsets(t *testing.T) {
	types := []storageleveldblogfragment.Type{
		storageleveldblogfragment.Full,
		storageleveldblogfragment.First,
		storageleveldblogfragment.Middle,
		storageleveldblogfragment.Last,
	}
	var observed []byte
	wantOffset := int64(7 * storageleveldblogfragment.BlockBytes)
	expected := make([]Item, 0, len(types))
	position := wantOffset
	for index, typ := range types {
		payload := []byte{byte(index), 0xaa, 0x55}
		frame := referenceFrame(typ, payload)
		expected = append(expected, Item{Offset: position, Fragment: storageleveldblogfragment.Fragment{Type: typ, Payload: payload}})
		observed = append(observed, frame...)
		position += int64(len(frame))
	}
	cursor, err := New(wantOffset, observed)
	if err != nil {
		t.Fatal(err)
	}
	for index, want := range expected {
		got, ok, err := cursor.Next()
		if err != nil || !ok || got.Offset != want.Offset || got.Fragment.Type != want.Fragment.Type || !bytes.Equal(got.Fragment.Payload, want.Fragment.Payload) {
			t.Fatalf("item %d=(%+v,%v,%v), want %+v", index, got, ok, err, want)
		}
	}
	for range 2 {
		if item, ok, err := cursor.Next(); !isZeroItem(item) || ok || err != nil || cursor.Offset() != position {
			t.Fatalf("exhaustion=(%+v,%v,%v), offset=%d want=%d", item, ok, err, cursor.Offset(), position)
		}
	}
}

func TestFullBlockConsumesZeroTrailerAndRejectsNonzero(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	for trailer := 1; trailer <= 6; trailer++ {
		payloadLength := block - storageleveldblogfragment.HeaderBytes - trailer
		frame := referenceFrame(storageleveldblogfragment.Full, bytes.Repeat([]byte{0x42}, payloadLength))
		observed := make([]byte, block)
		copy(observed, frame)
		cursor, err := New(2*block, observed)
		if err != nil {
			t.Fatal(err)
		}
		if item, ok, err := cursor.Next(); err != nil || !ok || len(item.Fragment.Payload) != payloadLength {
			t.Fatalf("trailer %d frame=(%+v,%v,%v)", trailer, item, ok, err)
		}
		if item, ok, err := cursor.Next(); !isZeroItem(item) || ok || err != nil || cursor.Offset() != 3*block {
			t.Fatalf("zero trailer %d=(%+v,%v,%v), offset=%d", trailer, item, ok, err, cursor.Offset())
		}
		observed[block-1] = 1
		badCursor, err := New(2*block, observed)
		if err != nil {
			t.Fatal(err)
		}
		if _, ok, err := badCursor.Next(); err != nil || !ok {
			t.Fatalf("trailer %d valid frame=(%v,%v)", trailer, ok, err)
		}
		trailerOffset := int64(2*block + len(frame))
		for repeat := 0; repeat < 2; repeat++ {
			item, ok, err := badCursor.Next()
			if !isZeroItem(item) || ok || !errors.Is(err, ErrNonzeroTrailer) || badCursor.Offset() != trailerOffset {
				t.Fatalf("nonzero trailer %d repeat %d=(%+v,%v,%v), offset=%d", trailer, repeat, item, ok, err, badCursor.Offset())
			}
		}
	}
}

func TestShortObservationsAndZeroTypeSlot(t *testing.T) {
	for length := 1; length < storageleveldblogfragment.HeaderBytes; length++ {
		cursor, err := New(0, make([]byte, length))
		if err != nil {
			t.Fatal(err)
		}
		for repeat := 0; repeat < 2; repeat++ {
			item, ok, err := cursor.Next()
			if !isZeroItem(item) || ok || !errors.Is(err, ErrTruncatedHeader) || cursor.Offset() != 0 {
				t.Fatalf("short header %d repeat %d=(%+v,%v,%v), offset=%d", length, repeat, item, ok, err, cursor.Offset())
			}
		}
	}
	for length := 1; length < storageleveldblogfragment.HeaderBytes; length++ {
		frame := referenceFrame(storageleveldblogfragment.Full, []byte{0xff})
		trailerOffset := len(frame)
		// Keep the chosen tail length explicit by making a short final-block observation.
		short := append(bytes.Clone(frame), make([]byte, length)...)
		cursor, err := New(0, short)
		if err != nil {
			t.Fatal(err)
		}
		if _, ok, err := cursor.Next(); err != nil || !ok {
			t.Fatalf("short trailer preface=(%v,%v)", ok, err)
		}
		if item, ok, err := cursor.Next(); !isZeroItem(item) || ok || !errors.Is(err, ErrTruncatedHeader) || cursor.Offset() != int64(trailerOffset) {
			t.Fatalf("short trailer %d=(%+v,%v,%v) offset=%d", length, item, ok, err, cursor.Offset())
		}
	}

	cursor, err := New(0, make([]byte, storageleveldblogfragment.HeaderBytes))
	if err != nil {
		t.Fatal(err)
	}
	for range 2 {
		item, ok, err := cursor.Next()
		if !isZeroItem(item) || ok || !errors.Is(err, ErrZeroTypeSlot) || cursor.Offset() != 0 {
			t.Fatalf("zero type slot=(%+v,%v,%v), offset=%d", item, ok, err, cursor.Offset())
		}
	}
}

func TestPreservesPhysicalCodecErrorsAndErrorOffset(t *testing.T) {
	badCRC := referenceFrame(storageleveldblogfragment.Full, []byte("bad crc"))
	badCRC[0] ^= 0x80
	after := referenceFrame(storageleveldblogfragment.Last, []byte("must not leak"))
	observed := append(bytes.Clone(badCRC), after...)
	cursor, err := New(5*storageleveldblogfragment.BlockBytes, observed)
	if err != nil {
		t.Fatal(err)
	}
	for repeat := 0; repeat < 2; repeat++ {
		item, ok, err := cursor.Next()
		if !isZeroItem(item) || ok || !errors.Is(err, storageleveldblogfragment.ErrChecksumMismatch) || cursor.Offset() != 5*storageleveldblogfragment.BlockBytes {
			t.Fatalf("CRC refusal repeat %d=(%+v,%v,%v), offset=%d", repeat, item, ok, err, cursor.Offset())
		}
	}

	unknown := referenceFrame(storageleveldblogfragment.Type(9), nil)
	unknownCursor, err := New(0, unknown)
	if err != nil {
		t.Fatal(err)
	}
	if item, ok, err := unknownCursor.Next(); !isZeroItem(item) || ok || !errors.Is(err, storageleveldblogfragment.ErrInvalidType) {
		t.Fatalf("unknown type=(%+v,%v,%v)", item, ok, err)
	}

	boundary := make([]byte, storageleveldblogfragment.BlockBytes)
	first := referenceFrame(storageleveldblogfragment.Full, bytes.Repeat([]byte{1}, storageleveldblogfragment.BlockBytes-2*storageleveldblogfragment.HeaderBytes))
	copy(boundary, first)
	secondPosition := len(first)
	binary.LittleEndian.PutUint16(boundary[secondPosition+4:secondPosition+6], 1)
	boundary[secondPosition+6] = byte(storageleveldblogfragment.Type(0))
	boundaryCursor, err := New(0, boundary)
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := boundaryCursor.Next(); err != nil || !ok {
		t.Fatalf("boundary preface=(%v,%v)", ok, err)
	}
	if item, ok, err := boundaryCursor.Next(); !isZeroItem(item) || ok || !errors.Is(err, storageleveldblogfragment.ErrInvalidBoundary) || boundaryCursor.Offset() != int64(secondPosition) {
		t.Fatalf("boundary refusal=(%+v,%v,%v), offset=%d", item, ok, err, boundaryCursor.Offset())
	}

	shortPayload := referenceFrame(storageleveldblogfragment.Full, []byte("payload"))
	shortCursor, err := New(0, shortPayload[:len(shortPayload)-1])
	if err != nil {
		t.Fatal(err)
	}
	if item, ok, err := shortCursor.Next(); !isZeroItem(item) || ok || !errors.Is(err, storageleveldblogfragment.ErrShortInput) {
		t.Fatalf("short payload=(%+v,%v,%v)", item, ok, err)
	}
}

func TestReplayCursorWalksAllRawTypesAndContinuesAfterUnknown(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	for raw := 0; raw <= 255; raw++ {
		typ := storageleveldblogfragment.Type(raw)
		payload := []byte{byte(raw), 0xaa}
		unknownOrKnown := referenceFrame(typ, payload)
		following := referenceFrame(storageleveldblogfragment.Last, []byte("next"))
		observed := append(bytes.Clone(unknownOrKnown), following...)
		cursor, err := NewForReplay(6*block, observed)
		if err != nil {
			t.Fatal(err)
		}
		item, ok, err := cursor.Next()
		if err != nil || !ok || item.Offset != 6*block || item.Fragment.Type != typ || !bytes.Equal(item.Fragment.Payload, payload) {
			t.Fatalf("raw type %d=(%+v,%v,%v)", raw, item, ok, err)
		}
		strict, err := New(6*block, observed)
		if err != nil {
			t.Fatal(err)
		}
		strictItem, strictOK, strictErr := strict.Next()
		if storageleveldblogfragment.Type(raw) >= storageleveldblogfragment.Full && storageleveldblogfragment.Type(raw) <= storageleveldblogfragment.Last {
			if strictErr != nil || !strictOK || strictItem.Fragment.Type != typ {
				t.Fatalf("strict known type %d=(%+v,%v,%v)", raw, strictItem, strictOK, strictErr)
			}
		} else if !isZeroItem(strictItem) || strictOK || strictErr != storageleveldblogfragment.ErrInvalidType {
			t.Fatalf("strict unknown type %d=(%+v,%v,%v)", raw, strictItem, strictOK, strictErr)
		}
		second, secondOK, secondErr := cursor.Next()
		if secondErr != nil || !secondOK || second.Offset != 6*block+int64(len(unknownOrKnown)) || second.Fragment.Type != storageleveldblogfragment.Last || !bytes.Equal(second.Fragment.Payload, []byte("next")) {
			t.Fatalf("after raw type %d=(%+v,%v,%v)", raw, second, secondOK, secondErr)
		}
	}
}

func TestReplayCursorConsumesAnyShortTrailerButStrictRequiresZero(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	for trailer := 1; trailer <= 6; trailer++ {
		payloadLength := block - storageleveldblogfragment.HeaderBytes - trailer
		frame := referenceFrame(storageleveldblogfragment.Full, bytes.Repeat([]byte{0x34}, payloadLength))
		for _, nonzero := range []bool{false, true} {
			observed := make([]byte, block)
			copy(observed, frame)
			if nonzero {
				observed[block-1] = 0x7f
			}
			replay, err := NewForReplay(0, observed)
			if err != nil {
				t.Fatal(err)
			}
			if _, ok, err := replay.Next(); err != nil || !ok {
				t.Fatalf("trailer=%d nonzero=%v frame=(%v,%v)", trailer, nonzero, ok, err)
			}
			if item, ok, err := replay.Next(); !isZeroItem(item) || ok || err != nil || replay.Offset() != block {
				t.Fatalf("replay trailer=%d nonzero=%v=(%+v,%v,%v) offset=%d", trailer, nonzero, item, ok, err, replay.Offset())
			}
			strict, err := New(0, observed)
			if err != nil {
				t.Fatal(err)
			}
			if _, ok, err := strict.Next(); err != nil || !ok {
				t.Fatalf("strict trailer frame=(%v,%v)", ok, err)
			}
			item, ok, err := strict.Next()
			if nonzero {
				if !isZeroItem(item) || ok || err != ErrNonzeroTrailer || strict.Offset() != int64(len(frame)) {
					t.Fatalf("strict nonzero trailer=(%+v,%v,%v), offset=%d", item, ok, err, strict.Offset())
				}
			} else if !isZeroItem(item) || ok || err != nil || strict.Offset() != block {
				t.Fatalf("strict zero trailer=(%+v,%v,%v), offset=%d", item, ok, err, strict.Offset())
			}
		}
	}
}

func TestReplayCursorReservedSlotsShortTailsAndStickyErrors(t *testing.T) {
	reserved := make([]byte, storageleveldblogfragment.HeaderBytes)
	reserved[0] = 0xff
	reserved[3] = 0x7a
	strict, err := New(0, reserved)
	if err != nil {
		t.Fatal(err)
	}
	replay, err := NewForReplay(0, reserved)
	if err != nil {
		t.Fatal(err)
	}
	for _, cursor := range []*Cursor{&strict, &replay} {
		if item, ok, err := cursor.Next(); !isZeroItem(item) || ok || err != ErrZeroTypeSlot || cursor.Offset() != 0 {
			t.Fatalf("reserved slot=(%+v,%v,%v), offset=%d", item, ok, err, cursor.Offset())
		}
	}

	for tail := 1; tail <= 6; tail++ {
		frame := referenceFrame(storageleveldblogfragment.Full, []byte("frame"))
		short := append(bytes.Clone(frame), bytes.Repeat([]byte{0x81}, tail)...)
		cursor, err := NewForReplay(0, short)
		if err != nil {
			t.Fatal(err)
		}
		if _, ok, err := cursor.Next(); err != nil || !ok {
			t.Fatalf("short observation frame=(%v,%v)", ok, err)
		}
		for repeat := 0; repeat < 2; repeat++ {
			if item, ok, err := cursor.Next(); !isZeroItem(item) || ok || err != ErrTruncatedHeader || cursor.Offset() != int64(len(frame)) {
				t.Fatalf("short replay tail %d=(%+v,%v,%v) offset=%d", tail, item, ok, err, cursor.Offset())
			}
		}
	}

	bad := referenceFrame(storageleveldblogfragment.Type(200), []byte("bad"))
	bad[0] ^= 0x40
	cursor, err := NewForReplay(2*storageleveldblogfragment.BlockBytes, bad)
	if err != nil {
		t.Fatal(err)
	}
	for repeat := 0; repeat < 2; repeat++ {
		if item, ok, err := cursor.Next(); !isZeroItem(item) || ok || err != storageleveldblogfragment.ErrChecksumMismatch || cursor.Offset() != 2*storageleveldblogfragment.BlockBytes {
			t.Fatalf("raw CRC error repeat %d=(%+v,%v,%v), offset=%d", repeat, item, ok, err, cursor.Offset())
		}
	}
}

func TestReplayConstructorSharesValidationAndOwnedInput(t *testing.T) {
	input := referenceFrame(storageleveldblogfragment.Type(240), []byte("owned"))
	cursor, err := NewForReplay(3*storageleveldblogfragment.BlockBytes, input)
	if err != nil {
		t.Fatal(err)
	}
	input[storageleveldblogfragment.HeaderBytes] ^= 0xff
	item, ok, err := cursor.Next()
	if err != nil || !ok || item.Fragment.Type != storageleveldblogfragment.Type(240) || !bytes.Equal(item.Fragment.Payload, []byte("owned")) {
		t.Fatalf("owned replay=(%+v,%v,%v)", item, ok, err)
	}
	first := referenceFrame(storageleveldblogfragment.Type(200), []byte("raw"))
	second := referenceFrame(storageleveldblogfragment.Full, []byte("next"))
	forked, err := NewForReplay(0, append(bytes.Clone(first), second...))
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := forked.Next(); err != nil || !ok {
		t.Fatalf("fork preface=(%v,%v)", ok, err)
	}
	fork := forked
	left, leftOK, leftErr := forked.Next()
	right, rightOK, rightErr := fork.Next()
	if leftErr != nil || rightErr != nil || !leftOK || !rightOK || left.Offset != right.Offset || left.Fragment.Type != right.Fragment.Type || !bytes.Equal(left.Fragment.Payload, right.Fragment.Payload) {
		t.Fatalf("replay fork=(%+v,%v,%v), (%+v,%v,%v)", left, leftOK, leftErr, right, rightOK, rightErr)
	}
	for _, constructor := range []func(int64, []byte) (Cursor, error){New, NewForReplay} {
		if cursor, err := constructor(-1, nil); cursor.Offset() != 0 || err != ErrInvalidBlockStart {
			t.Fatalf("constructor invalid start=(%d,%v)", cursor.Offset(), err)
		}
		if cursor, err := constructor(0, make([]byte, storageleveldblogfragment.BlockBytes+1)); cursor.Offset() != 0 || err != ErrBlockTooLarge {
			t.Fatalf("constructor oversize=(%d,%v)", cursor.Offset(), err)
		}
	}
}

func TestCursorCopiesForkAndFragmentPayloadIsDetached(t *testing.T) {
	first := referenceFrame(storageleveldblogfragment.First, []byte("first"))
	second := referenceFrame(storageleveldblogfragment.Last, []byte("second"))
	observed := append(bytes.Clone(first), second...)
	cursor, err := New(4*storageleveldblogfragment.BlockBytes, observed)
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := cursor.Next(); err != nil || !ok {
		t.Fatalf("first step=(%v,%v)", ok, err)
	}
	fork := cursor
	a, aOK, aErr := cursor.Next()
	b, bOK, bErr := fork.Next()
	if aErr != nil || bErr != nil || !aOK || !bOK || a.Offset != b.Offset || a.Fragment.Type != b.Fragment.Type || !bytes.Equal(a.Fragment.Payload, b.Fragment.Payload) {
		t.Fatalf("forked steps=(%+v,%v,%v), (%+v,%v,%v)", a, aOK, aErr, b, bOK, bErr)
	}
	a.Fragment.Payload[0] ^= 0xff
	if bytes.Equal(a.Fragment.Payload, b.Fragment.Payload) || !bytes.Equal(observed[len(first)+storageleveldblogfragment.HeaderBytes:], []byte("second")) {
		t.Fatal("cursor copies or returned payloads shared mutable bytes")
	}
}

func FuzzCursor(f *testing.F) {
	f.Add(uint16(0), referenceFrame(storageleveldblogfragment.Full, []byte("one")))
	f.Add(uint16(1), make([]byte, storageleveldblogfragment.BlockBytes))
	f.Add(uint16(2), []byte{0, 0, 0, 0, 0, 0})
	f.Fuzz(func(t *testing.T, startUnits uint16, observed []byte) {
		if len(observed) > 2*storageleveldblogfragment.BlockBytes {
			t.Skip()
		}
		start := int64(startUnits) * storageleveldblogfragment.BlockBytes
		cursor, err := New(start, observed)
		if err != nil {
			if cursor.Offset() != 0 {
				t.Fatalf("constructor refusal offset=%d: %v", cursor.Offset(), err)
			}
			return
		}
		last := start
		for steps := 0; steps <= storageleveldblogfragment.BlockBytes/storageleveldblogfragment.HeaderBytes+1; steps++ {
			item, ok, nextErr := cursor.Next()
			if nextErr != nil {
				if !isZeroItem(item) || ok || cursor.Offset() != last {
					t.Fatalf("refusal item=(%+v,%v), offset=%d last=%d: %v", item, ok, cursor.Offset(), last, nextErr)
				}
				_, again, repeated := cursor.Next()
				if again || repeated != nextErr || cursor.Offset() != last {
					t.Fatalf("sticky refusal=(%v,%v), offset=%d", again, repeated, cursor.Offset())
				}
				return
			}
			if !ok {
				if !isZeroItem(item) {
					t.Fatalf("exhausted item=%+v", item)
				}
				return
			}
			if item.Offset != last || cursor.Offset() <= last || len(item.Fragment.Payload)+storageleveldblogfragment.HeaderBytes > storageleveldblogfragment.BlockBytes {
				t.Fatalf("invalid progress item=%+v offset=%d prior=%d", item, cursor.Offset(), last)
			}
			last = cursor.Offset()
		}
		t.Fatal("cursor did not terminate within one-block frame bound")
	})
}

func FuzzReplayCursor(f *testing.F) {
	f.Add(uint16(0), referenceFrame(storageleveldblogfragment.Type(255), []byte("raw")))
	f.Add(uint16(1), make([]byte, storageleveldblogfragment.BlockBytes))
	f.Add(uint16(2), []byte{0x11, 0x22, 0x33})
	f.Fuzz(func(t *testing.T, startUnits uint16, observed []byte) {
		if len(observed) > 2*storageleveldblogfragment.BlockBytes {
			t.Skip()
		}
		start := int64(startUnits) * storageleveldblogfragment.BlockBytes
		cursor, err := NewForReplay(start, observed)
		if err != nil {
			if cursor.Offset() != 0 {
				t.Fatalf("constructor refusal offset %d: %v", cursor.Offset(), err)
			}
			return
		}
		last := start
		for steps := 0; steps <= storageleveldblogfragment.BlockBytes/storageleveldblogfragment.HeaderBytes+1; steps++ {
			item, ok, nextErr := cursor.Next()
			if nextErr != nil {
				if !isZeroItem(item) || ok || cursor.Offset() != last {
					t.Fatalf("replay refusal=(%+v,%v), offset=%d last=%d: %v", item, ok, cursor.Offset(), last, nextErr)
				}
				_, again, repeated := cursor.Next()
				if again || repeated != nextErr || cursor.Offset() != last {
					t.Fatalf("sticky replay=(%v,%v), offset=%d", again, repeated, cursor.Offset())
				}
				return
			}
			if !ok {
				if !isZeroItem(item) {
					t.Fatalf("replay exhaustion item=%+v", item)
				}
				return
			}
			if item.Offset != last || cursor.Offset() <= last {
				t.Fatalf("replay progress=(%+v,offset %d,previous %d)", item, cursor.Offset(), last)
			}
			last = cursor.Offset()
		}
		t.Fatal("replay cursor exceeded one-block frame bound")
	})
}

func isZeroItem(item Item) bool {
	return item.Offset == 0 && item.Fragment.Type == 0 && item.Fragment.Payload == nil
}

func referenceFrame(typ storageleveldblogfragment.Type, payload []byte) []byte {
	checksumInput := make([]byte, len(payload)+1)
	checksumInput[0] = byte(typ)
	copy(checksumInput[1:], payload)
	checksum := crc32.Checksum(checksumInput, crc32.MakeTable(crc32.Castagnoli))
	masked := bits.RotateLeft32(checksum, 17) + referenceMaskDelta
	frame := make([]byte, storageleveldblogfragment.HeaderBytes+len(payload))
	binary.LittleEndian.PutUint32(frame[:4], masked)
	binary.LittleEndian.PutUint16(frame[4:6], uint16(len(payload)))
	frame[6] = byte(typ)
	copy(frame[storageleveldblogfragment.HeaderBytes:], payload)
	return frame
}

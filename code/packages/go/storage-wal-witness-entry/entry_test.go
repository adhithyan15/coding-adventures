package storagewalwitnessentry

import (
	"bytes"
	"encoding/binary"
	"testing"

	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalwitnesspage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page"
)

func isZeroRecord(record storagewalrecord.Record) bool {
	return record.Kind == 0 && record.LSN == 0 && record.TxID == 0 && record.PageID == 0 && record.Image == nil
}

func isZeroEntry(entry Entry) bool {
	return isZeroRecord(entry.Record) && entry.Witness == (storagewalcommitwitness.Witness{})
}

func equalRecord(a, b storagewalrecord.Record) bool {
	return a.Kind == b.Kind && a.LSN == b.LSN && a.TxID == b.TxID && a.PageID == b.PageID && bytes.Equal(a.Image, b.Image) && (a.Image == nil) == (b.Image == nil)
}

func makeWitnessPage(t *testing.T, width int64) []byte {
	t.Helper()
	page, err := storagewalwitnesspage.EncodePage(width, storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11})
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func makeRawFramePage(t *testing.T, width int, payload []byte) []byte {
	t.Helper()
	frame, err := storagerecordframe.Encode(payload)
	if err != nil {
		t.Fatal(err)
	}
	page := make([]byte, width)
	binary.LittleEndian.PutUint32(page[:4], uint32(len(frame)))
	copy(page[4:], frame)
	return page
}

func TestVacancyAndLegacyRecords(t *testing.T) {
	for _, width := range []int64{48, 112, 65_536} {
		page, err := storagewalpageslot.EncodePage(width, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 1})
		if err != nil {
			t.Fatal(err)
		}
		got, present, err := DecodePage(page)
		want := Entry{Record: storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 1}}
		if err != nil || !present || got.Record.Kind != want.Record.Kind || got.Record.LSN != want.Record.LSN || got.Record.TxID != want.Record.TxID || got.Witness != (storagewalcommitwitness.Witness{}) {
			t.Fatalf("width %d legacy decode = %+v/%t/%v", width, got, present, err)
		}
	}

	for _, width := range []int{48, 112} {
		got, present, err := DecodePage(make([]byte, width))
		if !isZeroEntry(got) || present || err != nil {
			t.Fatalf("zero page width %d = %+v/%t/%v", width, got, present, err)
		}
	}
	page := make([]byte, 112)
	page[111] = 1
	got, present, err := DecodePage(page)
	if !isZeroEntry(got) || present || err != storagewalpageslot.ErrVacantPageContents {
		t.Fatalf("nonzero empty page = %+v/%t/%v", got, present, err)
	}
}

func TestLegacyKindsRemainExactAndImagesDetached(t *testing.T) {
	tests := []storagewalrecord.Record{
		{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 1},
		{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 1, PageID: 7, Image: []byte{0x31, 0x42, 0x53}},
		{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 1},
	}
	for _, want := range tests {
		page, err := storagewalpageslot.EncodePage(112, want)
		if err != nil {
			t.Fatal(err)
		}
		before := append([]byte(nil), page...)
		got, present, err := DecodePage(page)
		if err != nil || !present || got.Record.Kind != want.Kind || got.Record.LSN != want.LSN || got.Record.TxID != want.TxID || got.Record.PageID != want.PageID || !bytes.Equal(got.Record.Image, want.Image) || got.Witness != (storagewalcommitwitness.Witness{}) {
			t.Fatalf("record %+v decoded as %+v/%t/%v", want, got, present, err)
		}
		if len(got.Record.Image) != 0 {
			got.Record.Image[0] ^= 0xff
			if !bytes.Equal(page, before) {
				t.Fatal("mutating the decoded image changed the page")
			}
		}
		if !bytes.Equal(page, before) {
			t.Fatal("decode changed the caller page")
		}
	}
}

func TestWitnessDispatchOnlyForSupportedKind(t *testing.T) {
	page := makeWitnessPage(t, 112)
	got, present, err := DecodePage(page)
	want := storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11}
	if err != nil || !present || (!isZeroRecord(got.Record) || got.Witness != want) {
		t.Fatalf("witness page = %+v/%t/%v", got, present, err)
	}

	for tag := 0; tag <= 255; tag++ {
		if tag == int(storagewalrecord.BeginTransaction) || tag == int(storagewalrecord.WritePageImage) || tag == int(storagewalrecord.CommitTransaction) || tag == 4 {
			continue
		}
		payload := make([]byte, 28)
		payload[0] = byte(tag)
		binary.LittleEndian.PutUint64(payload[4:12], 12)
		binary.LittleEndian.PutUint64(payload[12:20], 4)
		binary.LittleEndian.PutUint64(payload[20:28], 11)
		unknown := makeRawFramePage(t, 112, payload)
		if tag == 5 {
			unknown[48] = 1 // Unknown kind refusal precedes the otherwise invalid padding.
		}
		entry, present, err := DecodePage(unknown)
		if !isZeroEntry(entry) || present || err != storagewalrecord.ErrKind {
			t.Fatalf("unknown tag %d = %+v/%t/%v", tag, entry, present, err)
		}
	}
}

func TestWitnessRefusalsAndLowerPrecedence(t *testing.T) {
	t.Run("witness_reserved_byte", func(t *testing.T) {
		payload := make([]byte, 28)
		payload[0] = 4
		payload[1] = 1
		binary.LittleEndian.PutUint64(payload[4:12], 12)
		binary.LittleEndian.PutUint64(payload[12:20], 4)
		binary.LittleEndian.PutUint64(payload[20:28], 11)
		page := makeRawFramePage(t, 112, payload)
		page[48] = 1 // Invalid witness fields precede simultaneous padding.
		got, present, err := DecodePage(page)
		if !isZeroEntry(got) || present || err != storagewalcommitwitness.ErrReserved {
			t.Fatalf("reserved witness = %+v/%t/%v", got, present, err)
		}
	})

	t.Run("bad_frame_checksum_precedes_dispatch", func(t *testing.T) {
		page := makeWitnessPage(t, 112)
		frameLength := binary.LittleEndian.Uint32(page[:4])
		page[4+int(frameLength)-1] ^= 1
		page[48] = 1 // Frame checksum is checked before both dispatch and padding.
		got, present, err := DecodePage(page)
		if !isZeroEntry(got) || present || err != storagerecordframe.ErrChecksum {
			t.Fatalf("checksum refusal = %+v/%t/%v", got, present, err)
		}
	})

	t.Run("padding_after_witness_validation", func(t *testing.T) {
		page := makeWitnessPage(t, 112)
		page[48] = 1
		got, present, err := DecodePage(page)
		if !isZeroEntry(got) || present || err != storagewalpageslot.ErrPadding {
			t.Fatalf("padding refusal = %+v/%t/%v", got, present, err)
		}
	})

	t.Run("short_width_precedes_tag_and_does_not_index", func(t *testing.T) {
		got, present, err := DecodePage(make([]byte, 47))
		if !isZeroEntry(got) || present || err != storagewalpageslot.ErrPageSize {
			t.Fatalf("short page = %+v/%t/%v", got, present, err)
		}
	})

	t.Run("bad_outer_length_precedes_tag", func(t *testing.T) {
		page := makeWitnessPage(t, 112)
		binary.LittleEndian.PutUint32(page[:4], 43)
		got, present, err := DecodePage(page)
		if !isZeroEntry(got) || present || err != storagewalpageslot.ErrSlotFrameLength {
			t.Fatalf("outer length refusal = %+v/%t/%v", got, present, err)
		}
	})
}

func TestGuidedEntries(t *testing.T) {
	for index := 0; index < 100_000; index++ {
		var page []byte
		if index%3 == 0 {
			page = make([]byte, 112)
		} else if index%3 == 1 {
			recordPage, err := storagewalpageslot.EncodePage(112, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: uint64(index + 1), TxID: 1})
			if err != nil {
				t.Fatal(err)
			}
			page = recordPage
		} else {
			page = makeWitnessPage(t, 112)
		}
		got, present, err := DecodePage(page)
		if err != nil {
			t.Fatalf("iteration %d: %v", index, err)
		}
		if index%3 == 0 && (!isZeroEntry(got) || present) {
			t.Fatalf("iteration %d vacancy = %+v/%t", index, got, present)
		}
		if index%3 != 0 && !present {
			t.Fatalf("iteration %d unexpectedly absent", index)
		}
	}
}

func FuzzDecodeEntry(f *testing.F) {
	legacy, err := storagewalpageslot.EncodePage(112, storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 1, PageID: 3, Image: []byte{0x31, 0x42}})
	if err != nil {
		f.Fatal(err)
	}
	witness, err := storagewalwitnesspage.EncodePage(112, storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11})
	if err != nil {
		f.Fatal(err)
	}
	badFrame := append([]byte(nil), witness...)
	frameLength := binary.LittleEndian.Uint32(badFrame[:4])
	badFrame[4+int(frameLength)-1] ^= 0x80
	f.Add(legacy)
	f.Add(witness)
	f.Add(make([]byte, 48))
	f.Add(badFrame)
	f.Add([]byte{0, 4, 0, 0})

	f.Fuzz(func(t *testing.T, page []byte) {
		if len(page) > storagewalpageslot.MaxPageBytes {
			t.Skip()
		}
		before := append([]byte(nil), page...)
		entry, present, err := DecodePage(page)
		if !bytes.Equal(page, before) {
			t.Fatal("decoder mutated the caller's page")
		}
		if err != nil {
			if present || !isZeroEntry(entry) {
				t.Fatalf("refusal returned data: %+v/%t/%v", entry, present, err)
			}
			return
		}
		if !present {
			if !isZeroEntry(entry) {
				t.Fatalf("vacancy returned data: %+v", entry)
			}
			return
		}
		if entry.Record.Kind != 0 {
			if entry.Witness != (storagewalcommitwitness.Witness{}) {
				t.Fatal("legacy entry also returned a witness")
			}
			want, lowerPresent, lowerErr := storagewalpageslot.DecodePage(page)
			if lowerErr != nil || !lowerPresent || !equalRecord(entry.Record, want) {
				t.Fatalf("legacy result differs from lower decoder: %+v/%t/%v", want, lowerPresent, lowerErr)
			}
			return
		}
		if entry.Witness == (storagewalcommitwitness.Witness{}) {
			t.Fatal("present entry contains neither a record nor witness")
		}
		want, lowerPresent, lowerErr := storagewalwitnesspage.DecodePage(page)
		if lowerErr != nil || !lowerPresent || want != entry.Witness {
			t.Fatalf("witness result differs from lower decoder: %+v/%t/%v", want, lowerPresent, lowerErr)
		}
	})
}

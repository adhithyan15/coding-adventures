package storagewalwitnessscan

import (
	"bytes"
	"encoding/binary"
	"testing"

	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
	storagewalwitnessentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-entry"
	storagewalwitnesspage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page"
)

func beginPage(t *testing.T, width int64, lsn, tx uint64) []byte {
	t.Helper()
	page, err := storagewalpageslot.EncodePage(width, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: lsn, TxID: tx})
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func commitPage(t *testing.T, width int64, lsn, tx uint64) []byte {
	t.Helper()
	page, err := storagewalpageslot.EncodePage(width, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: lsn, TxID: tx})
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func witnessPage(t *testing.T, width int64, lsn, tx, commitLSN uint64) []byte {
	t.Helper()
	page, err := storagewalwitnesspage.EncodePage(width, storagewalcommitwitness.Witness{LSN: lsn, TxID: tx, CommitLSN: commitLSN})
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func unknownTagPage(t *testing.T, width int) []byte {
	t.Helper()
	payload := make([]byte, 28)
	payload[0] = 99
	binary.LittleEndian.PutUint64(payload[4:12], 1)
	binary.LittleEndian.PutUint64(payload[12:20], 1)
	frame, err := storagerecordframe.Encode(payload)
	if err != nil {
		t.Fatal(err)
	}
	page := make([]byte, width)
	binary.LittleEndian.PutUint32(page[:4], uint32(len(frame)))
	copy(page[4:], frame)
	return page
}

func equalRecord(a, b storagewalrecord.Record) bool {
	return a.Kind == b.Kind && a.LSN == b.LSN && a.TxID == b.TxID && a.PageID == b.PageID && bytes.Equal(a.Image, b.Image) && (a.Image == nil) == (b.Image == nil)
}

func equalEntries(a, b []storagewalwitnessentry.Entry) bool {
	if len(a) != len(b) || (a == nil) != (b == nil) {
		return false
	}
	for i := range a {
		if !equalRecord(a[i].Record, b[i].Record) || a[i].Witness != b[i].Witness {
			return false
		}
	}
	return true
}

func requireResult(t *testing.T, pages [][]byte, want Result, wantErr error) {
	t.Helper()
	got, err := ScanPages(pages)
	if err != wantErr {
		t.Fatalf("ScanPages error = %v, want exact %v", err, wantErr)
	}
	if got.Tail != want.Tail || got.TailPage != want.TailPage || got.Cause != want.Cause || !equalEntries(got.Entries, want.Entries) {
		t.Fatalf("ScanPages = %+v, want %+v", got, want)
	}
}

func TestEmptyAndLegacyOnlyParity(t *testing.T) {
	old, oldErr := storagewalscan.ScanPages(nil)
	got, err := ScanPages(nil)
	if err != oldErr || got.Tail != old.Tail || got.TailPage != old.TailPage || got.Entries != nil || got.Cause != old.Cause {
		t.Fatalf("empty reservation = %+v/%v, legacy %+v/%v", got, err, old, oldErr)
	}

	full := [][]byte{
		beginPage(t, 112, 1, 8),
		commitPage(t, 112, 2, 8),
	}
	vacantTail := append(append([][]byte(nil), full...), make([]byte, 112))
	damagedTail := append(append([][]byte(nil), full...), unknownTagPage(t, 112))
	for _, pages := range [][][]byte{full, vacantTail, damagedTail} {
		legacy, legacyErr := storagewalscan.ScanPages(pages)
		result, scanErr := ScanPages(pages)
		if scanErr != legacyErr || len(result.Entries) != len(legacy.Records) || result.Tail != legacy.Tail || result.TailPage != legacy.TailPage || result.Cause != legacy.Cause {
			t.Fatalf("legacy parity mismatch: witness scan %+v/%v, old %+v/%v", result, scanErr, legacy, legacyErr)
		}
		for i, record := range legacy.Records {
			if !equalRecord(result.Entries[i].Record, record) || result.Entries[i].Witness != (storagewalcommitwitness.Witness{}) {
				t.Fatalf("legacy row %d differs: %+v vs %+v", i, result.Entries[i], record)
			}
		}
	}
}

func TestValidCommitWitnessAndRanks(t *testing.T) {
	pages := [][]byte{
		beginPage(t, 112, 1, 7),
		commitPage(t, 112, 2, 7),
		witnessPage(t, 112, 3, 7, 2),
	}
	result, err := ScanPages(pages)
	if err != nil || result.Tail != storagewalscan.Full || result.TailPage != 3 || result.Cause != nil || len(result.Entries) != 3 {
		t.Fatalf("valid witnessed chain = %+v/%v", result, err)
	}
	if result.Entries[0].Record.Kind != storagewalrecord.BeginTransaction || result.Entries[1].Record.Kind != storagewalrecord.CommitTransaction || !equalEntries([]storagewalwitnessentry.Entry{result.Entries[2]}, []storagewalwitnessentry.Entry{{Witness: storagewalcommitwitness.Witness{LSN: 3, TxID: 7, CommitLSN: 2}}}) {
		t.Fatalf("unexpected physical entries: %+v", result.Entries)
	}

	// A commit is valid even when no witness follows it.
	requireResult(t, pages[:2], Result{
		Entries: []storagewalwitnessentry.Entry{
			{Record: storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 7}},
			{Record: storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 2, TxID: 7}},
		},
		Tail: storagewalscan.Full, TailPage: 2,
	}, nil)
}

func TestRankAndWitnessLinkRefusals(t *testing.T) {
	t.Run("duplicate_rank", func(t *testing.T) {
		pages := [][]byte{beginPage(t, 112, 1, 1), commitPage(t, 112, 1, 1)}
		requireResult(t, pages, Result{}, storagewalscan.ErrSequence)
	})
	t.Run("skipped_rank", func(t *testing.T) {
		pages := [][]byte{beginPage(t, 112, 2, 1)}
		requireResult(t, pages, Result{}, storagewalscan.ErrSequence)
	})
	t.Run("witness_without_commit", func(t *testing.T) {
		pages := [][]byte{beginPage(t, 112, 1, 5), witnessPage(t, 112, 2, 5, 1)}
		requireResult(t, pages, Result{}, ErrWitnessLink)
	})
	t.Run("witness_wrong_transaction", func(t *testing.T) {
		pages := [][]byte{commitPage(t, 112, 1, 5), witnessPage(t, 112, 2, 6, 1)}
		requireResult(t, pages, Result{}, ErrWitnessLink)
	})
	t.Run("wrong_rank_precedes_wrong_transaction", func(t *testing.T) {
		pages := [][]byte{commitPage(t, 112, 1, 5), witnessPage(t, 112, 3, 6, 2)}
		requireResult(t, pages, Result{}, storagewalscan.ErrSequence)
	})
}

func TestTailRulesAndFirstErrors(t *testing.T) {
	t.Run("occupied_after_vacancy", func(t *testing.T) {
		pages := [][]byte{make([]byte, 112), beginPage(t, 112, 1, 1)}
		requireResult(t, pages, Result{}, storagewalscan.ErrPageAfterTail)
	})
	t.Run("damaged_then_witness", func(t *testing.T) {
		pages := [][]byte{unknownTagPage(t, 112), witnessPage(t, 112, 2, 1, 1)}
		// The occupied second page proves a damaged suffix cannot be appended over.
		requireResult(t, pages, Result{}, storagewalscan.ErrPageAfterTail)
	})
	t.Run("unknown_tag_is_damage_cause", func(t *testing.T) {
		pages := [][]byte{unknownTagPage(t, 112), make([]byte, 112)}
		requireResult(t, pages, Result{Tail: storagewalscan.Damaged, TailPage: 0, Cause: storagewalrecord.ErrKind}, nil)
	})
	t.Run("first_page_size_is_hard", func(t *testing.T) {
		pages := [][]byte{make([]byte, 47)}
		requireResult(t, pages, Result{}, storagewalpageslot.ErrPageSize)
	})
	t.Run("width_precedes_tail", func(t *testing.T) {
		pages := [][]byte{make([]byte, 112), make([]byte, 48)}
		requireResult(t, pages, Result{}, storagewalscan.ErrPageWidthMismatch)
	})
	t.Run("malformed_after_vacancy", func(t *testing.T) {
		pages := [][]byte{make([]byte, 112), unknownTagPage(t, 112)}
		requireResult(t, pages, Result{}, storagewalscan.ErrPageAfterTail)
	})
	t.Run("zero_pages_tail_page_is_zero", func(t *testing.T) {
		requireResult(t, [][]byte{}, Result{Tail: storagewalscan.Full, TailPage: 0}, nil)
	})
}

func TestRecordImagesRemainDetached(t *testing.T) {
	page, err := storagewalpageslot.EncodePage(112, storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: 1, TxID: 1, PageID: 9, Image: []byte{1, 2, 3, 4}})
	if err != nil {
		t.Fatal(err)
	}
	pageBefore := append([]byte(nil), page...)
	result, err := ScanPages([][]byte{page})
	if err != nil || len(result.Entries) != 1 {
		t.Fatalf("image scan = %+v/%v", result, err)
	}
	result.Entries[0].Record.Image[0] = 99
	if !bytes.Equal(page, pageBefore) {
		t.Fatal("mutating scanned image changed caller page")
	}
	second, err := ScanPages([][]byte{page})
	if err != nil || second.Entries[0].Record.Image[0] != 1 {
		t.Fatalf("mutating prior result changed later scan: %+v/%v", second, err)
	}
}

func TestGuidedPhysicalSequences(t *testing.T) {
	for index := 0; index < 100_000; index++ {
		width := int64(112)
		tx := uint64(index%10_000 + 1)
		var pages [][]byte
		var expected Result
		var expectedErr error
		switch index % 8 {
		case 0:
			pages = [][]byte{beginPage(t, width, 1, tx), commitPage(t, width, 2, tx)}
			expected = Result{Entries: []storagewalwitnessentry.Entry{{Record: storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: tx}}, {Record: storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 2, TxID: tx}}}, Tail: storagewalscan.Full, TailPage: 2}
		case 1:
			pages = [][]byte{commitPage(t, width, 1, tx), witnessPage(t, width, 2, tx, 1)}
			expected = Result{Entries: []storagewalwitnessentry.Entry{{Record: storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 1, TxID: tx}}, {Witness: storagewalcommitwitness.Witness{LSN: 2, TxID: tx, CommitLSN: 1}}}, Tail: storagewalscan.Full, TailPage: 2}
		case 2:
			pages = [][]byte{beginPage(t, width, 2, tx)}
			expectedErr = storagewalscan.ErrSequence
		case 3:
			pages = [][]byte{beginPage(t, width, 1, tx), witnessPage(t, width, 2, tx, 1)}
			expectedErr = ErrWitnessLink
		case 4:
			pages = [][]byte{make([]byte, width), make([]byte, width)}
			expected = Result{Tail: storagewalscan.Vacant, TailPage: 0}
		case 5:
			pages = [][]byte{make([]byte, width), beginPage(t, width, 1, tx)}
			expectedErr = storagewalscan.ErrPageAfterTail
		case 6:
			pages = [][]byte{unknownTagPage(t, int(width)), make([]byte, width)}
			expected = Result{Tail: storagewalscan.Damaged, TailPage: 0, Cause: storagewalrecord.ErrKind}
		case 7:
			pages = [][]byte{make([]byte, width), make([]byte, 48)}
			expectedErr = storagewalscan.ErrPageWidthMismatch
		}
		result, err := ScanPages(pages)
		if err != expectedErr || result.Tail != expected.Tail || result.TailPage != expected.TailPage || result.Cause != expected.Cause || !equalEntries(result.Entries, expected.Entries) {
			t.Fatalf("iteration %d = %+v/%v, expected %+v/%v", index, result, err, expected, expectedErr)
		}
	}
}

func modelScanPages(pages [][]byte) (Result, error) {
	if len(pages) == 0 {
		return Result{Tail: storagewalscan.Full}, nil
	}
	width := len(pages[0])
	var entries []storagewalwitnessentry.Entry
	var previous storagewalwitnessentry.Entry
	var tail storagewalscan.TailKind
	var tailPage int64
	var cause error
	next := uint64(1)
	for ordinal, page := range pages {
		if ordinal != 0 && len(page) != width {
			return Result{}, storagewalscan.ErrPageWidthMismatch
		}
		entry, present, err := storagewalwitnessentry.DecodePage(page)
		if ordinal == 0 && err == storagewalpageslot.ErrPageSize {
			return Result{}, err
		}
		switch {
		case tail != 0:
			if present || err != nil {
				return Result{}, storagewalscan.ErrPageAfterTail
			}
			continue
		case err != nil:
			tail, tailPage, cause = storagewalscan.Damaged, int64(ordinal), err
			continue
		case !present:
			tail, tailPage = storagewalscan.Vacant, int64(ordinal)
			continue
		}

		lsn := entry.Record.LSN
		if entry.Witness != (storagewalcommitwitness.Witness{}) {
			lsn = entry.Witness.LSN
		}
		if lsn != next {
			return Result{}, storagewalscan.ErrSequence
		}
		if entry.Witness != (storagewalcommitwitness.Witness{}) &&
			(previous.Witness != (storagewalcommitwitness.Witness{}) ||
				previous.Record.Kind != storagewalrecord.CommitTransaction ||
				previous.Record.TxID != entry.Witness.TxID ||
				previous.Record.LSN != entry.Witness.CommitLSN) {
			return Result{}, ErrWitnessLink
		}
		entries = append(entries, entry)
		previous = entry
		next++
	}
	if tail == 0 {
		return Result{Entries: entries, Tail: storagewalscan.Full, TailPage: int64(len(pages))}, nil
	}
	return Result{Entries: entries, Tail: tail, TailPage: tailPage, Cause: cause}, nil
}

func encodeFuzzPages(pages [][]byte) []byte {
	encoded := []byte{byte(len(pages))}
	for _, page := range pages {
		widthCode := byte(0)
		switch len(page) {
		case 112:
			widthCode = 1
		case 128:
			widthCode = 2
		case 47:
			widthCode = 3
		}
		encoded = append(encoded, widthCode)
		encoded = append(encoded, page...)
	}
	return encoded
}

func decodeFuzzPages(encoded []byte) [][]byte {
	if len(encoded) == 0 {
		return nil
	}
	count := int(encoded[0] % 5)
	pages := make([][]byte, count)
	position := 1
	widths := [...]int{48, 112, 128, 47}
	for index := 0; index < count; index++ {
		widthCode := byte(0)
		if position < len(encoded) {
			widthCode = encoded[position] % byte(len(widths))
			position++
		}
		width := widths[widthCode]
		page := make([]byte, width)
		available := len(encoded) - position
		if available > width {
			available = width
		}
		if available > 0 {
			copy(page, encoded[position:position+available])
			position += available
		}
		pages[index] = page
	}
	return pages
}

func FuzzScanPages(f *testing.F) {
	begin := beginPageForSeed(1, 5)
	commit := commitPageForSeed(2, 5)
	witness := witnessPageForSeed(3, 5, 2)
	f.Add(encodeFuzzPages(nil))
	f.Add(encodeFuzzPages([][]byte{begin, commit}))
	f.Add(encodeFuzzPages([][]byte{commitPageForSeed(1, 5), witnessPageForSeed(2, 5, 1)}))
	f.Add(encodeFuzzPages([][]byte{begin, witnessPageForSeed(2, 5, 1)}))
	f.Add(encodeFuzzPages([][]byte{make([]byte, 112), begin}))
	f.Add(encodeFuzzPages([][]byte{unknownTagForSeed(112), make([]byte, 112)}))
	f.Add(encodeFuzzPages([][]byte{make([]byte, 112), make([]byte, 48)}))
	f.Add([]byte{4, 1, 0, 0})
	f.Add(encodeFuzzPages([][]byte{begin, commit, witness}))

	f.Fuzz(func(t *testing.T, encoded []byte) {
		if len(encoded) > 1024 {
			t.Skip()
		}
		pages := decodeFuzzPages(encoded)
		before := make([][]byte, len(pages))
		for i, page := range pages {
			before[i] = append([]byte(nil), page...)
		}
		got, gotErr := ScanPages(pages)
		want, wantErr := modelScanPages(pages)
		if gotErr != wantErr || got.Tail != want.Tail || got.TailPage != want.TailPage || got.Cause != want.Cause || !equalEntries(got.Entries, want.Entries) {
			t.Fatalf("scan differs from model: got %+v/%v, want %+v/%v", got, gotErr, want, wantErr)
		}
		for i := range pages {
			if !bytes.Equal(pages[i], before[i]) {
				t.Fatalf("scan mutated page %d", i)
			}
		}
	})
}

func beginPageForSeed(lsn, tx uint64) []byte {
	page, _ := storagewalpageslot.EncodePage(112, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: lsn, TxID: tx})
	return page
}

func commitPageForSeed(lsn, tx uint64) []byte {
	page, _ := storagewalpageslot.EncodePage(112, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: lsn, TxID: tx})
	return page
}

func witnessPageForSeed(lsn, tx, commitLSN uint64) []byte {
	page, _ := storagewalwitnesspage.EncodePage(112, storagewalcommitwitness.Witness{LSN: lsn, TxID: tx, CommitLSN: commitLSN})
	return page
}

func unknownTagForSeed(width int) []byte {
	payload := make([]byte, 28)
	payload[0] = 99
	binary.LittleEndian.PutUint64(payload[4:12], 1)
	binary.LittleEndian.PutUint64(payload[12:20], 1)
	frame, _ := storagerecordframe.Encode(payload)
	page := make([]byte, width)
	binary.LittleEndian.PutUint32(page[:4], uint32(len(frame)))
	copy(page[4:], frame)
	return page
}

package storagewalwitnessrecoveryplan

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
	storagewalwitnesspage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page"
	storagewalwitnessscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-scan"
)

const pageWidth int64 = 112

func testLayout() storagepagelayout.Layout {
	return storagepagelayout.Layout{
		Geometry:      blockdevicecontract.Geometry{BlockCount: 128, BytesPerBlock: 8},
		FirstBlock:    0,
		PageCount:     8,
		BlocksPerPage: 1,
	}
}

func recordPage(t *testing.T, record storagewalrecord.Record) []byte {
	t.Helper()
	page, err := storagewalpageslot.EncodePage(pageWidth, record)
	if err != nil {
		t.Fatalf("encode record %+v: %v", record, err)
	}
	return page
}

func mustRecordPage(record storagewalrecord.Record) []byte {
	page, err := storagewalpageslot.EncodePage(pageWidth, record)
	if err != nil {
		panic(err)
	}
	return page
}

func mustWitnessPage(witness storagewalcommitwitness.Witness) []byte {
	page, err := storagewalwitnesspage.EncodePage(pageWidth, witness)
	if err != nil {
		panic(err)
	}
	return page
}

func witnessPage(t *testing.T, witness storagewalcommitwitness.Witness) []byte {
	t.Helper()
	page, err := storagewalwitnesspage.EncodePage(pageWidth, witness)
	if err != nil {
		t.Fatalf("encode witness %+v: %v", witness, err)
	}
	return page
}

func damagedPage(t *testing.T, record storagewalrecord.Record) []byte {
	t.Helper()
	page := recordPage(t, record)
	page[4+12] ^= 0x20
	return page
}

func begin(lsn, txID uint64) storagewalrecord.Record {
	return storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: lsn, TxID: txID}
}

func write(lsn, txID uint64, pageID int64, image []byte) storagewalrecord.Record {
	return storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: lsn, TxID: txID, PageID: pageID, Image: bytes.Clone(image)}
}

func commit(lsn, txID uint64) storagewalrecord.Record {
	return storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: lsn, TxID: txID}
}

func mixedRecoveryPages(t *testing.T) [][]byte {
	image := []byte{0x21, 0, 0xff, 4, 5, 6, 7, 8}
	return [][]byte{
		recordPage(t, begin(1, 7)),
		recordPage(t, write(2, 7, 3, image)),
		damagedPage(t, commit(3, 7)),
		witnessPage(t, storagewalcommitwitness.Witness{LSN: 4, TxID: 7, CommitLSN: 3}),
		recordPage(t, begin(5, 9)),
		recordPage(t, commit(6, 9)),
		witnessPage(t, storagewalcommitwitness.Witness{LSN: 7, TxID: 9, CommitLSN: 6}),
		make([]byte, pageWidth),
	}
}

func TestAdmitsStrictLegacyAndMixedPrefixes(t *testing.T) {
	image := []byte{1, 2, 3, 4, 5, 6, 7, 8}
	for _, tc := range []struct {
		name    string
		pages   [][]byte
		last    uint64
		records int
	}{
		{
			name: "legacy_full",
			pages: [][]byte{
				recordPage(t, begin(1, 5)),
				recordPage(t, write(2, 5, 1, image)),
				recordPage(t, commit(3, 5)),
			},
			last:    3,
			records: 3,
		},
		{
			name: "mixed_with_vacant_suffix",
			pages: [][]byte{
				recordPage(t, begin(1, 5)),
				recordPage(t, write(2, 5, 1, image)),
				recordPage(t, commit(3, 5)),
				witnessPage(t, storagewalcommitwitness.Witness{LSN: 4, TxID: 5, CommitLSN: 3}),
				make([]byte, pageWidth),
			},
			last:    4,
			records: 3,
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Admit(testLayout(), tc.pages)
			if err != nil {
				t.Fatal(err)
			}
			if got.LastLSN != tc.last || !reflect.DeepEqual(got.Reconstructed, storagewalrecord.Record{}) || len(got.Records) != tc.records {
				t.Fatalf("plan=%+v", got)
			}
			if _, err := storagewalredoplan.Plan(testLayout(), got.Records); err != nil {
				t.Fatalf("returned plan does not validate: %v", err)
			}
		})
	}
	full, err := Admit(testLayout(), nil)
	if err != nil || full.LastLSN != 0 || len(full.Records) != 0 || !reflect.DeepEqual(full.Reconstructed, storagewalrecord.Record{}) {
		t.Fatalf("empty reservation=%+v err=%v", full, err)
	}
}

func TestIsolatedDamageReturnsExactTypedTail(t *testing.T) {
	pages := [][]byte{recordPage(t, begin(1, 7)), damagedPage(t, commit(2, 7)), make([]byte, pageWidth)}
	strict, err := storagewalwitnessscan.ScanPages(pages)
	if err != nil || strict.Tail != storagewalscan.Damaged {
		t.Fatalf("strict=%+v err=%v", strict, err)
	}
	got, err := Admit(testLayout(), pages)
	var damaged *storagewalappend.DamagedTailError
	if !errors.As(err, &damaged) || damaged.Page != strict.TailPage || damaged.Cause != strict.Cause || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("plan=%+v err=%v strict=%+v", got, err, strict)
	}
	if !errors.Is(err, storagewalappend.ErrDamagedTail) || !errors.Is(err, strict.Cause) {
		t.Fatalf("tail error lost lower identity: %v", err)
	}
}

func TestReconstructsOnlyWitnessedCommitAndPreflightsWholeSuffix(t *testing.T) {
	pages := mixedRecoveryPages(t)
	original := clonePages(pages)
	got, err := Admit(testLayout(), pages)
	if err != nil {
		t.Fatal(err)
	}
	wantRecords := []storagewalrecord.Record{
		begin(1, 7),
		write(2, 7, 3, []byte{0x21, 0, 0xff, 4, 5, 6, 7, 8}),
		commit(3, 7),
		begin(5, 9),
		commit(6, 9),
	}
	if !reflect.DeepEqual(got.Records, wantRecords) || got.LastLSN != 7 || !reflect.DeepEqual(got.Reconstructed, commit(3, 7)) {
		t.Fatalf("plan=%+v want records=%+v", got, wantRecords)
	}
	if !reflect.DeepEqual(pages, original) {
		t.Fatal("admission changed a caller-owned page")
	}
	got.Records[1].Image[0] ^= 0xff
	if !reflect.DeepEqual(pages, original) {
		t.Fatal("returned image aliases captured page bytes")
	}
	if _, err := storagewalredoplan.Plan(testLayout(), wantRecords); err != nil {
		t.Fatalf("full suffix grammar did not admit: %v", err)
	}
}

func TestReconstructionNearEndOfReservation(t *testing.T) {
	pages := [][]byte{
		recordPage(t, begin(1, 12)),
		recordPage(t, write(2, 12, 0, []byte{1, 2, 3, 4, 5, 6, 7, 8})),
		recordPage(t, write(3, 12, 1, []byte{2, 3, 4, 5, 6, 7, 8, 9})),
		recordPage(t, write(4, 12, 2, []byte{3, 4, 5, 6, 7, 8, 9, 10})),
		recordPage(t, write(5, 12, 3, []byte{4, 5, 6, 7, 8, 9, 10, 11})),
		recordPage(t, write(6, 12, 4, []byte{5, 6, 7, 8, 9, 10, 11, 12})),
		damagedPage(t, commit(7, 12)),
		witnessPage(t, storagewalcommitwitness.Witness{LSN: 8, TxID: 12, CommitLSN: 7}),
	}
	got, err := Admit(testLayout(), pages)
	if err != nil || got.LastLSN != 8 || got.Reconstructed.LSN != 7 || len(got.Records) != 7 {
		t.Fatalf("near-end reconstruction=%+v err=%v", got, err)
	}
	if _, err := storagewalredoplan.Plan(testLayout(), got.Records); err != nil {
		t.Fatalf("near-end plan invalid: %v", err)
	}
}

func TestValidCRCCommitIsNotReportedAsReconstructed(t *testing.T) {
	pages := [][]byte{
		recordPage(t, begin(1, 7)),
		recordPage(t, write(2, 7, 2, []byte{1, 2, 3, 4, 5, 6, 7, 8})),
		recordPage(t, commit(3, 7)),
		witnessPage(t, storagewalcommitwitness.Witness{LSN: 4, TxID: 7, CommitLSN: 3}),
	}
	got, err := Admit(testLayout(), pages)
	if err != nil || got.LastLSN != 4 || !reflect.DeepEqual(got.Reconstructed, storagewalrecord.Record{}) || len(got.Records) != 3 {
		t.Fatalf("valid commit=%+v err=%v", got, err)
	}
}

func expectOriginalTail(t *testing.T, pages [][]byte) {
	t.Helper()
	_, strictErr := storagewalwitnessscan.ScanPages(pages)
	if strictErr != storagewalscan.ErrPageAfterTail {
		t.Fatalf("bad fixture strict error=%v", strictErr)
	}
	got, err := Admit(testLayout(), pages)
	if err != strictErr || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("fallback result=%+v err=%v want original=%v", got, err, strictErr)
	}
}

func TestVacantPredecessorCannotBeSynthesized(t *testing.T) {
	pages := [][]byte{
		recordPage(t, begin(1, 7)),
		make([]byte, pageWidth),
		witnessPage(t, storagewalcommitwitness.Witness{LSN: 3, TxID: 7, CommitLSN: 2}),
		make([]byte, pageWidth),
	}
	expectOriginalTail(t, pages)
}

func TestWitnessNeedsExactPhysicalRankAndOnlyActiveTransaction(t *testing.T) {
	base := mixedRecoveryPages(t)
	for _, tc := range []struct {
		name   string
		mutate func([][]byte)
	}{
		{name: "wrong_transaction", mutate: func(p [][]byte) {
			p[3] = witnessPage(t, storagewalcommitwitness.Witness{LSN: 4, TxID: 8, CommitLSN: 3})
		}},
		{name: "wrong_physical_rank", mutate: func(p [][]byte) {
			p[3] = witnessPage(t, storagewalcommitwitness.Witness{LSN: 5, TxID: 7, CommitLSN: 4})
		}},
		{name: "no_active_transaction", mutate: func(p [][]byte) {
			p[0] = recordPage(t, begin(1, 7))
			p[1] = recordPage(t, commit(2, 7))
			p[2] = damagedPage(t, commit(3, 7))
		}},
		{name: "two_active_transactions", mutate: func(p [][]byte) {
			p[0] = recordPage(t, begin(1, 7))
			p[1] = recordPage(t, begin(2, 8))
			p[2] = damagedPage(t, commit(3, 7))
			p[3] = witnessPage(t, storagewalcommitwitness.Witness{LSN: 4, TxID: 7, CommitLSN: 3})
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			pages := clonePages(base)
			tc.mutate(pages)
			expectOriginalTail(t, pages)
		})
	}
}

func TestFallbackRejectsBadPrefixAndEveryLaterGrammarError(t *testing.T) {
	t.Run("bad_prefix_image", func(t *testing.T) {
		pages := [][]byte{
			recordPage(t, begin(1, 7)),
			recordPage(t, write(2, 7, 3, []byte{1, 2, 3})),
			damagedPage(t, commit(3, 7)),
			witnessPage(t, storagewalcommitwitness.Witness{LSN: 4, TxID: 7, CommitLSN: 3}),
		}
		expectOriginalTail(t, pages)
	})
	t.Run("bad_later_transaction", func(t *testing.T) {
		pages := mixedRecoveryPages(t)[:5]
		pages[4] = recordPage(t, write(5, 9, 1, []byte{1, 2, 3, 4, 5, 6, 7, 8}))
		expectOriginalTail(t, pages)
	})
	t.Run("second_damaged_tail", func(t *testing.T) {
		pages := mixedRecoveryPages(t)
		pages[4] = damagedPage(t, begin(5, 9))
		expectOriginalTail(t, pages)
	})
	t.Run("damaged_witness", func(t *testing.T) {
		pages := mixedRecoveryPages(t)[:4]
		pages[3] = damagedPage(t, begin(4, 7))
		pages = append(pages, recordPage(t, begin(5, 9)))
		expectOriginalTail(t, pages)
	})
}

func TestStrictScannerRefusalsKeepTheirIdentity(t *testing.T) {
	for _, tc := range []struct {
		name  string
		pages [][]byte
		want  error
	}{
		{"width", [][]byte{recordPage(t, begin(1, 7)), make([]byte, 111)}, storagewalscan.ErrPageWidthMismatch},
		{"sequence", [][]byte{recordPage(t, begin(2, 7))}, storagewalscan.ErrSequence},
		{"first_page_size", [][]byte{make([]byte, 47)}, storagewalpageslot.ErrPageSize},
		{"valid_conflicting_record", [][]byte{
			recordPage(t, begin(1, 7)), recordPage(t, commit(2, 7)),
			witnessPage(t, storagewalcommitwitness.Witness{LSN: 3, TxID: 8, CommitLSN: 2}),
		}, storagewalwitnessscan.ErrWitnessLink},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Admit(testLayout(), tc.pages)
			if err != tc.want || !reflect.DeepEqual(got, Plan{}) {
				t.Fatalf("result=%+v err=%v want=%v", got, err, tc.want)
			}
		})
	}
}

func TestBoundedDeterministicPageStreams(t *testing.T) {
	for count := 0; count <= 4; count++ {
		for mask := 0; mask < 1<<count; mask++ {
			pages := make([][]byte, count)
			for index := range pages {
				if mask&(1<<index) == 0 {
					pages[index] = make([]byte, pageWidth)
				} else if index == 0 {
					pages[index] = recordPage(t, begin(1, uint64(mask+1)))
				} else {
					pages[index] = damagedPage(t, commit(uint64(index+1), uint64(mask+1)))
				}
			}
			_, _ = Admit(testLayout(), pages)
		}
	}
}

func clonePages(pages [][]byte) [][]byte {
	cloned := make([][]byte, len(pages))
	for index, page := range pages {
		cloned[index] = bytes.Clone(page)
	}
	return cloned
}

func FuzzAdmitCapturedPages(f *testing.F) {
	f.Add([]byte{})
	f.Add(make([]byte, 112))
	f.Add(bytes.Repeat([]byte{0x5a}, 224))
	valid := bytes.Join([][]byte{
		mustRecordPage(begin(1, 7)),
		mustRecordPage(write(2, 7, 3, []byte{1, 2, 3, 4, 5, 6, 7, 8})),
		mustRecordPage(commit(3, 7)),
		mustWitnessPage(storagewalcommitwitness.Witness{LSN: 4, TxID: 7, CommitLSN: 3}),
	}, nil)
	f.Add(valid)
	damaged := bytes.Clone(valid)
	damaged[2*int(pageWidth)+4+12] ^= 0x20
	f.Add(damaged)
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 16_384 {
			t.Skip()
		}
		const width = int(pageWidth)
		pageCount := (len(raw) + width - 1) / width
		pages := make([][]byte, pageCount)
		for index := range pages {
			start, end := index*width, min((index+1)*width, len(raw))
			pages[index] = bytes.Clone(raw[start:end])
		}
		original := clonePages(pages)
		got, err := Admit(testLayout(), pages)
		if !reflect.DeepEqual(pages, original) {
			t.Fatal("Admit modified caller-owned bytes")
		}
		if err != nil {
			if !reflect.DeepEqual(got, Plan{}) {
				t.Fatalf("refusal returned plan: %+v (%v)", got, err)
			}
			return
		}
		if _, err := storagewalredoplan.Plan(testLayout(), got.Records); err != nil {
			t.Fatalf("successful plan has invalid grammar: %v", err)
		}
		if got.LastLSN > uint64(len(pages)) {
			t.Fatalf("last rank %d exceeds %d pages", got.LastLSN, len(pages))
		}
		if !reflect.DeepEqual(got.Reconstructed, storagewalrecord.Record{}) && got.Reconstructed.Kind != storagewalrecord.CommitTransaction {
			t.Fatalf("unexpected reconstruction %+v", got.Reconstructed)
		}
	})
}

func TestRefusalLabelsAreStable(t *testing.T) {
	if storagewalredoplan.ErrTransactionInactive == storagewalscan.ErrPageAfterTail || storagewalpageslot.ErrPageSize == storagewalwitnessscan.ErrWitnessLink {
		t.Fatal(fmt.Sprint("lower refusal identities unexpectedly collapsed"))
	}
}

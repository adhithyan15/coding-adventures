package storagewalwitnessprepare

import (
	"bytes"
	"math/rand"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewaldatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan"
	storagewalwitnessentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-entry"
	storagewalwitnesspage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page"
	storagewalwitnessscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-scan"
)

const portableMaximum uint64 = 9_007_199_254_740_991

func layouts(pageCount int64) (storagepagelayout.Layout, storagepagelayout.Layout) {
	geometry := blockdevicecontract.Geometry{BlockCount: 512, BytesPerBlock: 8}
	log := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: pageCount, BlocksPerPage: 7}
	data := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 200, PageCount: 4, BlocksPerPage: 1}
	return log, data
}

func pageForRecord(t *testing.T, record storagewalrecord.Record) []byte {
	t.Helper()
	page, err := storagewalpageslot.EncodePage(56, record)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func pageForWitness(t *testing.T, witness storagewalcommitwitness.Witness) []byte {
	t.Helper()
	page, err := storagewalwitnesspage.EncodePage(56, witness)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func scannedEntries(t *testing.T, pages ...[]byte) []storagewalwitnessentry.Entry {
	t.Helper()
	result, err := storagewalwitnessscan.ScanPages(pages)
	if err != nil || result.Tail != 1 || result.TailPage != int64(len(pages)) {
		t.Fatalf("prefix scan = %+v/%v", result, err)
	}
	return result.Entries
}

func legacyPrefix(t *testing.T) []storagewalwitnessentry.Entry {
	return scannedEntries(t,
		pageForRecord(t, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 10}),
		pageForRecord(t, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 2, TxID: 10}),
	)
}

func mixedPrefix(t *testing.T) []storagewalwitnessentry.Entry {
	return scannedEntries(t,
		pageForRecord(t, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 10}),
		pageForRecord(t, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 2, TxID: 10}),
		pageForWitness(t, storagewalcommitwitness.Witness{LSN: 3, TxID: 10, CommitLSN: 2}),
		pageForRecord(t, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 4, TxID: 20}),
		pageForRecord(t, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 5, TxID: 20}),
		pageForWitness(t, storagewalcommitwitness.Witness{LSN: 6, TxID: 20, CommitLSN: 5}),
	)
}

func modelPrepare(log, data storagepagelayout.Layout, prefix []storagewalwitnessentry.Entry, txID uint64, images []storagewalpreparecommit.PageImage) (Plan, error) {
	if err := storagewaldatalayout.Validate(log, data); err != nil {
		return Plan{}, err
	}
	physical := uint64(len(prefix))
	reserved := uint64(log.PageCount)
	if physical > reserved {
		return Plan{}, storagewalpreparecommit.ErrInsufficientSlots
	}
	free := reserved - physical
	if free < 3 || uint64(len(images)) > free-3 {
		return Plan{}, storagewalpreparecommit.ErrInsufficientSlots
	}
	ordinary := make([]storagewalrecord.Record, 0, len(prefix))
	for _, entry := range prefix {
		if entry.Witness != (storagewalcommitwitness.Witness{}) {
			continue
		}
		copyRecord := entry.Record
		copyRecord.LSN = uint64(len(ordinary)) + 1
		if copyRecord.Image != nil {
			copyRecord.Image = append([]byte(nil), copyRecord.Image...)
		}
		ordinary = append(ordinary, copyRecord)
	}
	records, err := storagewalpreparecommit.Prepare(log, data, ordinary, txID, images)
	if err != nil {
		return Plan{}, err
	}
	first := physical + 1
	for index := range records {
		records[index].LSN = first + uint64(index)
		if _, err := storagewalrecord.Encode(records[index]); err != nil {
			return Plan{}, err
		}
	}
	commit := records[len(records)-1].LSN
	witness := storagewalcommitwitness.Witness{LSN: commit + 1, TxID: txID, CommitLSN: commit}
	if _, err := storagewalcommitwitness.Encode(witness); err != nil {
		return Plan{}, err
	}
	return Plan{Records: records, Witness: witness}, nil
}

func assertPlan(t *testing.T, got, want Plan) {
	t.Helper()
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("plan=%+v want %+v", got, want)
	}
}

func assertRefusal(t *testing.T, got Plan, err, want error) {
	t.Helper()
	if err != want || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("refusal=(%+v,%v), want zero/%v", got, err, want)
	}
}

func TestPrepareEmptyLegacyLogAndNoImageCommit(t *testing.T) {
	log, data := layouts(3)
	got, err := Prepare(log, data, nil, 7, nil)
	if err != nil {
		t.Fatal(err)
	}
	want := Plan{
		Records: []storagewalrecord.Record{
			{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 7},
			{Kind: storagewalrecord.CommitTransaction, LSN: 2, TxID: 7},
		},
		Witness: storagewalcommitwitness.Witness{LSN: 3, TxID: 7, CommitLSN: 2},
	}
	assertPlan(t, got, want)
	for _, record := range got.Records {
		if _, err := storagewalrecord.Encode(record); err != nil {
			t.Fatalf("record frame: %v", err)
		}
	}
	if _, err := storagewalcommitwitness.Encode(got.Witness); err != nil {
		t.Fatalf("witness frame: %v", err)
	}
}

func TestLegacyOnlyAndMixedPrefixesRestorePhysicalRanks(t *testing.T) {
	image := []byte{1, 2, 3, 4, 5, 6, 7, 8}
	legacyLog, data := layouts(6)
	legacy, err := Prepare(legacyLog, data, legacyPrefix(t), 30, []storagewalpreparecommit.PageImage{{PageID: 1, Image: image}})
	if err != nil {
		t.Fatal(err)
	}
	legacyWant := Plan{
		Records: []storagewalrecord.Record{
			{Kind: storagewalrecord.BeginTransaction, LSN: 3, TxID: 30},
			{Kind: storagewalrecord.WritePageImage, LSN: 4, TxID: 30, PageID: 1, Image: image},
			{Kind: storagewalrecord.CommitTransaction, LSN: 5, TxID: 30},
		},
		Witness: storagewalcommitwitness.Witness{LSN: 6, TxID: 30, CommitLSN: 5},
	}
	assertPlan(t, legacy, legacyWant)

	mixedLog, mixedData := layouts(10)
	mixed, err := Prepare(mixedLog, mixedData, mixedPrefix(t), 30, []storagewalpreparecommit.PageImage{{PageID: 1, Image: image}})
	if err != nil {
		t.Fatal(err)
	}
	mixedWant := Plan{
		Records: []storagewalrecord.Record{
			{Kind: storagewalrecord.BeginTransaction, LSN: 7, TxID: 30},
			{Kind: storagewalrecord.WritePageImage, LSN: 8, TxID: 30, PageID: 1, Image: image},
			{Kind: storagewalrecord.CommitTransaction, LSN: 9, TxID: 30},
		},
		Witness: storagewalcommitwitness.Witness{LSN: 10, TxID: 30, CommitLSN: 9},
	}
	assertPlan(t, mixed, mixedWant)

	// Exact encoded page bytes are rank-bearing and must match the returned values.
	for _, record := range mixed.Records {
		page, err := storagewalpageslot.EncodePage(56, record)
		if err != nil {
			t.Fatal(err)
		}
		decoded, present, err := storagewalpageslot.DecodePage(page)
		if err != nil || !present || !reflect.DeepEqual(decoded, record) {
			t.Fatalf("record page round trip = %+v/%t/%v", decoded, present, err)
		}
	}
	witnessPage, err := storagewalwitnesspage.EncodePage(56, mixed.Witness)
	if err != nil {
		t.Fatal(err)
	}
	decodedWitness, present, err := storagewalwitnesspage.DecodePage(witnessPage)
	if err != nil || !present || decodedWitness != mixed.Witness {
		t.Fatalf("witness page round trip = %+v/%t/%v", decodedWitness, present, err)
	}
}

func TestMixedWitnessSlotsReduceCapacity(t *testing.T) {
	log, data := layouts(8)
	got, err := Prepare(log, data, mixedPrefix(t), 30, nil)
	assertRefusal(t, got, err, storagewalpreparecommit.ErrInsufficientSlots)
}

func TestLayoutCapacityAndLegacyRefusalPrecedence(t *testing.T) {
	log, data := layouts(10)
	badLog, badData := log, data
	badLog.PageCount = 0
	badData.FirstBlock = -1
	got, err := Prepare(badLog, badData, mixedPrefix(t), 0, nil)
	assertRefusal(t, got, err, storagepagelayout.ErrInvalidLayout)

	badData = data
	badData.FirstBlock = -1
	got, err = Prepare(log, badData, mixedPrefix(t), 0, nil)
	assertRefusal(t, got, err, storagepagelayout.ErrInvalidLayout)

	wrongGeometry := data
	wrongGeometry.Geometry.BytesPerBlock = 16
	got, err = Prepare(log, wrongGeometry, nil, 0, nil)
	assertRefusal(t, got, err, storagepageioErrGeometryMismatch())

	tooSmall := log
	tooSmall.PageCount = 2
	got, err = Prepare(tooSmall, data, mixedPrefix(t), 0, nil)
	assertRefusal(t, got, err, storagewaldatalayout.ErrLogTooSmall)

	shortLog := log
	shortLog.PageCount = 8
	got, err = Prepare(shortLog, data, mixedPrefix(t), 0, nil)
	assertRefusal(t, got, err, storagewalpreparecommit.ErrInsufficientSlots)
}

func TestLegacyPrepareErrorsArePreserved(t *testing.T) {
	log, data := layouts(10)
	prefix := legacyPrefix(t)
	got, err := Prepare(log, data, prefix, 10, nil)
	assertRefusal(t, got, err, storagewalredoplan.ErrTransactionExists)

	got, err = Prepare(log, data, nil, 0, nil)
	assertRefusal(t, got, err, storagewalrecord.ErrTxID)

	image := []byte{1, 2, 3, 4, 5, 6, 7, 8}
	got, err = Prepare(log, data, nil, 7, []storagewalpreparecommit.PageImage{{PageID: -1, Image: image}})
	assertRefusal(t, got, err, storagepagelayout.ErrInvalidPage)
	got, err = Prepare(log, data, nil, 7, []storagewalpreparecommit.PageImage{{PageID: 0, Image: image[:7]}})
	assertRefusal(t, got, err, storagewalredoplan.ErrImageWidth)
	got, err = Prepare(log, data, nil, portableMaximum+1, nil)
	assertRefusal(t, got, err, storagewalrecord.ErrTxID)
}

func TestPlanOwnsPrefixAndProposedImages(t *testing.T) {
	log, data := layouts(12)
	prefixPages := [][]byte{
		pageForRecord(t, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 10}),
		pageForRecord(t, storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 10, PageID: 0, Image: []byte{9, 8, 7, 6, 5, 4, 3, 2}}),
		pageForRecord(t, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 10}),
	}
	prefix := scannedEntries(t, prefixPages...)
	prefixBefore := make([]storagewalwitnessentry.Entry, len(prefix))
	copy(prefixBefore, prefix)
	prefixBefore[1].Record.Image = append([]byte(nil), prefix[1].Record.Image...)
	inputImage := []byte{1, 2, 3, 4, 5, 6, 7, 8}
	inputBefore := append([]byte(nil), inputImage...)
	images := []storagewalpreparecommit.PageImage{{PageID: 1, Image: inputImage}}
	plan, err := Prepare(log, data, prefix, 20, images)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(prefix, prefixBefore) || !bytes.Equal(prefix[1].Record.Image, prefixBefore[1].Record.Image) {
		t.Fatal("Prepare modified the prefix or its image")
	}
	inputImage[0] ^= 0xff
	if !bytes.Equal(plan.Records[1].Image, inputBefore) {
		t.Fatalf("proposed image aliases caller: %v", plan.Records[1].Image)
	}
	plan.Records[1].Image[1] ^= 0xff
	if images[0].Image[1] != inputBefore[1] {
		t.Fatal("returned proposed image aliases caller input")
	}
}

func storagepageioErrGeometryMismatch() error {
	return storagepageio.ErrGeometryMismatch
}

func TestGuidedPrepareMatchesIndependentComposition(t *testing.T) {
	rng := rand.New(rand.NewSource(0x12d6b2c1))
	legacy := legacyPrefix(t)
	mixed := mixedPrefix(t)
	for index := 0; index < 100_000; index++ {
		logPages := int64(3 + rng.Intn(12))
		log, data := layouts(logPages)
		txID := uint64(1 + rng.Intn(32))
		prefix := []storagewalwitnessentry.Entry(nil)
		mode := index % 3
		switch mode {
		case 1:
			prefix = legacy
		case 2:
			prefix = mixed
		}
		imageCount := rng.Intn(3)
		images := make([]storagewalpreparecommit.PageImage, imageCount)
		for imageIndex := range images {
			images[imageIndex] = storagewalpreparecommit.PageImage{PageID: int64(rng.Intn(6) - 1), Image: bytes.Repeat([]byte{byte(index + imageIndex)}, 8)}
		}
		if index%17 == 0 && imageCount != 0 {
			images[0].Image = images[0].Image[:7]
		}
		actual, actualErr := Prepare(log, data, prefix, txID, images)
		model, modelErr := modelPrepare(log, data, prefix, txID, images)
		if actualErr != modelErr || !reflect.DeepEqual(actual, model) {
			t.Fatalf("iteration %d differs: actual %+v/%v model %+v/%v", index, actual, actualErr, model, modelErr)
		}
	}
}

func FuzzPrepareWitnessPlan(f *testing.F) {
	for _, seed := range [][]byte{{0}, {1, 4, 1, 0}, {2, 7, 0, 1}, {3, 0, 0, 0, 0}, {255, 1, 2, 3}, {2, 11, 9, 0, 1}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 64 {
			t.Skip()
		}
		selector := byte(0)
		if len(raw) != 0 {
			selector = raw[0]
		}
		logPages := int64(3 + selector%12)
		log, data := layouts(logPages)
		prefixes := [][]storagewalwitnessentry.Entry{nil, legacyPrefix(t), mixedPrefix(t)}
		prefix := prefixes[int(selector)%len(prefixes)]
		txID := uint64(1 + selector%40)
		var images []storagewalpreparecommit.PageImage
		if len(raw) > 1 && raw[1]&1 != 0 {
			image := bytes.Repeat([]byte{selector}, 8)
			pageID := int64(0)
			if len(raw) > 2 {
				pageID = int64(raw[2] % 6)
			}
			images = []storagewalpreparecommit.PageImage{{PageID: pageID, Image: image}}
		}
		if len(raw) > 3 && raw[3]&1 != 0 && len(images) != 0 {
			images[0].Image = images[0].Image[:7]
		}
		var prefixBefore []storagewalwitnessentry.Entry
		if prefix != nil {
			prefixBefore = make([]storagewalwitnessentry.Entry, len(prefix))
			copy(prefixBefore, prefix)
		}
		for index := range prefixBefore {
			if prefixBefore[index].Record.Image != nil {
				prefixBefore[index].Record.Image = append([]byte(nil), prefix[index].Record.Image...)
			}
		}
		var imageBefore []storagewalpreparecommit.PageImage
		if images != nil {
			imageBefore = make([]storagewalpreparecommit.PageImage, len(images))
			copy(imageBefore, images)
		}
		for index := range imageBefore {
			imageBefore[index].Image = append([]byte(nil), images[index].Image...)
		}
		actual, actualErr := Prepare(log, data, prefix, txID, images)
		model, modelErr := modelPrepare(log, data, prefix, txID, images)
		if actualErr != modelErr || !reflect.DeepEqual(actual, model) {
			t.Fatalf("actual %+v/%v differs from model %+v/%v", actual, actualErr, model, modelErr)
		}
		if !reflect.DeepEqual(prefix, prefixBefore) || !reflect.DeepEqual(images, imageBefore) {
			t.Fatal("preparation mutated caller-owned inputs")
		}
	})
}

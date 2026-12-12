package storagebplusroottransaction

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusleafsplit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-split"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagebplusrootwriteplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-write-plan"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery"
)

const (
	pageWidth       = int64(64)
	blockWidth      = int64(8)
	logPages        = int64(16)
	dataPages       = int64(64)
	logBlocksPage   = int64(14)
	dataBlocksPage  = pageWidth / blockWidth
	checkpointBPP   = int64(5)
	logFirst        = int64(0)
	dataFirst       = logPages * logBlocksPage
	checkpointFirst = dataFirst + dataPages*dataBlocksPage
	totalBlocks     = checkpointFirst + 2*checkpointBPP
	catalogID       = int64(1)
	rootID          = int64(5)
	rightID         = int64(6)
	newRootID       = int64(7)
)

type layouts struct{ log, data, checkpoint storagepagelayout.Layout }

func testLayouts() layouts {
	g := blockdevicecontract.Geometry{BlockCount: totalBlocks, BytesPerBlock: blockWidth}
	return layouts{
		log:        storagepagelayout.Layout{Geometry: g, FirstBlock: logFirst, PageCount: logPages, BlocksPerPage: logBlocksPage},
		data:       storagepagelayout.Layout{Geometry: g, FirstBlock: dataFirst, PageCount: dataPages, BlocksPerPage: dataBlocksPage},
		checkpoint: storagepagelayout.Layout{Geometry: g, FirstBlock: checkpointFirst, PageCount: 2, BlocksPerPage: checkpointBPP},
	}
}

type observedDevice struct {
	inner          blockdevicecontract.Device
	reads          []int64
	readErrBlock   int64
	failRead       bool
	shortRead      bool
	writes         int
	flushes        int
	failWrite      int
	failWriteAfter bool
	failFlush      int
	failFlushAfter bool
	errInjected    error
}

func observe(inner blockdevicecontract.Device) *observedDevice {
	return &observedDevice{inner: inner, errInjected: errors.New("injected device refusal")}
}
func (d *observedDevice) Geometry() blockdevicecontract.Geometry { return d.inner.Geometry() }
func (d *observedDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if d.failRead && block == d.readErrBlock {
		return nil, d.errInjected
	}
	if d.shortRead && block == d.readErrBlock {
		return []byte{1}, nil
	}
	return d.inner.ReadBlock(block)
}
func (d *observedDevice) WriteBlock(block int64, data []byte) error {
	d.writes++
	fail := d.failWrite != 0 && d.writes == d.failWrite
	if fail && !d.failWriteAfter {
		return d.errInjected
	}
	err := d.inner.WriteBlock(block, data)
	if err != nil {
		return err
	}
	if fail {
		return d.errInjected
	}
	return nil
}
func (d *observedDevice) Flush() error {
	d.flushes++
	fail := d.failFlush != 0 && d.flushes == d.failFlush
	if fail && !d.failFlushAfter {
		return d.errInjected
	}
	err := d.inner.Flush()
	if err != nil {
		return err
	}
	if fail {
		return d.errInjected
	}
	return nil
}
func (d *observedDevice) resetObservations() { d.reads = nil; d.writes = 0; d.flushes = 0 }

func fresh(t *testing.T) (*memoryblockdevice.Memory, layouts) {
	t.Helper()
	l := testLayouts()
	device, err := memoryblockdevice.New(l.log.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := storagewalcheckpointpublication.Initialize(device, l.log, l.data, l.checkpoint); err != nil {
		t.Fatalf("initialize checkpoint: %v", err)
	}
	return device, l
}

func runSeed(t *testing.T, device blockdevicecontract.Device, l layouts, tx uint64) (Result, error) {
	t.Helper()
	return Seed(device, l.log, l.data, l.checkpoint, 1, tx, catalogID, rootID)
}
func runUpsert(t *testing.T, device blockdevicecontract.Device, l layouts, tx uint64, key, value []byte) (Result, error) {
	t.Helper()
	return Upsert(device, l.log, l.data, l.checkpoint, 1, tx, storagebplusrootwriteplan.Destinations{Catalog: catalogID, RightLeaf: rightID, NewRoot: newRootID}, key, value)
}
func filledRoot(t *testing.T) (*memoryblockdevice.Memory, layouts) {
	t.Helper()
	device, l := fresh(t)
	if _, err := runSeed(t, device, l, 1); err != nil {
		t.Fatal(err)
	}
	if _, err := runUpsert(t, device, l, 2, []byte("a"), []byte("1")); err != nil {
		t.Fatal(err)
	}
	if _, err := runUpsert(t, device, l, 3, []byte("b"), []byte("2")); err != nil {
		t.Fatal(err)
	}
	return device, l
}
func pageAt(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout, id int64) []byte {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	page, err := pager.ReadPage(id)
	if err != nil {
		t.Fatal(err)
	}
	return page
}
func writePage(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout, id int64, page []byte) {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := pager.WritePage(id, page); err != nil {
		t.Fatal(err)
	}
	if err := pager.Flush(); err != nil {
		t.Fatal(err)
	}
}
func pageFirstBlock(l layouts, id int64) int64 { return l.data.FirstBlock + id*l.data.BlocksPerPage }
func pageReadBlocks(l layouts, ids ...int64) []int64 {
	var blocks []int64
	for _, id := range ids {
		for offset := int64(0); offset < l.data.BlocksPerPage; offset++ {
			blocks = append(blocks, pageFirstBlock(l, id)+offset)
		}
	}
	return blocks
}

func TestSeedFillSplitAndRestartReopen(t *testing.T) {
	device, l := fresh(t)
	spy := observe(device)
	result, err := runSeed(t, spy, l, 1)
	if err != nil {
		t.Fatal(err)
	}
	if result.PlannedRootID != rootID || result.Commit.Checkpoint.Epoch != 1 || result.Commit.Commit.Log.AcknowledgedRecords != 4 || result.Commit.Commit.Data.AcknowledgedWrites != 2 {
		t.Fatalf("seed result=%+v", result)
	}
	assertCommittedImages(t, result, spy, l, []int64{rootID, catalogID})
	wantSeedReads := pageReadBlocks(l, catalogID, rootID)
	if !reflect.DeepEqual(spy.reads[:len(wantSeedReads)], wantSeedReads) {
		t.Fatalf("seed preflight page order=%v", spy.reads[:len(wantSeedReads)])
	}
	if value, ok, err := storagebpluscataloglookup.Lookup(device, l.data, catalogID, []byte("a")); err != nil || ok || value != nil {
		t.Fatalf("empty seeded tree: %q %v %v", value, ok, err)
	}

	spy.resetObservations()
	for tx, item := range []struct{ key, value string }{{"a", "1"}, {"b", "2"}} {
		if tx == 0 {
			result, err = Upsert(spy, l.log, l.data, l.checkpoint, 1, uint64(tx+2), storagebplusrootwriteplan.Destinations{Catalog: catalogID, RightLeaf: -1, NewRoot: -1}, []byte(item.key), []byte(item.value))
		} else {
			result, err = runUpsert(t, spy, l, uint64(tx+2), []byte(item.key), []byte(item.value))
		}
		if err != nil {
			t.Fatalf("fitting upsert %q: %v", item.key, err)
		}
		if result.PlannedRootID != rootID || result.Commit.Commit.Log.AcknowledgedRecords != 3 || result.Commit.Commit.Data.AcknowledgedWrites != 1 {
			t.Fatalf("fitting receipt %q: %+v", item.key, result)
		}
		assertCommittedImages(t, result, spy, l, []int64{rootID})
	}

	spy.resetObservations()
	result, err = runUpsert(t, spy, l, 4, []byte("c"), []byte("3"))
	if err != nil {
		t.Fatalf("first split: %v", err)
	}
	if result.PlannedRootID != newRootID || result.Commit.Commit.Log.AcknowledgedRecords != 6 || result.Commit.Commit.Data.AcknowledgedWrites != 4 {
		t.Fatalf("split result=%+v", result)
	}
	assertCommittedImages(t, result, spy, l, []int64{rootID, rightID, newRootID, catalogID})
	wantReads := pageReadBlocks(l, catalogID, rootID, rightID, newRootID)
	if !reflect.DeepEqual(spy.reads[:len(wantReads)], wantReads) {
		t.Fatalf("split preflight order=%v want %v", spy.reads[:len(wantReads)], wantReads)
	}
	if got, err := storagebplusrootpage.Decode(pageAt(t, device, l.data, catalogID)); err != nil || got.PageID != newRootID || !got.Present {
		t.Fatalf("catalog after split=%+v %v", got, err)
	}
	for _, key := range []string{"a", "b", "c"} {
		value, ok, err := storagebpluscataloglookup.Lookup(device, l.data, catalogID, []byte(key))
		if err != nil || !ok || !bytes.Equal(value, []byte(map[string]string{"a": "1", "b": "2", "c": "3"}[key])) {
			t.Fatalf("lookup %s=%q %v %v", key, value, ok, err)
		}
	}
	internal, err := storagebplusinternalpage.Decode(pageAt(t, device, l.data, newRootID))
	if err != nil || internal.LeftPage != rootID || len(internal.Separators) != 1 || internal.Separators[0].RightPage != rightID {
		t.Fatalf("split root=%+v %v", internal, err)
	}
	left, err := storagebplusleafpage.Decode(pageAt(t, device, l.data, rootID))
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Decode(pageAt(t, device, l.data, rightID))
	if err != nil {
		t.Fatal(err)
	}
	entries := append(append([]storagebplusleafpage.Entry(nil), left.Entries...), right.Entries...)
	if len(entries) != 3 || string(entries[0].Key) != "a" || string(entries[1].Key) != "b" || string(entries[2].Key) != "c" {
		t.Fatalf("split leaf order=%+v / %+v", left, right)
	}

	restarted, err := device.Restart()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := storagewalrecovery.Recover(restarted, l.log, l.data); err != nil {
		t.Fatalf("restart recovery: %v", err)
	}
	for _, key := range []string{"a", "b", "c"} {
		value, ok, err := storagebpluscataloglookup.Lookup(restarted, l.data, catalogID, []byte(key))
		if err != nil || !ok || string(value) != map[string]string{"a": "1", "b": "2", "c": "3"}[key] {
			t.Fatalf("reopened %s=%q %v %v", key, value, ok, err)
		}
	}
}

func assertCommittedImages(t *testing.T, result Result, device blockdevicecontract.Device, l layouts, wantIDs []int64) {
	t.Helper()
	var records []storagewalrecord.Record
	for _, record := range result.Commit.Commit.Log.Committed {
		if record.Kind == storagewalrecord.WritePageImage {
			records = append(records, record)
		}
	}
	if len(records) != len(wantIDs) {
		t.Fatalf("committed image count=%d want %d", len(records), len(wantIDs))
	}
	for i, id := range wantIDs {
		if records[i].PageID != id {
			t.Fatalf("WAL image %d page=%d want %d", i, records[i].PageID, id)
		}
		if !bytes.Equal(records[i].Image, pageAt(t, device, l.data, id)) {
			t.Fatalf("WAL image %d differs from persisted page %d", i, id)
		}
	}
}

func TestPlanningRefusalsAreEffectFree(t *testing.T) {
	t.Run("occupied catalog", func(t *testing.T) {
		device, l := fresh(t)
		if _, err := runSeed(t, device, l, 1); err != nil {
			t.Fatal(err)
		}
		spy := observe(device)
		before := pageAt(t, spy, l.data, catalogID)
		result, err := runSeed(t, spy, l, 2)
		if !errors.Is(err, ErrCatalogOccupied) || !reflect.DeepEqual(result, Result{}) {
			t.Fatalf("result=%+v err=%v", result, err)
		}
		if spy.writes != 0 || spy.flushes != 0 || !bytes.Equal(before, pageAt(t, device, l.data, catalogID)) {
			t.Fatalf("refusal had effects %d/%d", spy.writes, spy.flushes)
		}
	})
	t.Run("occupied seed target", func(t *testing.T) {
		device, l := fresh(t)
		occupied := bytes.Repeat([]byte{0x31}, int(pageWidth))
		writePage(t, device, l.data, rootID, occupied)
		spy := observe(device)
		result, err := runSeed(t, spy, l, 1)
		if !errors.Is(err, ErrAllocatedPageOccupied) || !reflect.DeepEqual(result, Result{}) || spy.writes != 0 || spy.flushes != 0 {
			t.Fatalf("result=%+v err=%v effects=%d/%d", result, err, spy.writes, spy.flushes)
		}
	})
	t.Run("occupied split target", func(t *testing.T) {
		device, l := fresh(t)
		if _, err := runSeed(t, device, l, 1); err != nil {
			t.Fatal(err)
		}
		if _, err := runUpsert(t, device, l, 2, []byte("a"), []byte("1")); err != nil {
			t.Fatal(err)
		}
		if _, err := runUpsert(t, device, l, 3, []byte("b"), []byte("2")); err != nil {
			t.Fatal(err)
		}
		writePage(t, device, l.data, rightID, bytes.Repeat([]byte{0x44}, int(pageWidth)))
		spy := observe(device)
		result, err := runUpsert(t, spy, l, 4, []byte("c"), []byte("3"))
		if !errors.Is(err, ErrAllocatedPageOccupied) || !reflect.DeepEqual(result, Result{}) || spy.writes != 0 || spy.flushes != 0 {
			t.Fatalf("result=%+v err=%v effects=%d/%d", result, err, spy.writes, spy.flushes)
		}
		want := pageReadBlocks(l, catalogID, rootID, rightID)
		if !reflect.DeepEqual(spy.reads[:len(want)], want) {
			t.Fatalf("target refusal read order=%v", spy.reads[:len(want)])
		}
	})
	t.Run("occupied new root target", func(t *testing.T) {
		device, l := fresh(t)
		if _, err := runSeed(t, device, l, 1); err != nil {
			t.Fatal(err)
		}
		if _, err := runUpsert(t, device, l, 2, []byte("a"), []byte("1")); err != nil {
			t.Fatal(err)
		}
		if _, err := runUpsert(t, device, l, 3, []byte("b"), []byte("2")); err != nil {
			t.Fatal(err)
		}
		writePage(t, device, l.data, newRootID, bytes.Repeat([]byte{0x55}, int(pageWidth)))
		spy := observe(device)
		result, err := runUpsert(t, spy, l, 4, []byte("c"), []byte("3"))
		if !errors.Is(err, ErrAllocatedPageOccupied) || !reflect.DeepEqual(result, Result{}) || spy.writes != 0 || spy.flushes != 0 {
			t.Fatalf("result=%+v err=%v effects=%d/%d", result, err, spy.writes, spy.flushes)
		}
		want := pageReadBlocks(l, catalogID, rootID, rightID, newRootID)
		if !reflect.DeepEqual(spy.reads[:len(want)], want) {
			t.Fatalf("target read order=%v", spy.reads[:len(want)])
		}
	})
	t.Run("vacant upsert", func(t *testing.T) {
		device, l := fresh(t)
		spy := observe(device)
		result, err := runUpsert(t, spy, l, 1, []byte("a"), []byte("v"))
		if !errors.Is(err, storagebplusrootwriteplan.ErrRootMissing) || !reflect.DeepEqual(result, Result{}) || spy.writes != 0 || spy.flushes != 0 {
			t.Fatalf("result=%+v err=%v effects=%d/%d", result, err, spy.writes, spy.flushes)
		}
	})
	t.Run("catalog self-link", func(t *testing.T) {
		device, l := fresh(t)
		self, err := storagebplusrootpage.Encode(pageWidth, catalogID)
		if err != nil {
			t.Fatal(err)
		}
		writePage(t, device, l.data, catalogID, self)
		spy := observe(device)
		result, err := runUpsert(t, spy, l, 1, []byte("a"), []byte("v"))
		if !errors.Is(err, storagebplusrootwriteplan.ErrPageAlias) || !reflect.DeepEqual(result, Result{}) || spy.writes != 0 || spy.flushes != 0 {
			t.Fatalf("result=%+v err=%v effects=%d/%d", result, err, spy.writes, spy.flushes)
		}
		want := pageReadBlocks(l, catalogID)
		if !reflect.DeepEqual(spy.reads[:len(want)], want) {
			t.Fatalf("self-link read order=%v", spy.reads[:len(want)])
		}
	})
}

func TestOccupiedSplitAllocationTargetNeverOverwritten(t *testing.T) {
	device, l := filledRoot(t)
	writePage(t, device, l.data, rightID, bytes.Repeat([]byte{0x44}, int(pageWidth)))
	spy := observe(device)
	result, err := runUpsert(t, spy, l, 4, []byte("c"), []byte("3"))
	if !errors.Is(err, ErrAllocatedPageOccupied) || !reflect.DeepEqual(result, Result{}) || spy.writes != 0 || spy.flushes != 0 {
		t.Fatal("ASSERT: occupied split target was overwritten")
	}
}

func TestSplitTransactionIncludesCatalogSwitch(t *testing.T) {
	device, l := fresh(t)
	if _, err := runSeed(t, device, l, 1); err != nil {
		t.Fatal(err)
	}
	rootImage, err := storagebplusleafpage.Encode(pageWidth, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("1")}, {Key: []byte("b"), Value: []byte("2")}}})
	if err != nil {
		t.Fatal(err)
	}
	writePage(t, device, l.data, rootID, rootImage)
	result, err := runUpsert(t, device, l, 2, []byte("c"), []byte("3"))
	if err != nil || result.PlannedRootID != newRootID {
		t.Fatalf("split result=%+v err=%v", result, err)
	}
	var ids []int64
	for _, record := range result.Commit.Commit.Log.Committed {
		if record.Kind == storagewalrecord.WritePageImage {
			ids = append(ids, record.PageID)
		}
	}
	if !reflect.DeepEqual(ids, []int64{rootID, rightID, newRootID, catalogID}) {
		t.Fatal("ASSERT: split transaction omitted catalog switch")
	}
	rootState, err := storagebplusrootpage.Decode(pageAt(t, device, l.data, catalogID))
	if err != nil || !rootState.Present || rootState.PageID != newRootID {
		t.Fatal("ASSERT: split transaction omitted catalog switch")
	}
	value, ok, err := storagebpluscataloglookup.Lookup(device, l.data, catalogID, []byte("c"))
	if err != nil || !ok || string(value) != "3" {
		t.Fatal("ASSERT: split transaction omitted catalog switch")
	}
}

func TestPagerAndCatalogErrorsPrecedePlanningAndWrites(t *testing.T) {
	device, l := fresh(t)
	if _, err := runSeed(t, device, l, 1); err != nil {
		t.Fatal(err)
	}
	readFailure := observe(device)
	readFailure.failRead = true
	readFailure.readErrBlock = pageFirstBlock(l, catalogID)
	if result, err := runUpsert(t, readFailure, l, 2, []byte("a"), []byte("v")); !errors.Is(err, readFailure.errInjected) || !reflect.DeepEqual(result, Result{}) || readFailure.writes != 0 || readFailure.flushes != 0 {
		t.Fatalf("catalog read failure result=%+v err=%v effects=%d/%d", result, err, readFailure.writes, readFailure.flushes)
	}
	seedReadFailure := observe(device)
	seedReadFailure.failRead = true
	seedReadFailure.readErrBlock = pageFirstBlock(l, catalogID)
	if result, err := Seed(seedReadFailure, l.log, l.data, l.checkpoint, 1, 2, catalogID, rootID); !errors.Is(err, seedReadFailure.errInjected) || !reflect.DeepEqual(result, Result{}) || seedReadFailure.writes != 0 || seedReadFailure.flushes != 0 {
		t.Fatalf("seed catalog read result=%+v err=%v", result, err)
	}
	short := observe(device)
	short.shortRead = true
	short.readErrBlock = pageFirstBlock(l, catalogID)
	if result, err := runUpsert(t, short, l, 2, []byte("a"), []byte("v")); !errors.Is(err, storagepageio.ErrBlockWidthMismatch) || !reflect.DeepEqual(result, Result{}) || short.writes != 0 || short.flushes != 0 {
		t.Fatalf("short catalog read result=%+v err=%v effects=%d/%d", result, err, short.writes, short.flushes)
	}
	badCatalog := bytes.Repeat([]byte{0x01}, int(pageWidth))
	writePage(t, device, l.data, catalogID, badCatalog)
	corrupt := observe(device)
	if result, err := runUpsert(t, corrupt, l, 2, []byte("a"), []byte("v")); !errors.Is(err, storagebplusrootpage.ErrRootPadding) || !reflect.DeepEqual(result, Result{}) || corrupt.writes != 0 || corrupt.flushes != 0 {
		t.Fatalf("catalog decode result=%+v err=%v effects=%d/%d", result, err, corrupt.writes, corrupt.flushes)
	}
	device2, l2 := fresh(t)
	rootReadFailure := observe(device2)
	rootReadFailure.failRead = true
	rootReadFailure.readErrBlock = pageFirstBlock(l2, rootID)
	if result, err := runSeed(t, rootReadFailure, l2, 1); !errors.Is(err, rootReadFailure.errInjected) || !reflect.DeepEqual(result, Result{}) || rootReadFailure.writes != 0 || rootReadFailure.flushes != 0 {
		t.Fatalf("seed target read result=%+v err=%v effects=%d/%d", result, err, rootReadFailure.writes, rootReadFailure.flushes)
	}
	device3, l3 := fresh(t)
	if _, err := runSeed(t, device3, l3, 1); err != nil {
		t.Fatal(err)
	}
	badRoot := bytes.Repeat([]byte{0x01}, int(pageWidth))
	writePage(t, device3, l3.data, rootID, badRoot)
	rootDecodeFailure := observe(device3)
	if result, err := runUpsert(t, rootDecodeFailure, l3, 2, []byte("a"), []byte("v")); !errors.Is(err, storageslottedpage.ErrPageMagic) || !reflect.DeepEqual(result, Result{}) || rootDecodeFailure.writes != 0 || rootDecodeFailure.flushes != 0 {
		t.Fatalf("root decode result=%+v err=%v effects=%d/%d", result, err, rootDecodeFailure.writes, rootDecodeFailure.flushes)
	}
	invalid := l.data
	invalid.PageCount = -1
	invalidPager := observe(device2)
	if result, err := Seed(invalidPager, l2.log, invalid, l2.checkpoint, 1, 1, catalogID, rootID); !errors.Is(err, storagepagelayout.ErrInvalidLayout) || !reflect.DeepEqual(result, Result{}) || len(invalidPager.reads) != 0 || invalidPager.writes != 0 || invalidPager.flushes != 0 {
		t.Fatalf("pager open result=%+v err=%v effects=%d/%d reads=%d", result, err, invalidPager.writes, invalidPager.flushes, len(invalidPager.reads))
	}
	invalidUpsert := observe(device2)
	if result, err := Upsert(invalidUpsert, l2.log, invalid, l2.checkpoint, 1, 1, storagebplusrootwriteplan.Destinations{Catalog: catalogID}, []byte("a"), []byte("v")); !errors.Is(err, storagepagelayout.ErrInvalidLayout) || !reflect.DeepEqual(result, Result{}) || len(invalidUpsert.reads) != 0 || invalidUpsert.writes != 0 {
		t.Fatalf("upsert pager open result=%+v err=%v", result, err)
	}
	badSeedCatalog := bytes.Repeat([]byte{0x01}, int(pageWidth))
	writePage(t, device2, l2.data, catalogID, badSeedCatalog)
	seedDecode := observe(device2)
	if result, err := runSeed(t, seedDecode, l2, 1); !errors.Is(err, storagebplusrootpage.ErrRootPadding) || !reflect.DeepEqual(result, Result{}) || seedDecode.writes != 0 || seedDecode.flushes != 0 {
		t.Fatalf("seed catalog decode result=%+v err=%v", result, err)
	}
	device4, l4 := fresh(t)
	seedPlanID := observe(device4)
	if result, err := Seed(seedPlanID, l4.log, l4.data, l4.checkpoint, 1, 1, catalogID, 9_007_199_254_740_991); !errors.Is(err, storagebplusrootwriteplan.ErrPageID) || !reflect.DeepEqual(result, Result{}) || seedPlanID.writes != 0 || seedPlanID.flushes != 0 {
		t.Fatalf("seed plan ID result=%+v err=%v", result, err)
	}
}

func TestUpsertReadAndPlannerRefusalsHaveNoEffects(t *testing.T) {
	device, l := filledRoot(t)
	rootRead := observe(device)
	rootRead.failRead = true
	rootRead.readErrBlock = pageFirstBlock(l, rootID)
	if result, err := runUpsert(t, rootRead, l, 4, []byte("c"), []byte("3")); !errors.Is(err, rootRead.errInjected) || !reflect.DeepEqual(result, Result{}) || rootRead.writes != 0 || rootRead.flushes != 0 {
		t.Fatalf("root read result=%+v err=%v", result, err)
	}
	linked, err := storagebplusleafpage.Encode(pageWidth, storagebplusleafpage.Leaf{NextPage: 3, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("1")}}})
	if err != nil {
		t.Fatal(err)
	}
	writePage(t, device, l.data, rootID, linked)
	linkedSpy := observe(device)
	if result, err := runUpsert(t, linkedSpy, l, 4, []byte("c"), []byte("3")); !errors.Is(err, storagebplusrootwriteplan.ErrRootIsLinked) || !reflect.DeepEqual(result, Result{}) || linkedSpy.writes != 0 || linkedSpy.flushes != 0 {
		t.Fatalf("linked root result=%+v err=%v", result, err)
	}
}

func TestSplitDestinationReadFailuresAreEffectFree(t *testing.T) {
	for _, target := range []struct {
		name string
		id   int64
	}{
		{name: "right leaf", id: rightID},
		{name: "new root", id: newRootID},
	} {
		t.Run(target.name, func(t *testing.T) {
			device, l := filledRoot(t)
			spy := observe(device)
			spy.failRead = true
			spy.readErrBlock = pageFirstBlock(l, target.id)

			result, err := runUpsert(t, spy, l, 4, []byte("c"), []byte("3"))
			if !errors.Is(err, spy.errInjected) || !reflect.DeepEqual(result, Result{}) {
				t.Fatalf("result=%+v err=%v, want zero result and injected read error", result, err)
			}
			if spy.writes != 0 || spy.flushes != 0 {
				t.Fatalf("refusal effects=%d writes/%d flushes", spy.writes, spy.flushes)
			}

			want := pageReadBlocks(l, catalogID, rootID, rightID)
			if target.id == rightID {
				want = pageReadBlocks(l, catalogID, rootID)
			}
			want = append(want, pageFirstBlock(l, target.id))
			if !reflect.DeepEqual(spy.reads, want) {
				t.Fatalf("read prefix=%v want %v", spy.reads, want)
			}
		})
	}
}

func TestSplitPlanningRejectsInvalidSplitDestinations(t *testing.T) {
	for _, tc := range []struct {
		name         string
		destinations storagebplusrootwriteplan.Destinations
		want         error
	}{
		{"right_leaf", storagebplusrootwriteplan.Destinations{Catalog: catalogID, RightLeaf: -1, NewRoot: newRootID}, storagebplusleafsplit.ErrSplitLink},
		{"new_root", storagebplusrootwriteplan.Destinations{Catalog: catalogID, RightLeaf: rightID, NewRoot: -1}, storagebplusrootwriteplan.ErrPageID},
	} {
		t.Run(tc.name, func(t *testing.T) {
			device, l := filledRoot(t)
			spy := observe(device)
			result, err := Upsert(spy, l.log, l.data, l.checkpoint, 1, 4, tc.destinations, []byte("c"), []byte("3"))
			if !errors.Is(err, tc.want) || !reflect.DeepEqual(result, Result{}) || spy.writes != 0 || spy.flushes != 0 {
				t.Fatalf("plan result=%+v err=%v effects=%d/%d", result, err, spy.writes, spy.flushes)
			}
		})
	}
}

func TestSeedWriteAndBarrierFailuresRestartToCompleteOldOrNewTree(t *testing.T) {
	tests := []struct {
		name             string
		writeAt, flushAt int
		after            bool
		committed        bool
	}{
		{"before_first_write", 1, 0, false, false},
		{"write_after_media_before_response", 1, 0, true, false},
		{"first_barrier_refused", 0, 1, false, false},
		{"first_barrier_lost_ack", 0, 1, true, false},
		{"first_data_write_refused", 57, 0, false, true},
		{"first_data_write_lost_ack", 57, 0, true, true},
		{"first_data_barrier_refused", 0, 5, false, true},
		{"first_data_barrier_lost_ack", 0, 5, true, true},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			base, l := fresh(t)
			spy := observe(base)
			spy.failWrite = tc.writeAt
			spy.failWriteAfter = tc.after
			spy.failFlush = tc.flushAt
			spy.failFlushAfter = tc.after
			result, err := runSeed(t, spy, l, 1)
			if !errors.Is(err, spy.errInjected) || result.PlannedRootID != rootID {
				t.Fatalf("result=%+v err=%v", result, err)
			}
			if result.Commit.Commit.Log.AcknowledgedRecords > 4 {
				t.Fatalf("unexpected WAL prefix=%+v", result.Commit)
			}
			restarted, err := base.Restart()
			if err != nil {
				t.Fatal(err)
			}
			if _, err := storagewalrecovery.Recover(restarted, l.log, l.data); err != nil {
				t.Fatalf("recovery: %v", err)
			}
			catalog, err := storagebplusrootpage.Decode(pageAt(t, restarted, l.data, catalogID))
			if err != nil {
				t.Fatal(err)
			}
			if tc.committed {
				if !catalog.Present || catalog.PageID != rootID {
					t.Fatalf("durable committed seed did not recover catalog: %+v", catalog)
				}
			} else if catalog.Present {
				t.Fatalf("uncommitted seed became visible: %+v", catalog)
			}
			value, ok, err := storagebpluscataloglookup.Lookup(restarted, l.data, catalogID, []byte("x"))
			if err != nil || ok || value != nil {
				t.Fatalf("recovered tree=%q %v %v", value, ok, err)
			}
		})
	}
}

func TestSplitWriteAndBarrierFailuresRecoverWholeCatalogSwitch(t *testing.T) {
	for _, tc := range []struct {
		name             string
		writeAt, flushAt int
		after            bool
		newTree          bool
	}{
		{"split_log_write_refused", 1, 0, false, false},
		{"split_log_barrier_lost_ack", 0, 1, true, false},
		{"split_data_write_lost_ack", 85, 0, true, true},
		{"split_data_barrier_lost_ack", 0, 7, true, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			base, l := fresh(t)
			if _, err := runSeed(t, base, l, 1); err != nil {
				t.Fatal(err)
			}
			if _, err := runUpsert(t, base, l, 2, []byte("a"), []byte("1")); err != nil {
				t.Fatal(err)
			}
			if _, err := runUpsert(t, base, l, 3, []byte("b"), []byte("2")); err != nil {
				t.Fatal(err)
			}
			spy := observe(base)
			spy.failWrite, spy.failFlush = tc.writeAt, tc.flushAt
			spy.failWriteAfter, spy.failFlushAfter = tc.after, tc.after
			result, err := runUpsert(t, spy, l, 4, []byte("c"), []byte("3"))
			if !errors.Is(err, spy.errInjected) || result.PlannedRootID != newRootID {
				t.Fatalf("result=%+v err=%v", result, err)
			}
			if tc.newTree && len(result.Commit.Commit.Log.Committed) == 0 {
				t.Fatalf("committed split receipt absent: %+v", result.Commit)
			}
			restarted, err := base.Restart()
			if err != nil {
				t.Fatal(err)
			}
			if _, err := storagewalrecovery.Recover(restarted, l.log, l.data); err != nil {
				t.Fatalf("recovery: %v", err)
			}
			for _, key := range []string{"a", "b", "c"} {
				value, ok, lookupErr := storagebpluscataloglookup.Lookup(restarted, l.data, catalogID, []byte(key))
				want := key != "c" || tc.newTree
				if lookupErr != nil || ok != want {
					t.Fatalf("recovered key %q present=%v err=%v want=%v", key, ok, lookupErr, want)
				}
				if want && string(value) != map[string]string{"a": "1", "b": "2", "c": "3"}[key] {
					t.Fatalf("recovered key %q value=%q", key, value)
				}
			}
		})
	}
}

func FuzzRootTransactionMatchesCatalogLookup(f *testing.F) {
	f.Add([]byte("a"), []byte("1"))
	f.Add([]byte("b"), []byte("two"))
	f.Add([]byte{}, []byte{})
	f.Fuzz(func(t *testing.T, key, value []byte) {
		if len(key) > 8 || len(value) > 18 {
			t.Skip()
		}
		if len(key) == 0 {
			t.Skip()
		}
		device, l := fresh(t)
		if _, err := runSeed(t, device, l, 1); err != nil {
			t.Fatal(err)
		}
		result, err := runUpsert(t, device, l, 2, key, value)
		if err != nil {
			if errors.Is(err, storagebplusrootwriteplan.ErrRootIsLinked) {
				t.Fatalf("empty seeded root linked unexpectedly: %v", err)
			}
			t.Skip()
		}
		got, ok, err := storagebpluscataloglookup.Lookup(device, l.data, catalogID, key)
		if err != nil || !ok || !bytes.Equal(got, value) || result.PlannedRootID < 0 {
			t.Fatalf("lookup=%q present=%v err=%v result=%+v", got, ok, err, result)
		}
	})
}

var _ blockdevicecontract.Device = (*observedDevice)(nil)

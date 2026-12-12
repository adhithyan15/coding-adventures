package storagebplusleafretirementtransaction

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddsparseblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device"
	hddwritecrashcuts "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts"
	hddwritebackcache "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusdevicevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-device-validation"
	storagebplusemptyrightleafcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-empty-right-leaf-capture"
	storagebplusemptyrightleafplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-empty-right-leaf-plan"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafchainscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-chain-scan"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen"
)

const (
	blockWidth              int64 = 8
	geometryBlocks          int64 = 512
	logFirstBlock           int64 = 11
	logBlocksPerPage        int64 = 22
	dataFirstBlock          int64 = 190
	dataBlocksPerPage       int64 = 16
	checkpointFirstBlock    int64 = 330
	checkpointBlocksPerPage int64 = 5
	dataPageWidth           int64 = blockWidth * dataBlocksPerPage
	logPageWidth            int64 = blockWidth * logBlocksPerPage
	checkpointPageWidth     int64 = blockWidth * checkpointBlocksPerPage
)

var errLostBarrier = errors.New("simulated lost barrier acknowledgement")
var errInjectedDataWrite = errors.New("simulated data replay write refusal")

type diskFixture struct {
	base                  *hddsparseblockdevice.Device
	log, data, checkpoint storagepagelayout.Layout
	pages                 map[int64][]byte
	lastEmpty             bool
}

type testDevice struct {
	base          *hddsparseblockdevice.Device
	cutAt         int
	cut           hddwritebackcache.BarrierCut
	flushes       int
	writes        int
	writeIDs      []int64
	barrierWrites []int
	failWriteAt   int
}

func (device *testDevice) Geometry() blockdevicecontract.Geometry { return device.base.Geometry() }
func (device *testDevice) ReadBlock(id int64) ([]byte, error)     { return device.base.ReadBlock(id) }
func (device *testDevice) WriteBlock(id int64, data []byte) error {
	device.writes++
	device.writeIDs = append(device.writeIDs, id)
	if device.failWriteAt != 0 && device.writes == device.failWriteAt {
		return errInjectedDataWrite
	}
	return device.base.WriteBlock(id, data)
}
func (device *testDevice) Flush() error {
	device.flushes++
	device.barrierWrites = append(device.barrierWrites, device.writes-sum(device.barrierWrites))
	if device.flushes == device.cutAt {
		receipt, err := device.base.FlushWithCut(device.cut)
		if err != nil {
			return err
		}
		if !receipt.Acknowledged {
			return errLostBarrier
		}
		return nil
	}
	return device.base.Flush()
}

func sum(values []int) int {
	total := 0
	for _, value := range values {
		total += value
	}
	return total
}

func makeDisk(t *testing.T, lastEmpty bool) diskFixture {
	t.Helper()
	geometry := hddgeometry.Geometry{Cylinders: 16, Surfaces: 2, SectorsPerTrack: 16}
	base, err := hddsparseblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	logical, err := geometry.BlockGeometry()
	if err != nil {
		t.Fatal(err)
	}
	log := storagepagelayout.Layout{Geometry: logical, FirstBlock: logFirstBlock, PageCount: 8, BlocksPerPage: logBlocksPerPage}
	data := storagepagelayout.Layout{Geometry: logical, FirstBlock: dataFirstBlock, PageCount: 8, BlocksPerPage: dataBlocksPerPage}
	checkpoint := storagepagelayout.Layout{Geometry: logical, FirstBlock: checkpointFirstBlock, PageCount: 2, BlocksPerPage: checkpointBlocksPerPage}
	pages := makeTreePages(t, lastEmpty)
	pager, err := storagepageio.Open(base, data)
	if err != nil {
		t.Fatal(err)
	}
	for pageID, image := range pages {
		if _, err := pager.WritePage(pageID, image); err != nil {
			t.Fatal(err)
		}
	}
	ready, err := storagewalcheckpointslot.Stage(storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1})
	if err != nil {
		t.Fatal(err)
	}
	ready[storagewalcheckpointslot.GuardOffset] = 0
	checkpointPager, err := storagepageio.Open(base, checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := checkpointPager.WritePage(0, ready); err != nil {
		t.Fatal(err)
	}
	for _, sentinel := range []struct {
		block int64
		data  []byte
	}{
		{logFirstBlock - 1, []byte("leftwal!")},
		{logFirstBlock + 8*logBlocksPerPage, []byte("rightwal")},
		{dataFirstBlock - 1, []byte("leftdata")},
		{dataFirstBlock + 8*dataBlocksPerPage, []byte("rghtdata")},
		{checkpointFirstBlock - 1, []byte("leftckpt")},
		{checkpointFirstBlock + 2*checkpointBlocksPerPage, []byte("rightckp")},
		{510, []byte("outside!")},
	} {
		if err := base.WriteBlock(sentinel.block, sentinel.data); err != nil {
			t.Fatal(err)
		}
	}
	if err := base.Flush(); err != nil {
		t.Fatal(err)
	}
	return diskFixture{base: base, log: log, data: data, checkpoint: checkpoint, pages: pages, lastEmpty: lastEmpty}
}

func makeTreePages(t *testing.T, lastEmpty bool) map[int64][]byte {
	t.Helper()
	parent, err := storagebplusinternalpage.Encode(dataPageWidth, storagebplusinternalpage.Internal{
		LeftPage: 2,
		Separators: []storagebplusinternalpage.Separator{
			{Key: []byte("m"), RightPage: 3},
			{Key: []byte("t"), RightPage: 4},
			{Key: []byte("z"), RightPage: 5},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	catalog, err := storagebplusrootpage.Encode(dataPageWidth, 1)
	if err != nil {
		t.Fatal(err)
	}
	leaf := func(next int64, entries ...storagebplusleafpage.Entry) []byte {
		t.Helper()
		image, err := storagebplusleafpage.Encode(dataPageWidth, storagebplusleafpage.Leaf{NextPage: next, Entries: entries})
		if err != nil {
			t.Fatal(err)
		}
		return image
	}
	page4 := leaf(5)
	page5 := leaf(storagebplusleafpage.NoNextPage, storagebplusleafpage.Entry{Key: []byte("zz"), Value: []byte("right")})
	if lastEmpty {
		page4 = leaf(5, storagebplusleafpage.Entry{Key: []byte("w"), Value: []byte("last-left")})
		page5 = leaf(storagebplusleafpage.NoNextPage)
	}
	return map[int64][]byte{
		0: catalog,
		1: parent,
		2: leaf(3, storagebplusleafpage.Entry{Key: []byte("b"), Value: []byte("leftmost")}),
		3: leaf(4, storagebplusleafpage.Entry{Key: []byte("n"), Value: []byte("middle")}),
		4: page4,
		5: page5,
	}
}

func restart(t *testing.T, base *hddsparseblockdevice.Device) *hddsparseblockdevice.Device {
	t.Helper()
	out, err := base.Restart()
	if err != nil {
		t.Fatal(err)
	}
	return out
}

func page(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout, pageID int64) []byte {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	image, err := pager.ReadPage(pageID)
	if err != nil {
		t.Fatal(err)
	}
	return image
}

func assertTreeState(t *testing.T, device blockdevicecontract.Device, f diskFixture, retired bool) {
	t.Helper()
	report, err := storagebplusdevicevalidation.Validate(device, f.data, 0)
	if err != nil {
		t.Fatalf("tree validation failed: %v", err)
	}
	wantPages := 5
	wantLeaves := 4
	if retired {
		wantPages, wantLeaves = 4, 3
	}
	if report.Pages != wantPages || report.Leaves != wantLeaves {
		t.Fatalf("tree report=%+v want pages/leaves=%d/%d", report, wantPages, wantLeaves)
	}
	parent, err := storagebplusinternalpage.Decode(page(t, device, f.data, 1))
	if err != nil {
		t.Fatal(err)
	}
	leftID := int64(3)
	if f.lastEmpty {
		leftID = 4
	}
	left, err := storagebplusleafpage.Decode(page(t, device, f.data, leftID))
	if err != nil {
		t.Fatal(err)
	}
	if retired {
		if f.lastEmpty {
			if len(parent.Separators) != 2 || left.NextPage != storagebplusleafpage.NoNextPage {
				t.Fatalf("last-leaf retired structure parent=%+v leaf=%+v", parent, left)
			}
		} else if len(parent.Separators) != 2 || left.NextPage != 5 {
			t.Fatalf("retired structure parent=%+v leaf=%+v", parent, left)
		}
	} else if len(parent.Separators) != 3 || left.NextPage != 4 {
		t.Fatalf("old structure parent=%+v leaf=%+v", parent, left)
	}
	first, present, err := storagebpluscataloglookup.Lookup(device, f.data, 0, []byte("b"))
	if err != nil || !present || !bytes.Equal(first, []byte("leftmost")) {
		t.Fatalf("left lookup=%+v/%v", first, err)
	}
	missing, present, err := storagebpluscataloglookup.Lookup(device, f.data, 0, []byte("u"))
	if err != nil || present || len(missing) != 0 {
		t.Fatalf("empty routing lookup=%+v/%v present=%v", missing, err, present)
	}
	entries, err := storagebplusleafchainscan.Scan(device, f.data, 2, 20)
	if err != nil {
		t.Fatalf("leaf scan: %v", err)
	}
	wantKeys := [][]byte{[]byte("b"), []byte("n")}
	if f.lastEmpty {
		wantKeys = append(wantKeys, []byte("w"))
	} else {
		wantKeys = append(wantKeys, []byte("zz"))
	}
	if len(entries) != len(wantKeys) {
		t.Fatalf("scan entries=%+v want %q", entries, wantKeys)
	}
	for index, key := range wantKeys {
		if !bytes.Equal(entries[index].Key, key) {
			t.Fatalf("scan key %d=%q want %q", index, entries[index].Key, key)
		}
	}
}

func expectedWriteOrder(log, data storagepagelayout.Layout, leftID, parentID int64) []int64 {
	var ids []int64
	for slot := int64(0); slot < 4; slot++ {
		start := log.FirstBlock + slot*log.BlocksPerPage
		for offset := int64(0); offset < log.BlocksPerPage; offset++ {
			ids = append(ids, start+offset)
		}
	}
	for _, pageID := range []int64{leftID, parentID} {
		start := data.FirstBlock + pageID*data.BlocksPerPage
		for offset := int64(0); offset < data.BlocksPerPage; offset++ {
			ids = append(ids, start+offset)
		}
	}
	return ids
}

func barrierInterruptionCuts(sectors int) []hddwritebackcache.BarrierCut {
	cuts := []hddwritebackcache.BarrierCut{{Kind: hddwritebackcache.BeforeFirstSector}}
	for sector := 0; sector < sectors; sector++ {
		ordinal := int64(sector)
		cuts = append(cuts, hddwritebackcache.BarrierCut{
			Kind: hddwritebackcache.AtSector, SectorIndex: ordinal,
			MediaCut: hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.BeforeMediaWrite},
		})
		for prefix := 1; prefix < hddwritecrashcuts.BytesPerSector; prefix++ {
			value := prefix
			cuts = append(cuts, hddwritebackcache.BarrierCut{
				Kind: hddwritebackcache.AtSector, SectorIndex: ordinal,
				MediaCut: hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.DuringMediaWrite, WrittenPrefix: &value},
			})
		}
		cuts = append(cuts, hddwritebackcache.BarrierCut{
			Kind: hddwritebackcache.AtSector, SectorIndex: ordinal,
			MediaCut: hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.AfterMediaWriteBeforeResponse},
		})
	}
	return append(cuts, hddwritebackcache.BarrierCut{Kind: hddwritebackcache.AfterAllMedia})
}

func assertPersistedRegions(t *testing.T, device blockdevicecontract.Device, f diskFixture, plan storagebplusemptyrightleafplan.Result, retired bool, checkpointPages [][]byte) {
	t.Helper()
	wantData := make(map[int64][]byte, len(f.pages))
	for id, image := range f.pages {
		wantData[id] = image
	}
	if retired {
		for _, image := range plan.Images {
			wantData[image.PageID] = image.Image
		}
	}
	zeroPage := make([]byte, int(dataPageWidth))
	for pageID := int64(0); pageID < f.data.PageCount; pageID++ {
		want, ok := wantData[pageID]
		if !ok {
			want = zeroPage
		}
		if got := page(t, device, f.data, pageID); !bytes.Equal(got, want) {
			t.Fatalf("data page %d differs from old/new image", pageID)
		}
	}
	for pageID, want := range checkpointPages {
		if got := page(t, device, f.checkpoint, int64(pageID)); !bytes.Equal(got, want) {
			t.Fatalf("checkpoint page %d changed", pageID)
		}
	}
	for _, sentinel := range []int64{logFirstBlock - 1, logFirstBlock + 8*logBlocksPerPage, dataFirstBlock - 1, dataFirstBlock + 8*dataBlocksPerPage, checkpointFirstBlock - 1, checkpointFirstBlock + 2*checkpointBlocksPerPage, 510} {
		var want []byte
		switch sentinel {
		case logFirstBlock - 1:
			want = []byte("leftwal!")
		case logFirstBlock + 8*logBlocksPerPage:
			want = []byte("rightwal")
		case dataFirstBlock - 1:
			want = []byte("leftdata")
		case dataFirstBlock + 8*dataBlocksPerPage:
			want = []byte("rghtdata")
		case checkpointFirstBlock - 1:
			want = []byte("leftckpt")
		case checkpointFirstBlock + 2*checkpointBlocksPerPage:
			want = []byte("rightckp")
		case 510:
			want = []byte("outside!")
		}
		got, err := device.ReadBlock(sentinel)
		if err != nil || !bytes.Equal(got, want) {
			t.Fatalf("sentinel block %d=%q err=%v want=%q", sentinel, got, err, want)
		}
	}
}

func TestEveryBarrierSectorPrefixRestartsToOldOrNewTree(t *testing.T) {
	f := makeDisk(t, false)
	plan, err := storagebplusemptyrightleafcapture.Plan(f.base, f.data, 0, []byte("u"))
	if err != nil {
		t.Fatal(err)
	}
	checkpointPages := [][]byte{page(t, f.base, f.checkpoint, 0), page(t, f.base, f.checkpoint, 1)}
	for barrier := 1; barrier <= 6; barrier++ {
		sectors := int(f.log.BlocksPerPage)
		if barrier > 4 {
			sectors = int(f.data.BlocksPerPage)
		}
		for cutIndex, cut := range barrierInterruptionCuts(sectors) {
			t.Run(fmt.Sprintf("barrier-%d-cut-%d", barrier, cutIndex), func(t *testing.T) {
				base := restart(t, f.base)
				device := &testDevice{base: base, cutAt: barrier, cut: cut}
				result, err := Retire(device, f.log, f.data, f.checkpoint, 1, 777, 0, []byte("u"))
				if err != errLostBarrier || result.Retired || result.RetiredPage != 0 {
					t.Fatalf("cut result=%+v err=%v", result, err)
				}
				if result.Commit.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}) {
					t.Fatalf("Ready receipt lost: %+v", result.Commit)
				}
				wantAck := barrier - 1
				if wantAck > 4 {
					wantAck = 4
				}
				if result.Commit.Commit.Log.AcknowledgedRecords != wantAck {
					t.Fatalf("log acknowledgement count=%d want=%d", result.Commit.Commit.Log.AcknowledgedRecords, wantAck)
				}
				if barrier <= 4 {
					if result.Commit.Commit.Log.LastLSN != uint64(barrier) || len(result.Commit.Commit.Log.Committed) != 0 || result.Commit.Commit.Log.LastAppend.Acknowledged {
						t.Fatalf("interrupted log receipt=%+v", result.Commit.Commit.Log)
					}
				} else {
					wantPage := int64(3)
					if barrier == 6 {
						wantPage = 1
					}
					if result.Commit.Commit.Log.LastLSN != 4 || len(result.Commit.Commit.Log.Committed) != 4 || !result.Commit.Commit.Data.Interrupted || result.Commit.Commit.Data.PageID != wantPage || result.Commit.Commit.Data.AcknowledgedWrites != barrier-5 {
						t.Fatalf("interrupted data receipt=%+v", result.Commit.Commit)
					}
				}

				crash := restart(t, base)
				recovery := &testDevice{base: crash}
				_, reopenErr := storagewalreopen.Reopen(recovery, f.log, f.data, f.checkpoint)
				retired := false
				if reopenErr != nil {
					var damaged *storagewalappend.DamagedTailError
					if !errors.As(reopenErr, &damaged) {
						t.Fatalf("reopen error=%v", reopenErr)
					}
					if recovery.writes != 0 || recovery.flushes != 0 {
						t.Fatalf("damaged-tail refusal performed recovery writes/flushes=%d/%d", recovery.writes, recovery.flushes)
					}
				} else {
					parent, decodeErr := storagebplusinternalpage.Decode(page(t, crash, f.data, 1))
					if decodeErr != nil {
						t.Fatal(decodeErr)
					}
					retired = len(parent.Separators) == 2
					if !retired && len(parent.Separators) != 3 {
						t.Fatalf("mixed parent state: %+v", parent)
					}
				}
				assertTreeState(t, crash, f, retired)
				assertPersistedRegions(t, crash, f, plan, retired, checkpointPages)
				repeated := restart(t, crash)
				repeatedObserver := &testDevice{base: repeated}
				_, repeatErr := storagewalreopen.Reopen(repeatedObserver, f.log, f.data, f.checkpoint)
				if (reopenErr == nil) != (repeatErr == nil) {
					t.Fatalf("repeat reopen err=%v after first %v", repeatErr, reopenErr)
				}
				if repeatErr != nil {
					var damaged *storagewalappend.DamagedTailError
					if !errors.As(repeatErr, &damaged) || repeatedObserver.writes != 0 || repeatedObserver.flushes != 0 {
						t.Fatalf("repeat damaged refusal=%v writes/flushes=%d/%d", repeatErr, repeatedObserver.writes, repeatedObserver.flushes)
					}
				}
				assertTreeState(t, repeated, f, retired)
				assertPersistedRegions(t, repeated, f, plan, retired, checkpointPages)
			})
		}
	}
}

func TestRetirePublishesTwoImagesAndPreservesOldRetiredPage(t *testing.T) {
	f := makeDisk(t, false)
	oldRetired := page(t, f.base, f.data, 4)
	plan, err := storagebplusemptyrightleafcapture.Plan(f.base, f.data, 0, []byte("u"))
	if err != nil {
		t.Fatal(err)
	}
	device := &testDevice{base: f.base}
	key := []byte("u")
	result, err := Retire(device, f.log, f.data, f.checkpoint, 1, 23, 0, key)
	if err != nil {
		t.Fatal(err)
	}
	if !result.Retired || result.RetiredPage != 4 || result.Commit.Checkpoint.Phase != storagewalcheckpointrecord.Ready {
		t.Fatalf("result=%+v", result)
	}
	committed := result.Commit.Commit.Log.Committed
	if len(committed) != 4 || committed[0].Kind != storagewalrecord.BeginTransaction || committed[1].Kind != storagewalrecord.WritePageImage || committed[2].Kind != storagewalrecord.WritePageImage || committed[3].Kind != storagewalrecord.CommitTransaction || committed[1].PageID != 3 || committed[2].PageID != 1 {
		t.Fatalf("WAL order=%+v", committed)
	}
	if !bytes.Equal(committed[1].Image, plan.Images[0].Image) || !bytes.Equal(committed[2].Image, plan.Images[1].Image) || result.Commit.Commit.Data.AcknowledgedWrites != 2 {
		t.Fatalf("commit receipt=%+v", result.Commit.Commit)
	}
	if !reflect.DeepEqual(device.writeIDs, expectedWriteOrder(f.log, f.data, 3, 1)) {
		t.Fatalf("write order=%v want=%v", device.writeIDs, expectedWriteOrder(f.log, f.data, 3, 1))
	}
	if !reflect.DeepEqual(device.barrierWrites, []int{22, 22, 22, 22, 16, 16}) {
		t.Fatalf("barrier write counts=%v", device.barrierWrites)
	}
	if !bytes.Equal(page(t, device, f.data, 4), oldRetired) {
		t.Fatal("retired page bytes were changed")
	}
	crash := restart(t, f.base)
	if _, err := storagewalreopen.Reopen(crash, f.log, f.data, f.checkpoint); err != nil {
		t.Fatal(err)
	}
	assertTreeState(t, crash, f, true)
	if !bytes.Equal(page(t, crash, f.data, 4), oldRetired) {
		t.Fatal("retired page bytes changed after restart")
	}
	restartedAgain := restart(t, crash)
	if _, err := storagewalreopen.Reopen(restartedAgain, f.log, f.data, f.checkpoint); err != nil {
		t.Fatal(err)
	}
	assertTreeState(t, restartedAgain, f, true)
}

func TestRetireEmptyLastLeafUsesSeparatorPredecessor(t *testing.T) {
	f := makeDisk(t, true)
	result, err := Retire(f.base, f.log, f.data, f.checkpoint, 1, 24, 0, []byte("zz"))
	if err != nil || !result.Retired || result.RetiredPage != 5 {
		t.Fatalf("last-leaf retirement=(%+v,%v)", result, err)
	}
	if result.Commit.Commit.Log.Committed[1].PageID != 4 || result.Commit.Commit.Log.Committed[2].PageID != 1 {
		t.Fatalf("last-leaf images=%+v", result.Commit.Commit.Log.Committed)
	}
	crash := restart(t, f.base)
	if _, err := storagewalreopen.Reopen(crash, f.log, f.data, f.checkpoint); err != nil {
		t.Fatal(err)
	}
	assertTreeState(t, crash, f, true)
}

func TestLeftmostAndNonemptyTargetsRefuseBeforePublication(t *testing.T) {
	t.Run("leftmost", func(t *testing.T) {
		f := makeDisk(t, false)
		device := &testDevice{base: f.base}
		result, err := Retire(device, f.log, f.data, f.checkpoint, 1, 25, 0, []byte("a"))
		if err != storagebplusemptyrightleafplan.ErrRightOrdinal || !reflect.DeepEqual(result, Result{}) {
			t.Fatalf("leftmost=(%+v,%v)", result, err)
		}
		if device.writes != 0 || device.flushes != 0 {
			t.Fatalf("leftmost publication writes/flushes=%d/%d", device.writes, device.flushes)
		}
	})
	t.Run("nonempty", func(t *testing.T) {
		f := makeDisk(t, false)
		pager, _ := storagepageio.Open(f.base, f.data)
		nonempty, err := storagebplusleafpage.Encode(dataPageWidth, storagebplusleafpage.Leaf{NextPage: 5, Entries: []storagebplusleafpage.Entry{{Key: []byte("u"), Value: []byte("present")}}})
		if err != nil {
			t.Fatal(err)
		}
		if _, err := pager.WritePage(4, nonempty); err != nil {
			t.Fatal(err)
		}
		if err := f.base.Flush(); err != nil {
			t.Fatal(err)
		}
		device := &testDevice{base: f.base}
		result, err := Retire(device, f.log, f.data, f.checkpoint, 1, 26, 0, []byte("u"))
		if err != storagebplusemptyrightleafplan.ErrRightNotEmpty || !reflect.DeepEqual(result, Result{}) {
			t.Fatalf("nonempty=(%+v,%v)", result, err)
		}
		if device.writes != 0 || device.flushes != 0 {
			t.Fatalf("nonempty publication writes/flushes=%d/%d", device.writes, device.flushes)
		}
	})
}

func TestStaleEpochAndResettingPreserveLowerErrors(t *testing.T) {
	t.Run("stale", func(t *testing.T) {
		f := makeDisk(t, false)
		device := &testDevice{base: f.base}
		result, err := Retire(device, f.log, f.data, f.checkpoint, 2, 27, 0, []byte("u"))
		if err != storagewalreadycommit.ErrCheckpointEpoch || result.Retired || result.RetiredPage != 0 || result.Commit.Checkpoint.Phase != 0 {
			t.Fatalf("stale epoch=(%+v,%v)", result, err)
		}
		if device.writes != 0 || device.flushes != 0 {
			t.Fatalf("stale publication writes/flushes=%d/%d", device.writes, device.flushes)
		}
	})
	t.Run("resetting", func(t *testing.T) {
		f := makeDisk(t, false)
		reset, err := storagewalcheckpointslot.Stage(storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 1})
		if err != nil {
			t.Fatal(err)
		}
		reset[storagewalcheckpointslot.GuardOffset] = 0
		pager, _ := storagepageio.Open(f.base, f.checkpoint)
		if _, err := pager.WritePage(0, reset); err != nil {
			t.Fatal(err)
		}
		if err := f.base.Flush(); err != nil {
			t.Fatal(err)
		}
		device := &testDevice{base: f.base}
		result, err := Retire(device, f.log, f.data, f.checkpoint, 1, 28, 0, []byte("u"))
		if err != storagewalreadycommit.ErrCheckpointResetting || result.Retired || result.RetiredPage != 0 {
			t.Fatalf("Resetting=(%+v,%v)", result, err)
		}
		if device.writes != 0 || device.flushes != 0 {
			t.Fatalf("Resetting publication writes/flushes=%d/%d", device.writes, device.flushes)
		}
	})
}

func TestRetireLowerDataFailurePreservesReadyAndLogReceiptWithoutRetiring(t *testing.T) {
	f := makeDisk(t, false)
	device := &testDevice{base: f.base, failWriteAt: 89}
	result, err := Retire(device, f.log, f.data, f.checkpoint, 1, 29, 0, []byte("u"))
	if err != errInjectedDataWrite || result.Retired || result.RetiredPage != 0 {
		t.Fatalf("data failure=(%+v,%v)", result, err)
	}
	if result.Commit.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}) {
		t.Fatalf("ready receipt lost: %+v", result.Commit)
	}
	if result.Commit.Commit.Log.AcknowledgedRecords != 4 || len(result.Commit.Commit.Log.Committed) != 4 || !result.Commit.Commit.Data.Interrupted || result.Commit.Commit.Data.PageID != 3 {
		t.Fatalf("lower receipt lost: %+v", result.Commit.Commit)
	}
	crash := restart(t, f.base)
	if _, err := storagewalreopen.Reopen(crash, f.log, f.data, f.checkpoint); err != nil {
		t.Fatal(err)
	}
	assertTreeState(t, crash, f, true)
}

func FuzzRetireSuccessfulSelection(f *testing.F) {
	for _, seed := range [][]byte{[]byte("u"), []byte("v"), []byte("w"), []byte("x"), []byte("y")} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 8 {
			t.Skip()
		}
		fxt := makeDisk(t, false)
		key := []byte("u")
		if len(input) > 0 {
			key[0] += input[0] % 5
		}
		result, err := Retire(fxt.base, fxt.log, fxt.data, fxt.checkpoint, 1, 100, 0, key)
		if err != nil || !result.Retired || result.RetiredPage != 4 || result.Commit.Commit.Data.AcknowledgedWrites != 2 {
			t.Fatalf("input=%x result=%+v err=%v", input, result, err)
		}
		if _, err := storagewalreopen.Reopen(restart(t, fxt.base), fxt.log, fxt.data, fxt.checkpoint); err != nil {
			t.Fatal(err)
		}
	})
}

func TestRetireErrorIncludesOriginalLowerIdentity(t *testing.T) {
	f := makeDisk(t, false)
	invalid := make([]byte, dataPageWidth)
	pager, _ := storagepageio.Open(f.base, f.data)
	if _, err := pager.WritePage(5, invalid); err != nil {
		t.Fatal(err)
	}
	if err := f.base.Flush(); err != nil {
		t.Fatal(err)
	}
	device := &testDevice{base: f.base}
	result, err := Retire(device, f.log, f.data, f.checkpoint, 1, 101, 0, []byte("u"))
	if err != storageslottedpage.ErrPageMagic || !reflect.DeepEqual(result, Result{}) {
		t.Fatalf("capture corruption=(%+v,%v)", result, err)
	}
	if device.writes != 0 || device.flushes != 0 {
		t.Fatalf("global capture refusal published writes/flushes=%d/%d", device.writes, device.flushes)
	}
}

func TestDamagedWALTailPreservesReadyErrorWithoutRecoveryEffects(t *testing.T) {
	f := makeDisk(t, false)
	plan, err := storagebplusemptyrightleafcapture.Plan(f.base, f.data, 0, []byte("u"))
	if err != nil {
		t.Fatal(err)
	}
	logPager, err := storagepageio.Open(f.base, f.log)
	if err != nil {
		t.Fatal(err)
	}
	damaged := make([]byte, int(logPageWidth))
	damaged[0] = 0xff
	if _, err := logPager.WritePage(0, damaged); err != nil {
		t.Fatal(err)
	}
	if err := f.base.Flush(); err != nil {
		t.Fatal(err)
	}
	device := &testDevice{base: f.base}
	result, err := Retire(device, f.log, f.data, f.checkpoint, 1, 102, 0, []byte("u"))
	var lowerDamage *storagewalappend.DamagedTailError
	if !errors.As(err, &lowerDamage) || result.Retired || result.RetiredPage != 0 {
		t.Fatalf("damaged WAL=(%+v,%v)", result, err)
	}
	if result.Commit.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}) || result.Commit.Commit.Log.AcknowledgedRecords != 0 {
		t.Fatalf("Ready/lower refusal receipt lost: %+v", result.Commit)
	}
	if device.writes != 0 || device.flushes != 0 {
		t.Fatalf("damaged-tail refusal published writes/flushes=%d/%d", device.writes, device.flushes)
	}

	crash := restart(t, f.base)
	recovery := &testDevice{base: crash}
	_, err = storagewalreopen.Reopen(recovery, f.log, f.data, f.checkpoint)
	if !errors.As(err, &lowerDamage) || recovery.writes != 0 || recovery.flushes != 0 {
		t.Fatalf("damaged recovery err=%v writes/flushes=%d/%d", err, recovery.writes, recovery.flushes)
	}
	assertTreeState(t, crash, f, false)
	assertPersistedRegions(t, crash, f, plan, false, [][]byte{page(t, f.base, f.checkpoint, 0), page(t, f.base, f.checkpoint, 1)})
}

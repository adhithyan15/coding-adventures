package storagebpluspropagatedtransaction

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafchainscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-chain-scan"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagebplusroottransaction "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-transaction"
	storagebpluswritepropagation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-write-propagation"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen"
)

const (
	pageWidth               = int64(128)
	blockWidth              = int64(64)
	logPages                = int64(16)
	logBlocksPerPage        = int64(14)
	dataPages               = int64(64)
	dataBlocksPerPage       = pageWidth / blockWidth
	checkpointBlocksPerPage = int64(1)
	logFirst                = int64(0)
	dataFirst               = logPages * logBlocksPerPage
	checkpointFirst         = dataFirst + dataPages*dataBlocksPerPage
	totalBlocks             = checkpointFirst + 2*checkpointBlocksPerPage
	catalogID               = int64(0)
	rootID                  = int64(1)
	leafTargetID            = int64(3)
)

type layouts struct{ log, data, checkpoint storagepagelayout.Layout }

func testLayouts() layouts {
	g := blockdevicecontract.Geometry{BlockCount: totalBlocks, BytesPerBlock: blockWidth}
	return layouts{
		log:        storagepagelayout.Layout{Geometry: g, FirstBlock: logFirst, PageCount: logPages, BlocksPerPage: logBlocksPerPage},
		data:       storagepagelayout.Layout{Geometry: g, FirstBlock: dataFirst, PageCount: dataPages, BlocksPerPage: dataBlocksPerPage},
		checkpoint: storagepagelayout.Layout{Geometry: g, FirstBlock: checkpointFirst, PageCount: 2, BlocksPerPage: checkpointBlocksPerPage},
	}
}

type faultDevice struct {
	inner         blockdevicecontract.Device
	layout        layouts
	reads         []int64
	writes        []int64
	flushes       int
	lastArea      string
	failReadBlock int64
	failRead      bool
	mode          string
	after         bool
	injected      error
	triggered     bool
	logFlushes    int
	dataFlushes   int
}

func observe(device blockdevicecontract.Device, l layouts) *faultDevice {
	return &faultDevice{inner: device, layout: l, injected: errors.New("injected device fault")}
}
func (d *faultDevice) Geometry() blockdevicecontract.Geometry { return d.inner.Geometry() }
func inLayout(block int64, l storagepagelayout.Layout) bool {
	return block >= l.FirstBlock && block < l.FirstBlock+l.PageCount*l.BlocksPerPage
}
func (d *faultDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if d.failRead && block == d.failReadBlock {
		return nil, d.injected
	}
	return d.inner.ReadBlock(block)
}
func (d *faultDevice) WriteBlock(block int64, data []byte) error {
	d.writes = append(d.writes, block)
	area := "other"
	if inLayout(block, d.layout.log) {
		area = "log"
	}
	if inLayout(block, d.layout.data) {
		area = "data"
	}
	if inLayout(block, d.layout.checkpoint) {
		area = "checkpoint"
	}
	d.lastArea = area
	fail := !d.triggered && ((d.mode == "log-write" && area == "log") || (d.mode == "data-write" && area == "data"))
	if fail && !d.after {
		d.triggered = true
		return d.injected
	}
	if err := d.inner.WriteBlock(block, data); err != nil {
		return err
	}
	if fail {
		d.triggered = true
		return d.injected
	}
	return nil
}
func (d *faultDevice) Flush() error {
	d.flushes++
	if d.lastArea == "log" {
		d.logFlushes++
	}
	if d.lastArea == "data" {
		d.dataFlushes++
	}
	fail := false
	if !d.triggered {
		switch d.mode {
		case "log-flush":
			fail = d.lastArea == "log"
		case "log-last-flush":
			fail = d.lastArea == "log" && d.logFlushes == 8
		case "data-flush":
			fail = d.lastArea == "data"
		case "data-last-flush":
			fail = d.lastArea == "data" && d.dataFlushes == 6
		}
	}
	if fail && !d.after {
		d.triggered = true
		return d.injected
	}
	if err := d.inner.Flush(); err != nil {
		return err
	}
	if fail {
		d.triggered = true
		return d.injected
	}
	return nil
}
func (d *faultDevice) reset() {
	d.reads, d.writes, d.flushes = nil, nil, 0
	d.lastArea, d.triggered = "", false
	d.logFlushes, d.dataFlushes = 0, 0
}

func newBase(t *testing.T, corruptLeaf bool) (*memoryblockdevice.Memory, layouts) {
	t.Helper()
	l := testLayouts()
	device, err := memoryblockdevice.New(l.log.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := storagewalcheckpointpublication.Initialize(device, l.log, l.data, l.checkpoint); err != nil {
		t.Fatal(err)
	}
	writePage(t, device, l.data, catalogID, mustCatalog(t, pageWidth, rootID))
	root := storagebplusinternalpage.Internal{LeftPage: 4, Separators: []storagebplusinternalpage.Separator{
		{Key: []byte("a"), RightPage: 5}, {Key: []byte("d"), RightPage: 6}, {Key: []byte("g"), RightPage: 7}, {Key: []byte("j"), RightPage: leafTargetID},
	}}
	writePage(t, device, l.data, rootID, mustInternal(t, pageWidth, root))
	writePage(t, device, l.data, 4, mustLeaf(t, pageWidth, storagebplusleafpage.Leaf{Entries: []storagebplusleafpage.Entry{{Key: []byte("0"), Value: []byte("v0")}}, NextPage: 5}))
	writePage(t, device, l.data, 5, mustLeaf(t, pageWidth, storagebplusleafpage.Leaf{Entries: []storagebplusleafpage.Entry{{Key: []byte("b"), Value: []byte("v1")}}, NextPage: 6}))
	writePage(t, device, l.data, 6, mustLeaf(t, pageWidth, storagebplusleafpage.Leaf{Entries: []storagebplusleafpage.Entry{{Key: []byte("e"), Value: []byte("v2")}}, NextPage: 7}))
	writePage(t, device, l.data, 7, mustLeaf(t, pageWidth, storagebplusleafpage.Leaf{Entries: []storagebplusleafpage.Entry{{Key: []byte("h"), Value: []byte("v3")}}, NextPage: leafTargetID}))
	entries := []storagebplusleafpage.Entry{
		{Key: []byte("x"), Value: bytes.Repeat([]byte{1}, 14)},
		{Key: []byte("y"), Value: bytes.Repeat([]byte{2}, 14)},
	}
	if corruptLeaf {
		entries = append([]storagebplusleafpage.Entry{{Key: []byte("0"), Value: []byte("bad")}}, entries...)
	}
	writePage(t, device, l.data, leafTargetID, mustLeaf(t, pageWidth, storagebplusleafpage.Leaf{Entries: entries, NextPage: storagebplusleafpage.NoNextPage}))
	// This is intentionally nonzero but is beyond the three allocations the split consumes.
	writePage(t, device, l.data, 13, bytes.Repeat([]byte{0xA5}, int(pageWidth)))
	return device, l
}

func mustCatalog(t *testing.T, width, root int64) []byte {
	t.Helper()
	page, err := storagebplusrootpage.Encode(width, root)
	if err != nil {
		t.Fatal(err)
	}
	return page
}
func mustInternal(t *testing.T, width int64, node storagebplusinternalpage.Internal) []byte {
	t.Helper()
	page, err := storagebplusinternalpage.Encode(width, node)
	if err != nil {
		t.Fatal(err)
	}
	return page
}
func mustLeaf(t *testing.T, width int64, leaf storagebplusleafpage.Leaf) []byte {
	t.Helper()
	page, err := storagebplusleafpage.Encode(width, leaf)
	if err != nil {
		t.Fatal(err)
	}
	return page
}
func writePage(t *testing.T, d blockdevicecontract.Device, l storagepagelayout.Layout, id int64, image []byte) {
	t.Helper()
	pager, err := storagepageio.Open(d, l)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := pager.WritePage(id, image); err != nil {
		t.Fatal(err)
	}
	if err := pager.Flush(); err != nil {
		t.Fatal(err)
	}
}
func readPage(t *testing.T, d blockdevicecontract.Device, l storagepagelayout.Layout, id int64) []byte {
	t.Helper()
	pager, err := storagepageio.Open(d, l)
	if err != nil {
		t.Fatal(err)
	}
	page, err := pager.ReadPage(id)
	if err != nil {
		t.Fatal(err)
	}
	return page
}
func pageBlock(l storagepagelayout.Layout, id int64) int64 { return l.FirstBlock + id*l.BlocksPerPage }

func expectedPlan(t *testing.T, d blockdevicecontract.Device, l layouts, key, value []byte, available []int64) storagebpluswritepropagation.Plan {
	t.Helper()
	snapshot, err := storagebpluscataloglookup.CapturePath(d, l.data, catalogID, key)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := storagebpluswritepropagation.Upsert(snapshot, key, value, available)
	if err != nil {
		t.Fatal(err)
	}
	return plan
}

func TestCommitsDeepCascadeAndReopensToReferenceLookupAndScan(t *testing.T) {
	device, l := newBase(t, false)
	key, value := []byte("z"), bytes.Repeat([]byte{3}, 30)
	available := []int64{10, 11, 12, 13}
	wantPlan := expectedPlan(t, device, l, key, value, available)
	if wantPlan.RootID != 12 || wantPlan.Allocations != 3 || !reflect.DeepEqual(planIDs(wantPlan), []int64{3, 10, 1, 11, 12, 0}) {
		t.Fatalf("unexpected composed plan: %+v", wantPlan)
	}
	spy := observe(device, l)
	result, err := Upsert(spy, l.log, l.data, l.checkpoint, 1, 50, catalogID, key, value, available)
	if err != nil {
		t.Fatal(err)
	}
	if result.PlannedRootID != wantPlan.RootID || result.Allocations != wantPlan.Allocations || result.Commit.Checkpoint.Epoch != 1 {
		t.Fatalf("result did not preserve proposal: %+v", result)
	}
	committed := result.Commit.Commit.Log.Committed
	if len(committed) != len(wantPlan.Images)+2 || committed[0].Kind != storagewalrecord.BeginTransaction || committed[len(committed)-1].Kind != storagewalrecord.CommitTransaction {
		t.Fatalf("WAL receipt shape: %+v", committed)
	}
	for i, expected := range wantPlan.Images {
		actual := committed[i+1]
		if actual.Kind != storagewalrecord.WritePageImage || actual.PageID != expected.PageID || !bytes.Equal(actual.Image, expected.Image) {
			t.Fatalf("WAL image %d differs: record=%+v expected page=%d", i, actual, expected.PageID)
		}
	}
	if result.Commit.Commit.Data.AcknowledgedWrites != len(wantPlan.Images) || result.Commit.Commit.Data.Interrupted {
		t.Fatalf("data receipt: %+v", result.Commit.Commit.Data)
	}
	for _, block := range spy.reads {
		if block >= pageBlock(l.data, 13) && block < pageBlock(l.data, 14) {
			t.Fatalf("unused allocation page 13 was read at block %d", block)
		}
	}
	restarted, err := device.Restart()
	if err != nil {
		t.Fatal(err)
	}
	reopen, err := storagewalreopen.Reopen(restarted, l.log, l.data, l.checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	if reopen.Ready.Epoch != 1 {
		t.Fatalf("reopen lost Ready state: %+v", reopen)
	}
	assertLookupMap(t, restarted, l.data, map[string]string{"0": "v0", "b": "v1", "e": "v2", "h": "v3", "x": string(bytes.Repeat([]byte{1}, 14)), "y": string(bytes.Repeat([]byte{2}, 14)), "z": string(value)})
	entries, err := storagebplusleafchainscan.Scan(restarted, l.data, 4, 32)
	if err != nil {
		t.Fatal(err)
	}
	wantKeys := []string{"0", "b", "e", "h", "x", "y", "z"}
	if len(entries) != len(wantKeys) {
		t.Fatalf("scan entries=%d want=%d: %+v", len(entries), len(wantKeys), entries)
	}
	for i, entry := range entries {
		if string(entry.Key) != wantKeys[i] {
			t.Fatalf("scan order[%d]=%q want=%q", i, entry.Key, wantKeys[i])
		}
	}
	if !bytes.Equal(readPage(t, restarted, l.data, 13), bytes.Repeat([]byte{0xA5}, int(pageWidth))) {
		t.Fatal("unused neighboring page changed")
	}
}

func planIDs(plan storagebpluswritepropagation.Plan) []int64 {
	ids := make([]int64, len(plan.Images))
	for i, image := range plan.Images {
		ids[i] = image.PageID
	}
	return ids
}
func assertLookupMap(t *testing.T, d blockdevicecontract.Device, data storagepagelayout.Layout, want map[string]string) {
	t.Helper()
	for key, expected := range want {
		got, present, err := storagebpluscataloglookup.Lookup(d, data, catalogID, []byte(key))
		if err != nil || !present || string(got) != expected {
			t.Fatalf("lookup %q got=%q present=%v err=%v want=%q", key, got, present, err, expected)
		}
	}
	for _, key := range []string{"c", "f", "i", "w"} {
		got, present, err := storagebpluscataloglookup.Lookup(d, data, catalogID, []byte(key))
		if err != nil || present || got != nil {
			t.Fatalf("unexpected lookup %q got=%q present=%v err=%v", key, got, present, err)
		}
	}
}

func TestCapturePlanningAndAllocationRefusalsHaveNoWriterEffects(t *testing.T) {
	t.Run("path range", func(t *testing.T) {
		device, l := newBase(t, true)
		spy := observe(device, l)
		spy.reset()
		result, err := Upsert(spy, l.log, l.data, l.checkpoint, 1, 60, catalogID, []byte("z"), []byte("v"), []int64{10, 11, 12})
		if err == nil || !reflect.DeepEqual(result, Result{}) || len(spy.writes) != 0 || spy.flushes != 0 {
			t.Fatalf("result=%+v err=%v writes=%v flushes=%d", result, err, spy.writes, spy.flushes)
		}
	})
	t.Run("vacant catalog", func(t *testing.T) {
		device, l := newBase(t, false)
		writePage(t, device, l.data, catalogID, make([]byte, pageWidth))
		spy := observe(device, l)
		spy.reset()
		result, err := Upsert(spy, l.log, l.data, l.checkpoint, 1, 61, catalogID, []byte("z"), []byte("v"), []int64{10, 11, 12})
		if !errors.Is(err, storagebpluscataloglookup.ErrVacantCatalog) || !reflect.DeepEqual(result, Result{}) || len(spy.writes) != 0 || spy.flushes != 0 {
			t.Fatalf("result=%+v err=%v writes=%v flushes=%d", result, err, spy.writes, spy.flushes)
		}
	})
	t.Run("occupied allocation", func(t *testing.T) {
		device, l := newBase(t, false)
		writePage(t, device, l.data, 10, bytes.Repeat([]byte{0xCC}, int(pageWidth)))
		spy := observe(device, l)
		spy.reset()
		result, err := Upsert(spy, l.log, l.data, l.checkpoint, 1, 62, catalogID, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10, 11, 12})
		if !errors.Is(err, storagebplusroottransaction.ErrAllocatedPageOccupied) || !reflect.DeepEqual(result, Result{}) || len(spy.writes) != 0 || spy.flushes != 0 {
			t.Fatalf("result=%+v err=%v writes=%v flushes=%d", result, err, spy.writes, spy.flushes)
		}
	})
	t.Run("allocation read failure", func(t *testing.T) {
		device, l := newBase(t, false)
		spy := observe(device, l)
		spy.reset()
		spy.failRead = true
		spy.failReadBlock = pageBlock(l.data, 10)
		result, err := Upsert(spy, l.log, l.data, l.checkpoint, 1, 63, catalogID, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10, 11, 12})
		if !errors.Is(err, spy.injected) || !reflect.DeepEqual(result, Result{}) || len(spy.writes) != 0 || spy.flushes != 0 {
			t.Fatalf("result=%+v err=%v writes=%v flushes=%d", result, err, spy.writes, spy.flushes)
		}
	})
}

func TestRestartReconcilesWriteAndFlushInterruptions(t *testing.T) {
	for _, tc := range []struct {
		name, mode     string
		after, newTree bool
	}{
		{"log write refused", "log-write", false, false},
		{"log write lost response", "log-write", true, false},
		{"first log barrier refused", "log-flush", false, false},
		{"first log barrier lost response", "log-flush", true, false},
		{"final log commit barrier lost response", "log-last-flush", true, true},
		{"first data write refused", "data-write", false, true},
		{"first data write lost response", "data-write", true, true},
		{"first data barrier refused", "data-flush", false, true},
		{"first data barrier lost response", "data-flush", true, true},
		{"final data barrier lost response", "data-last-flush", true, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			device, l := newBase(t, false)
			spy := observe(device, l)
			spy.reset()
			spy.mode = tc.mode
			spy.after = tc.after
			result, err := Upsert(spy, l.log, l.data, l.checkpoint, 1, 70, catalogID, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10, 11, 12})
			if !errors.Is(err, spy.injected) || result.PlannedRootID != 12 || result.Allocations != 3 {
				t.Fatalf("proposed receipt=%+v err=%v", result, err)
			}
			if tc.newTree && result.Commit.Commit.Log.LastLSN == 0 {
				t.Fatalf("committed position absent from receipt: %+v", result.Commit)
			}
			restarted, err := device.Restart()
			if err != nil {
				t.Fatal(err)
			}
			if _, err := storagewalreopen.Reopen(restarted, l.log, l.data, l.checkpoint); err != nil {
				t.Fatalf("reopen: %v", err)
			}
			got, present, err := storagebpluscataloglookup.Lookup(restarted, l.data, catalogID, []byte("z"))
			if err != nil || present != tc.newTree {
				t.Fatalf("recovered new key present=%v err=%v want=%v", present, err, tc.newTree)
			}
			if tc.newTree && string(got) != string(bytes.Repeat([]byte{3}, 30)) {
				t.Fatalf("recovered value mismatch %q", got)
			}
			if !tc.newTree {
				assertLookupMap(t, restarted, l.data, map[string]string{"x": string(bytes.Repeat([]byte{1}, 14)), "y": string(bytes.Repeat([]byte{2}, 14))})
			}
		})
	}
}

func TestVacantAllocationGuardMutantWitness(t *testing.T) {
	device, l := newBase(t, false)
	writePage(t, device, l.data, 10, bytes.Repeat([]byte{0xCC}, int(pageWidth)))
	spy := observe(device, l)
	spy.reset()
	result, err := Upsert(spy, l.log, l.data, l.checkpoint, 1, 80, catalogID, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10, 11, 12})
	if !errors.Is(err, storagebplusroottransaction.ErrAllocatedPageOccupied) || !reflect.DeepEqual(result, Result{}) || len(spy.writes) != 0 || spy.flushes != 0 {
		t.Fatalf("occupied target was not refused before writing: result=%+v err=%v writes=%v flushes=%d", result, err, spy.writes, spy.flushes)
	}
}

func TestChangedParentImageMutationWitness(t *testing.T) {
	device, l := newBase(t, false)
	result, err := Upsert(device, l.log, l.data, l.checkpoint, 1, 81, catalogID, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10, 11, 12})
	if err != nil {
		t.Fatal(err)
	}
	restarted, err := device.Restart()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := storagewalreopen.Reopen(restarted, l.log, l.data, l.checkpoint); err != nil {
		t.Fatal(err)
	}
	got, present, err := storagebpluscataloglookup.Lookup(restarted, l.data, catalogID, []byte("z"))
	if err != nil || !present || string(got) != string(bytes.Repeat([]byte{3}, 30)) || result.PlannedRootID != 12 {
		t.Fatalf("changed parent omitted: root=%d value=%x present=%v err=%v", result.PlannedRootID, got, present, err)
	}
}

func TestUnusedAllocationSuffixDoesNotAffectResult(t *testing.T) {
	device, l := newBase(t, false)
	result, err := Upsert(device, l.log, l.data, l.checkpoint, 1, 82, catalogID, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10, 11, 12, -1})
	if err != nil || result.Allocations != 3 {
		t.Fatalf("unused suffix checked: %+v %v", result, err)
	}
}

func TestInPlaceUpdateNeedsNoAllocation(t *testing.T) {
	device, l := newBase(t, false)
	result, err := Upsert(device, l.log, l.data, l.checkpoint, 1, 83, catalogID, []byte("x"), []byte("replacement"), []int64{-1})
	if err != nil || result.Allocations != 0 || result.PlannedRootID != rootID {
		t.Fatalf("in-place update result=%+v err=%v", result, err)
	}
	restarted, err := device.Restart()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := storagewalreopen.Reopen(restarted, l.log, l.data, l.checkpoint); err != nil {
		t.Fatal(err)
	}
	got, present, err := storagebpluscataloglookup.Lookup(restarted, l.data, catalogID, []byte("x"))
	if err != nil || !present || !bytes.Equal(got, []byte("replacement")) {
		t.Fatalf("reopened value=%x present=%v err=%v", got, present, err)
	}
}

package storagewalfrontierreconcile

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddsparseblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device"
	hddwritecrashcuts "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts"
	hddwritebackcache "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierquorum "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-quorum"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

var (
	errInjectedWrite = errors.New("injected page-block write failure")
	errInjectedFlush = errors.New("injected barrier failure")
	errLostAck       = errors.New("barrier acknowledgement lost")
)

type traceDevice struct {
	geometry  blockdevicecontract.Geometry
	blocks    map[int64][]byte
	readErr   error
	failWrite int64
	flushErr  error
	reads     []int64
	writes    []int64
	flushes   int
}

func (device *traceDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }
func (device *traceDevice) ReadBlock(block int64) ([]byte, error) {
	device.reads = append(device.reads, block)
	if device.readErr != nil {
		return nil, device.readErr
	}
	result := make([]byte, int(device.geometry.BytesPerBlock))
	copy(result, device.blocks[block])
	return result, nil
}
func (device *traceDevice) WriteBlock(block int64, data []byte) error {
	device.writes = append(device.writes, block)
	if block == device.failWrite {
		return errInjectedWrite
	}
	device.blocks[block] = bytes.Clone(data)
	return nil
}
func (device *traceDevice) Flush() error {
	device.flushes++
	return device.flushErr
}

type timedDevice struct {
	device    *hddsparseblockdevice.Device
	cut       *hddwritebackcache.BarrierCut
	failWrite int64
	writes    []int64
	flushes   int
}

func (device *timedDevice) Geometry() blockdevicecontract.Geometry { return device.device.Geometry() }
func (device *timedDevice) ReadBlock(block int64) ([]byte, error) {
	return device.device.ReadBlock(block)
}
func (device *timedDevice) WriteBlock(block int64, data []byte) error {
	device.writes = append(device.writes, block)
	if block == device.failWrite {
		return errInjectedWrite
	}
	return device.device.WriteBlock(block, data)
}
func (device *timedDevice) Flush() error {
	device.flushes++
	if device.cut == nil {
		return device.device.Flush()
	}
	receipt, err := device.device.FlushWithCut(*device.cut)
	if err != nil {
		return err
	}
	if !receipt.Acknowledged {
		return errLostAck
	}
	return nil
}

func testLayouts(width, blocks int64) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	ceil := func(size int64) int64 { return 1 + (size-1)/width }
	geometry := blockdevicecontract.Geometry{BlockCount: blocks, BytesPerBlock: width}
	logBlocks := ceil(48 + width)
	log := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 3, BlocksPerPage: logBlocks}
	data := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 3 * logBlocks, PageCount: 1, BlocksPerPage: 1}
	checkpoint := storagepagelayout.Layout{Geometry: geometry, FirstBlock: data.FirstBlock + 1, PageCount: 2, BlocksPerPage: ceil(40)}
	frontier := storagepagelayout.Layout{Geometry: geometry, FirstBlock: checkpoint.FirstBlock + checkpoint.PageCount*checkpoint.BlocksPerPage, PageCount: 3, BlocksPerPage: ceil(storagewalfrontierrecord.FrameBytes)}
	return log, data, checkpoint, frontier
}

func encodeFrame(t *testing.T, record storagewalfrontierrecord.Record) []byte {
	t.Helper()
	frame, err := storagewalfrontierrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func recordPage(frontier storagepagelayout.Layout, record storagewalfrontierrecord.Record) []byte {
	page := make([]byte, int(frontier.BlocksPerPage*frontier.Geometry.BytesPerBlock))
	frame, _ := storagewalfrontierrecord.Encode(record)
	copy(page, frame)
	return page
}

func putPage(device *traceDevice, frontier storagepagelayout.Layout, pageID int64, page []byte) {
	width := int(frontier.Geometry.BytesPerBlock)
	for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
		start := int(offset) * width
		device.blocks[frontier.FirstBlock+pageID*frontier.BlocksPerPage+offset] = bytes.Clone(page[start : start+width])
	}
}

func putFrame(device *traceDevice, frontier storagepagelayout.Layout, pageID int64, record storagewalfrontierrecord.Record) {
	putPage(device, frontier, pageID, recordPage(frontier, record))
}

func newTraceDevice(frontier storagepagelayout.Layout, records [3]storagewalfrontierrecord.Record, dissentPage int64) *traceDevice {
	device := &traceDevice{
		geometry:  frontier.Geometry,
		blocks:    make(map[int64][]byte),
		failWrite: -1,
	}
	for i, record := range records {
		putFrame(device, frontier, int64(i), record)
	}
	if dissentPage >= 0 {
		start := frontier.FirstBlock + dissentPage*frontier.BlocksPerPage
		device.blocks[start] = bytes.Clone(device.blocks[start])
		device.blocks[start][0] ^= 1
	}
	return device
}

func expectedRecord() storagewalfrontierrecord.Record {
	return storagewalfrontierrecord.Record{Epoch: 7, Generation: 5, LastCommitLSN: 19}
}

func minorityRecord() storagewalfrontierrecord.Record {
	return storagewalfrontierrecord.Record{Epoch: 7, Generation: 4, LastCommitLSN: 12}
}

func TestReconcileWritesOnlyDissentingSlot(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(13, 64)
	expected := expectedRecord()
	for slot := int64(0); slot < 3; slot++ {
		t.Run(string(rune('0'+slot)), func(t *testing.T) {
			records := [3]storagewalfrontierrecord.Record{expected, expected, expected}
			records[slot] = minorityRecord()
			device := newTraceDevice(frontier, records, -1)
			before := make(map[int64][]byte, len(device.blocks))
			for block, content := range device.blocks {
				before[block] = bytes.Clone(content)
			}
			report, err := Reconcile(device, log, data, checkpoint, frontier, expected)
			wantMask := [3]bool{true, true, true}
			wantMask[slot] = false
			if err != nil || report != (Report{Observed: storagewalfrontierquorum.Selection{Record: expected, Matching: wantMask}, Attempted: true, Slot: slot, WrittenBlocks: frontier.BlocksPerPage, Confirmed: true}) {
				t.Fatalf("repair=(%+v,%v)", report, err)
			}
			wantWrites := make([]int64, frontier.BlocksPerPage)
			first := frontier.FirstBlock + slot*frontier.BlocksPerPage
			for i := range wantWrites {
				wantWrites[i] = first + int64(i)
			}
			if !reflect.DeepEqual(device.writes, wantWrites) || device.flushes != 1 {
				t.Fatalf("writes=%v flushes=%d want %v and one flush", device.writes, device.flushes, wantWrites)
			}
			pager, err := storagepageio.Open(device, frontier)
			if err != nil {
				t.Fatal(err)
			}
			for pageID := int64(0); pageID < 3; pageID++ {
				page, err := pager.ReadPage(pageID)
				if err != nil || !bytes.Equal(page, recordPage(frontier, expected)) {
					t.Fatalf("page %d=(%x,%v)", pageID, page, err)
				}
			}
			for block, previous := range before {
				if block >= first && block < first+frontier.BlocksPerPage {
					continue
				}
				if !bytes.Equal(device.blocks[block], previous) {
					t.Fatalf("agreement or surrounding block %d changed", block)
				}
			}
		})
	}
}

func TestReconcileAllMatchingMismatchAndCaptureRefusal(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 64)
	expected := expectedRecord()
	all := [3]storagewalfrontierrecord.Record{expected, expected, expected}
	device := newTraceDevice(frontier, all, -1)
	report, err := Reconcile(device, log, data, checkpoint, frontier, expected)
	if err != nil || report != (Report{Observed: storagewalfrontierquorum.Selection{Record: expected, Matching: [3]bool{true, true, true}}, Confirmed: true}) || len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("all-matching reconcile=(%+v,%v), writes=%v flushes=%d", report, err, device.writes, device.flushes)
	}
	device = newTraceDevice(frontier, [3]storagewalfrontierrecord.Record{expected, expected, expected}, -1)
	wrong := expected
	wrong.LastCommitLSN++
	if got, gotErr := Reconcile(device, log, data, checkpoint, frontier, wrong); got != (Report{}) || gotErr != ErrFrontierChanged || len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("mismatch=(%+v,%v), writes=%v flushes=%d", got, gotErr, device.writes, device.flushes)
	}
	device = newTraceDevice(frontier, [3]storagewalfrontierrecord.Record{expected, minorityRecord(), storagewalfrontierrecord.Record{Epoch: 7, Generation: 7, LastCommitLSN: 30}}, -1)
	device.readErr = errInjectedFlush
	if got, gotErr := Reconcile(device, log, data, checkpoint, frontier, expected); got != (Report{}) || gotErr != errInjectedFlush || len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("capture refusal=(%+v,%v), writes=%v", got, gotErr, device.writes)
	}
}

func TestReconcileRepairsNonzeroPaddingDissent(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 64)
	expected := expectedRecord()
	device := newTraceDevice(frontier, [3]storagewalfrontierrecord.Record{expected, expected, expected}, -1)
	lastBlock := frontier.FirstBlock + frontier.BlocksPerPage + frontier.BlocksPerPage - 1
	device.blocks[lastBlock][len(device.blocks[lastBlock])-1] = 1
	report, err := Reconcile(device, log, data, checkpoint, frontier, expected)
	wantMask := [3]bool{true, false, true}
	if err != nil || report != (Report{Observed: storagewalfrontierquorum.Selection{Record: expected, Matching: wantMask}, Attempted: true, Slot: 1, WrittenBlocks: frontier.BlocksPerPage, Confirmed: true}) {
		t.Fatalf("padding repair=(%+v,%v)", report, err)
	}
	wantWrites := make([]int64, frontier.BlocksPerPage)
	for i := range wantWrites {
		wantWrites[i] = frontier.FirstBlock + frontier.BlocksPerPage + int64(i)
	}
	if !reflect.DeepEqual(device.writes, wantWrites) || device.flushes != 1 {
		t.Fatalf("writes=%v flushes=%d", device.writes, device.flushes)
	}
	pager, err := storagepageio.Open(device, frontier)
	if err != nil {
		t.Fatal(err)
	}
	page, err := pager.ReadPage(1)
	if err != nil || !bytes.Equal(page, recordPage(frontier, expected)) {
		t.Fatalf("repaired padded page=(%x,%v)", page, err)
	}
}

func TestReconcileNoQuorumMakesNoChanges(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 64)
	expected := expectedRecord()
	other := minorityRecord()
	newer := storagewalfrontierrecord.Record{Epoch: 7, Generation: 6, LastCommitLSN: 24}
	device := newTraceDevice(frontier, [3]storagewalfrontierrecord.Record{expected, other, newer}, -1)
	before := cloneTrace(device)
	got, err := Reconcile(device, log, data, checkpoint, frontier, expected)
	if got != (Report{}) || err != storagewalfrontierquorum.ErrNoQuorum {
		t.Fatalf("no quorum=(%+v,%v)", got, err)
	}
	if len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("refusal performed effects: writes=%v flushes=%d", device.writes, device.flushes)
	}
	for block, content := range before.blocks {
		if !bytes.Equal(device.blocks[block], content) {
			t.Fatalf("refusal changed block %d", block)
		}
	}
}

func TestReconcileWriteFailuresReportExactPrefix(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(13, 64)
	expected := expectedRecord()
	const slot = int64(2)
	for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
		device := newTraceDevice(frontier, [3]storagewalfrontierrecord.Record{expected, expected, expected}, slot)
		device.failWrite = frontier.FirstBlock + slot*frontier.BlocksPerPage + offset
		report, err := Reconcile(device, log, data, checkpoint, frontier, expected)
		wantMask := [3]bool{true, true, false}
		if err != errInjectedWrite || report != (Report{Observed: storagewalfrontierquorum.Selection{Record: expected, Matching: wantMask}, Attempted: true, Slot: slot, WrittenBlocks: offset}) {
			t.Fatalf("write offset %d=(%+v,%v)", offset, report, err)
		}
		if device.flushes != 0 || int64(len(device.writes)) != offset+1 {
			t.Fatalf("write offset %d attempted=%v flushes=%d", offset, device.writes, device.flushes)
		}
	}
}

func TestReconcileBarrierFailurePreservesExactReceipt(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 64)
	expected := expectedRecord()
	const slot = int64(1)
	device := newTraceDevice(frontier, [3]storagewalfrontierrecord.Record{expected, expected, expected}, slot)
	device.flushErr = errInjectedFlush
	report, err := Reconcile(device, log, data, checkpoint, frontier, expected)
	want := Report{Observed: storagewalfrontierquorum.Selection{Record: expected, Matching: [3]bool{true, false, true}}, Attempted: true, Slot: slot, WrittenBlocks: frontier.BlocksPerPage}
	if err != errInjectedFlush || report != want || device.flushes != 1 || int64(len(device.writes)) != frontier.BlocksPerPage {
		t.Fatalf("flush refusal=(%+v,%v), writes=%v flushes=%d", report, err, device.writes, device.flushes)
	}
}

func timedLayouts() (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, hddgeometry.Geometry) {
	geometry := hddgeometry.Geometry{Cylinders: 1, Surfaces: 2, SectorsPerTrack: 32}
	blockGeometry, _ := geometry.BlockGeometry()
	log, data, checkpoint, frontier := testLayouts(blockGeometry.BytesPerBlock, blockGeometry.BlockCount)
	return log, data, checkpoint, frontier, geometry
}

func newTimedBaseline(t *testing.T, frontier storagepagelayout.Layout, geometry hddgeometry.Geometry, dissentSlot int64) *hddsparseblockdevice.Device {
	t.Helper()
	device, err := hddsparseblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	records := [3]storagewalfrontierrecord.Record{expectedRecord(), expectedRecord(), expectedRecord()}
	records[dissentSlot] = minorityRecord()
	page := make([]byte, int(frontier.BlocksPerPage*frontier.Geometry.BytesPerBlock))
	for pageID, record := range records {
		clear(page)
		copy(page, encodeFrame(t, record))
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			start := int(offset * frontier.Geometry.BytesPerBlock)
			end := start + int(frontier.Geometry.BytesPerBlock)
			block := frontier.FirstBlock + int64(pageID)*frontier.BlocksPerPage + offset
			if err := device.WriteBlock(block, page[start:end]); err != nil {
				t.Fatal(err)
			}
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	return device
}

func timedCut(index int64, cut hddwritecrashcuts.Cut) *hddwritebackcache.BarrierCut {
	return &hddwritebackcache.BarrierCut{Kind: hddwritebackcache.AtSector, SectorIndex: index, MediaCut: cut}
}

func assertTimedImage(t *testing.T, device *hddsparseblockdevice.Device, frontier storagepagelayout.Layout) {
	t.Helper()
	for block := int64(0); block < device.Geometry().BlockCount; block++ {
		got, err := device.ReadBlock(block)
		if err != nil {
			t.Fatal(err)
		}
		want := make([]byte, int(device.Geometry().BytesPerBlock))
		if block >= frontier.FirstBlock && block < frontier.FirstBlock+3*frontier.BlocksPerPage {
			offset := (block - frontier.FirstBlock) % frontier.BlocksPerPage
			page := recordPage(frontier, expectedRecord())
			start := int(offset * frontier.Geometry.BytesPerBlock)
			copy(want, page[start:start+len(want)])
		}
		if !bytes.Equal(got, want) {
			t.Fatalf("block %d bytes=%x want=%x", block, got, want)
		}
	}
}

func TestTimedHDDReconcileCutsAndRestart(t *testing.T) {
	log, data, checkpoint, frontier, geometry := timedLayouts()
	cuts := []*hddwritebackcache.BarrierCut{{Kind: hddwritebackcache.BeforeFirstSector}}
	for sector := int64(0); sector < frontier.BlocksPerPage; sector++ {
		prefix := 4
		cuts = append(cuts, timedCut(sector, hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.DuringMediaWrite, WrittenPrefix: &prefix}))
	}
	cuts = append(cuts,
		timedCut(frontier.BlocksPerPage-1, hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.AfterMediaWriteBeforeResponse}),
		&hddwritebackcache.BarrierCut{Kind: hddwritebackcache.AfterAllMedia},
		&hddwritebackcache.BarrierCut{Kind: hddwritebackcache.BarrierComplete},
	)
	for slot := int64(0); slot < 3; slot++ {
		for cutIndex, cut := range cuts {
			t.Run(string(rune('0'+slot))+"-"+string(rune('a'+cutIndex)), func(t *testing.T) {
				base := newTimedBaseline(t, frontier, geometry, slot)
				device := &timedDevice{device: base, cut: cut, failWrite: -1}
				report, err := Reconcile(device, log, data, checkpoint, frontier, expectedRecord())
				if cut.Kind == hddwritebackcache.BarrierComplete {
					if err != nil || !report.Confirmed || !report.Attempted || report.Slot != slot {
						t.Fatalf("complete cut=(%+v,%v)", report, err)
					}
					assertTimedImage(t, base, frontier)
					return
				}
				if err != errLostAck || report.Confirmed || !report.Attempted || report.Slot != slot || report.WrittenBlocks != frontier.BlocksPerPage {
					t.Fatalf("interrupted cut=(%+v,%v)", report, err)
				}
				restarted, restartErr := base.Restart()
				if restartErr != nil {
					t.Fatal(restartErr)
				}
				retryDevice := &timedDevice{device: restarted, failWrite: -1}
				retry, retryErr := Reconcile(retryDevice, log, data, checkpoint, frontier, expectedRecord())
				if retryErr != nil || !retry.Confirmed || retry.Observed.Record != expectedRecord() {
					t.Fatalf("retry=(%+v,%v)", retry, retryErr)
				}
				if cut.Kind == hddwritebackcache.AfterAllMedia || (cut.Kind == hddwritebackcache.AtSector && cut.SectorIndex == frontier.BlocksPerPage-1 && cut.MediaCut.Kind == hddwritecrashcuts.AfterMediaWriteBeforeResponse) {
					if retry.Attempted {
						t.Fatal("retry rewrote a fully persisted but unacknowledged target")
					}
				} else if !retry.Attempted || retry.Slot != slot {
					t.Fatalf("retry did not repair dissenting slot: %+v", retry)
				}
				assertTimedImage(t, restarted, frontier)
			})
		}
	}
}

func TestTimedHDDBlockWriteFailuresRestartAndResume(t *testing.T) {
	log, data, checkpoint, frontier, geometry := timedLayouts()
	for slot := int64(0); slot < 3; slot++ {
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			t.Run(string(rune('0'+slot))+"-"+string(rune('a'+offset)), func(t *testing.T) {
				base := newTimedBaseline(t, frontier, geometry, slot)
				failBlock := frontier.FirstBlock + slot*frontier.BlocksPerPage + offset
				device := &timedDevice{device: base, failWrite: failBlock}
				report, err := Reconcile(device, log, data, checkpoint, frontier, expectedRecord())
				if err != errInjectedWrite || !report.Attempted || report.Slot != slot || report.WrittenBlocks != offset || report.Confirmed {
					t.Fatalf("block write refusal=(%+v,%v)", report, err)
				}
				if device.flushes != 0 {
					t.Fatalf("flush count after failed block write=%d", device.flushes)
				}
				restarted, err := base.Restart()
				if err != nil {
					t.Fatal(err)
				}
				retry, retryErr := Reconcile(&timedDevice{device: restarted, failWrite: -1}, log, data, checkpoint, frontier, expectedRecord())
				if retryErr != nil || !retry.Confirmed || !retry.Attempted || retry.Slot != slot {
					t.Fatalf("post-write-refusal retry=(%+v,%v)", retry, retryErr)
				}
				assertTimedImage(t, restarted, frontier)
			})
		}
	}
}

func FuzzReconcileNoWriteBeforeExpectedAdmission(f *testing.F) {
	_, _, _, frontier := testLayouts(13, 64)
	expected := expectedRecord()
	old := minorityRecord()
	for _, records := range [][3]storagewalfrontierrecord.Record{
		{expected, expected, expected},
		{expected, expected, old},
		{old, expected, storagewalfrontierrecord.Record{Epoch: 7, Generation: 7, LastCommitLSN: 40}},
	} {
		device := newTraceDevice(frontier, records, -1)
		var pages [3][]byte
		pager, err := storagepageio.Open(device, frontier)
		if err != nil {
			f.Fatal(err)
		}
		for pageID := int64(0); pageID < 3; pageID++ {
			pages[pageID], err = pager.ReadPage(pageID)
			if err != nil {
				f.Fatal(err)
			}
		}
		f.Add(expected.Epoch, expected.Generation, expected.LastCommitLSN, pages[0], pages[1], pages[2])
	}
	f.Fuzz(func(t *testing.T, epoch, generation, rank uint64, page0, page1, page2 []byte) {
		if len(page0) > 128 || len(page1) > 128 || len(page2) > 128 {
			t.Skip()
		}
		log, data, checkpoint, frontier := testLayouts(13, 64)
		inputs := [3][]byte{page0, page1, page2}
		device := &traceDevice{geometry: frontier.Geometry, blocks: make(map[int64][]byte), failWrite: -1}
		for i, source := range inputs {
			page := make([]byte, int(frontier.BlocksPerPage*frontier.Geometry.BytesPerBlock))
			copy(page, source)
			putPage(device, frontier, int64(i), page)
		}
		expected := storagewalfrontierrecord.Record{Epoch: epoch, Generation: generation, LastCommitLSN: rank}
		observed, observeErr := storagewalfrontiercapture.Capture(device, log, data, checkpoint, frontier, epoch)
		device = cloneTrace(device)
		want := Report{}
		var wantErr error
		if observeErr != nil {
			wantErr = observeErr
		} else if observed.Record != expected {
			wantErr = ErrFrontierChanged
		} else if observed.Matching == ([3]bool{true, true, true}) {
			want = Report{Observed: observed, Confirmed: true}
		} else {
			slot := int64(0)
			for i, matches := range observed.Matching {
				if !matches {
					slot = int64(i)
					break
				}
			}
			want = Report{Observed: observed, Attempted: true, Slot: slot, WrittenBlocks: frontier.BlocksPerPage, Confirmed: true}
		}
		got, err := Reconcile(device, log, data, checkpoint, frontier, expected)
		if got != want || err != wantErr {
			t.Fatalf("reconcile=(%+v,%v), model=(%+v,%v)", got, err, want, wantErr)
		}
		if got.Attempted && len(device.writes) != int(frontier.BlocksPerPage) {
			t.Fatalf("attempted write count=%d", len(device.writes))
		}
		if !got.Attempted && len(device.writes) != 0 {
			t.Fatalf("unattempted path wrote blocks %v", device.writes)
		}
	})
}

func cloneTrace(source *traceDevice) *traceDevice {
	result := &traceDevice{geometry: source.geometry, blocks: make(map[int64][]byte, len(source.blocks)), failWrite: -1}
	for block, data := range source.blocks {
		result.blocks[block] = bytes.Clone(data)
	}
	return result
}

func TestLowerPageIOErrorIdentity(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 64)
	expected := expectedRecord()
	device := newTraceDevice(frontier, [3]storagewalfrontierrecord.Record{expected, expected, minorityRecord()}, -1)
	device.readErr = errInjectedFlush
	if got, err := Reconcile(device, log, data, checkpoint, frontier, expected); got != (Report{}) || err != errInjectedFlush {
		t.Fatalf("capture error changed=(%+v,%v)", got, err)
	}
}

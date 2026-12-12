package storagewalfrontiercapture

import (
	"bytes"
	"encoding/binary"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddsparseblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout"
	storagewaldatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout"
	storagewalfrontierquorum "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-quorum"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

var errInjectedRead = errors.New("injected physical read failure")

type traceDevice struct {
	geometry blockdevicecontract.Geometry
	blocks   map[int64][]byte
	readErr  map[int64]error
	short    map[int64]bool
	reads    []int64
	writes   int
	flushes  int
}

func (device *traceDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }

type countedHDD struct {
	device  *hddsparseblockdevice.Device
	reads   int
	writes  int
	flushes int
}

func (device *countedHDD) Geometry() blockdevicecontract.Geometry { return device.device.Geometry() }
func (device *countedHDD) ReadBlock(block int64) ([]byte, error) {
	device.reads++
	return device.device.ReadBlock(block)
}
func (device *countedHDD) WriteBlock(block int64, data []byte) error {
	device.writes++
	return device.device.WriteBlock(block, data)
}
func (device *countedHDD) Flush() error {
	device.flushes++
	return device.device.Flush()
}

func (device *traceDevice) ReadBlock(block int64) ([]byte, error) {
	device.reads = append(device.reads, block)
	if err := device.readErr[block]; err != nil {
		return nil, err
	}
	width := int(device.geometry.BytesPerBlock)
	if device.short[block] {
		width--
	}
	result := make([]byte, width)
	copy(result, device.blocks[block])
	return result, nil
}

func (device *traceDevice) WriteBlock(block int64, _ []byte) error {
	device.writes++
	return nil
}

func (device *traceDevice) Flush() error {
	device.flushes++
	return nil
}

func testLayouts(width, count int64) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	geometry := blockdevicecontract.Geometry{BlockCount: count, BytesPerBlock: width}
	ceil := func(bytes int64) int64 { return 1 + (bytes-1)/width }
	logBlocks := ceil(storagewalfrontierrecord.FrameBytes + width)
	data := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 3 * logBlocks, PageCount: 1, BlocksPerPage: 1}
	log := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 3, BlocksPerPage: logBlocks}
	checkpointBlocks := ceil(40)
	checkpoint := storagepagelayout.Layout{Geometry: geometry, FirstBlock: data.FirstBlock + data.PageCount, PageCount: 2, BlocksPerPage: checkpointBlocks}
	frontierBlocks := ceil(storagewalfrontierrecord.FrameBytes)
	frontier := storagepagelayout.Layout{Geometry: geometry, FirstBlock: checkpoint.FirstBlock + checkpoint.PageCount*checkpoint.BlocksPerPage, PageCount: 3, BlocksPerPage: frontierBlocks}
	return log, data, checkpoint, frontier
}

func modelCRC(data []byte) uint32 {
	crc := ^uint32(0)
	for _, b := range data {
		crc ^= uint32(b)
		for bit := 0; bit < 8; bit++ {
			mask := uint32(0) - (crc & 1)
			crc = crc>>1 ^ (0x82f63b78 & mask)
		}
	}
	return ^crc
}

func makeFrame(record storagewalfrontierrecord.Record) []byte {
	payload := make([]byte, 32)
	copy(payload[:4], "DBWF")
	payload[4] = 1
	binary.LittleEndian.PutUint64(payload[8:16], record.Epoch)
	binary.LittleEndian.PutUint64(payload[16:24], record.Generation)
	binary.LittleEndian.PutUint64(payload[24:32], record.LastCommitLSN)
	frame := make([]byte, storagewalfrontierrecord.FrameBytes)
	copy(frame[:4], "DBRF")
	frame[4] = 1
	binary.LittleEndian.PutUint32(frame[8:12], uint32(len(payload)))
	copy(frame[12:44], payload)
	binary.LittleEndian.PutUint32(frame[44:48], modelCRC(frame[:44]))
	return frame
}

func makeDevice(log, data, checkpoint, frontier storagepagelayout.Layout, frames [3][]byte) *traceDevice {
	device := &traceDevice{
		geometry: frontier.Geometry,
		blocks:   make(map[int64][]byte),
		readErr:  make(map[int64]error),
		short:    make(map[int64]bool),
	}
	width := int(frontier.Geometry.BytesPerBlock)
	pageBytes := int(frontier.BlocksPerPage) * width
	for i, frame := range frames {
		page := make([]byte, pageBytes)
		copy(page, frame)
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			start := int(offset) * width
			device.blocks[frontier.FirstBlock+int64(i)*frontier.BlocksPerPage+offset] = bytes.Clone(page[start : start+width])
		}
	}
	return device
}

func expectedReadOrder(layout storagepagelayout.Layout) []int64 {
	result := make([]int64, 0, layout.PageCount*layout.BlocksPerPage)
	for page := int64(0); page < layout.PageCount; page++ {
		for offset := int64(0); offset < layout.BlocksPerPage; offset++ {
			result = append(result, layout.FirstBlock+page*layout.BlocksPerPage+offset)
		}
	}
	return result
}

func TestValidateMinimalWholeBlocksAndExactBoundary(t *testing.T) {
	for _, width := range []int64{8, 13, 16, 64} {
		log, data, checkpoint, frontier := testLayouts(width, 256)
		if err := Validate(log, data, checkpoint, frontier); err != nil {
			t.Fatalf("width %d layouts refused: %v", width, err)
		}
		wantBlocks := int64(1 + (storagewalfrontierrecord.FrameBytes-1)/int(width))
		if frontier.BlocksPerPage != wantBlocks {
			t.Fatalf("width %d frontier blocks/page=%d want %d", width, frontier.BlocksPerPage, wantBlocks)
		}
	}
	// At sixteen bytes per block, 28 blocks are exactly occupied by all four
	// disjoint regions at their minimum legal widths.
	log, data, checkpoint, frontier := testLayouts(16, 28)
	if end := frontier.FirstBlock + frontier.PageCount*frontier.BlocksPerPage; end != 28 {
		t.Fatalf("fixture does not meet exact boundary: end=%d", end)
	}
	if err := Validate(log, data, checkpoint, frontier); err != nil {
		t.Fatalf("exact-end layout refused: %v", err)
	}
}

func TestValidateLargePortableIntervalsAtBoundary(t *testing.T) {
	const maxBlocks = int64(9_007_199_254_740_991)
	log, data, checkpoint, frontier := testLayouts(8, maxBlocks)
	usedEnd := frontier.FirstBlock + frontier.PageCount*frontier.BlocksPerPage
	shift := maxBlocks - usedEnd
	log.FirstBlock += shift
	data.FirstBlock += shift
	checkpoint.FirstBlock += shift
	frontier.FirstBlock += shift
	if end := frontier.FirstBlock + frontier.PageCount*frontier.BlocksPerPage; end != maxBlocks {
		t.Fatalf("portable endpoint=%d, want %d", end, maxBlocks)
	}
	if err := Validate(log, data, checkpoint, frontier); err != nil {
		t.Fatalf("portable-boundary layout refused: %v", err)
	}
}

func TestValidateFrontierAdjoinsReservationsOnBothSides(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 50)
	frontier.FirstBlock = log.FirstBlock + log.PageCount*log.BlocksPerPage
	data.FirstBlock = frontier.FirstBlock + frontier.PageCount*frontier.BlocksPerPage
	checkpoint.FirstBlock = data.FirstBlock + data.PageCount*data.BlocksPerPage
	if err := Validate(log, data, checkpoint, frontier); err != nil {
		t.Fatalf("adjacent frontier interval refused: %v", err)
	}
}

func TestValidateDetectsEachFrontierOverlapIndependently(t *testing.T) {
	tests := []struct {
		name  string
		place func(*storagepagelayout.Layout, *storagepagelayout.Layout, *storagepagelayout.Layout, *storagepagelayout.Layout)
	}{
		{"log", func(log, data, checkpoint, frontier *storagepagelayout.Layout) {
			log.FirstBlock = 40
			data.FirstBlock = 0
			checkpoint.FirstBlock = 2
			frontier.FirstBlock = 50
		}},
		{"data", func(log, data, checkpoint, frontier *storagepagelayout.Layout) {
			log.FirstBlock = 0
			data.FirstBlock = 50
			checkpoint.FirstBlock = 80
			frontier.FirstBlock = 50
		}},
		{"checkpoint", func(log, data, checkpoint, frontier *storagepagelayout.Layout) {
			log.FirstBlock = 0
			data.FirstBlock = 22
			checkpoint.FirstBlock = 50
			frontier.FirstBlock = 55
		}},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			log, data, checkpoint, frontier := testLayouts(8, 128)
			tc.place(&log, &data, &checkpoint, &frontier)
			if err := Validate(log, data, checkpoint, frontier); err != ErrFrontierOverlap {
				t.Fatalf("%s overlap error=%v", tc.name, err)
			}
		})
	}
}

func TestValidatePreservesLayoutShapeGeometryAndOverlapOrder(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 64)
	badLog := log
	badLog.PageCount = 2
	if err := Validate(badLog, data, checkpoint, frontier); err != storagewaldatalayout.ErrLogTooSmall {
		t.Fatalf("log layout error=%v", err)
	}
	badCheckpoint := checkpoint
	badCheckpoint.PageCount = 1
	if err := Validate(log, data, badCheckpoint, frontier); err != storagewalcheckpointlayout.ErrCheckpointShape {
		t.Fatalf("checkpoint error=%v", err)
	}
	badFrontier := frontier
	badFrontier.FirstBlock = -1
	if err := Validate(log, data, checkpoint, badFrontier); err != storagepagelayout.ErrInvalidLayout {
		t.Fatalf("frontier layout error=%v", err)
	}
	mismatch := frontier
	mismatch.Geometry.BytesPerBlock++
	if err := Validate(log, data, checkpoint, mismatch); err != storagepageio.ErrGeometryMismatch {
		t.Fatalf("frontier geometry error=%v", err)
	}
	wrongShape := frontier
	wrongShape.PageCount = 2
	if err := Validate(log, data, checkpoint, wrongShape); err != ErrFrontierShape {
		t.Fatalf("frontier count error=%v", err)
	}
	for _, blocksPerPage := range []int64{frontier.BlocksPerPage - 1, frontier.BlocksPerPage + 1} {
		wrongBlocks := frontier
		wrongBlocks.BlocksPerPage = blocksPerPage
		if err := Validate(log, data, checkpoint, wrongBlocks); err != ErrFrontierShape {
			t.Fatalf("frontier width %d error=%v", blocksPerPage, err)
		}
	}
	for _, first := range []int64{log.FirstBlock, data.FirstBlock, checkpoint.FirstBlock + checkpoint.PageCount*checkpoint.BlocksPerPage - 1} {
		overlap := frontier
		overlap.FirstBlock = first
		if err := Validate(log, data, checkpoint, overlap); err != ErrFrontierOverlap {
			t.Fatalf("overlap at %d error=%v", first, err)
		}
	}
}

func TestCaptureReadsThreePagesInOrderAndDoesNotWrite(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 64)
	old := storagewalfrontierrecord.Record{Epoch: 3, Generation: 4, LastCommitLSN: 12}
	newer := storagewalfrontierrecord.Record{Epoch: 3, Generation: 5, LastCommitLSN: 19}
	frames := [3][]byte{makeFrame(newer), makeFrame(old), makeFrame(newer)}
	device := makeDevice(log, data, checkpoint, frontier, frames)
	got, err := Capture(device, log, data, checkpoint, frontier, 3)
	want := storagewalfrontierquorum.Selection{Record: newer, Matching: [3]bool{true, false, true}}
	if err != nil || got != want {
		t.Fatalf("Capture=(%+v,%v), want %+v", got, err, want)
	}
	if !reflect.DeepEqual(device.reads, expectedReadOrder(frontier)) {
		t.Fatalf("physical reads=%v", device.reads)
	}
	if device.writes != 0 || device.flushes != 0 {
		t.Fatalf("Capture wrote=%d flushed=%d", device.writes, device.flushes)
	}
}

func TestCaptureReadAndWidthFailuresPrecedeQuorum(t *testing.T) {
	for _, usableQuorum := range []bool{true, false} {
		log, data, checkpoint, frontier := testLayouts(8, 64)
		newer := storagewalfrontierrecord.Record{Epoch: 1, Generation: 5, LastCommitLSN: 19}
		old := storagewalfrontierrecord.Record{Epoch: 1, Generation: 4, LastCommitLSN: 12}
		frames := [3][]byte{makeFrame(newer), makeFrame(newer), makeFrame(old)}
		if !usableQuorum {
			frames = [3][]byte{makeFrame(newer), makeFrame(old), makeFrame(storagewalfrontierrecord.Record{Epoch: 1, Generation: 7, LastCommitLSN: 29})}
		}
		for _, widthFailure := range []bool{false, true} {
			for _, block := range expectedReadOrder(frontier) {
				device := makeDevice(log, data, checkpoint, frontier, frames)
				if widthFailure {
					device.short[block] = true
				} else {
					device.readErr[block] = errInjectedRead
				}
				got, err := Capture(device, log, data, checkpoint, frontier, 1)
				wantErr := error(errInjectedRead)
				if widthFailure {
					wantErr = storagepageio.ErrBlockWidthMismatch
				}
				if err != wantErr || got != (storagewalfrontierquorum.Selection{}) {
					t.Fatalf("quorum=%v width=%v block=%d result=(%+v,%v) want %v", usableQuorum, widthFailure, block, got, err, wantErr)
				}
				order := expectedReadOrder(frontier)
				stop := 0
				for i, candidate := range order {
					if candidate == block {
						stop = i + 1
						break
					}
				}
				if !reflect.DeepEqual(device.reads, order[:stop]) || device.writes != 0 || device.flushes != 0 {
					t.Fatalf("read failure order=%v expected=%v writes=%d flushes=%d", device.reads, order[:stop], device.writes, device.flushes)
				}
			}
		}
	}
}

func TestNonzeroPaddingIsNonvote(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(13, 40)
	newer := storagewalfrontierrecord.Record{Epoch: 2, Generation: 5, LastCommitLSN: 19}
	old := storagewalfrontierrecord.Record{Epoch: 2, Generation: 4, LastCommitLSN: 12}
	frames := [3][]byte{makeFrame(newer), makeFrame(newer), makeFrame(old)}
	device := makeDevice(log, data, checkpoint, frontier, frames)
	lastPaddingBlock := frontier.FirstBlock + 2*frontier.BlocksPerPage + frontier.BlocksPerPage - 1
	device.blocks[lastPaddingBlock][12] = 0x80 // page bytes 52, frontier frame ends at 48.
	got, err := Capture(device, log, data, checkpoint, frontier, 2)
	if err != nil || got != (storagewalfrontierquorum.Selection{Record: newer, Matching: [3]bool{true, true, false}}) {
		t.Fatalf("padded third copy=(%+v,%v)", got, err)
	}
	// With only one unpadded copy of each record, the padded old copy cannot
	// complete the old quorum.
	frames = [3][]byte{makeFrame(newer), makeFrame(old), makeFrame(old)}
	device = makeDevice(log, data, checkpoint, frontier, frames)
	device.blocks[lastPaddingBlock][12] = 1
	got, err = Capture(device, log, data, checkpoint, frontier, 2)
	if err != storagewalfrontierquorum.ErrNoQuorum || got != (storagewalfrontierquorum.Selection{}) {
		t.Fatalf("nonvoting padding made quorum=(%+v,%v)", got, err)
	}
}

func TestCaptureEpochAndDevicePrecedenceBeforeReads(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 64)
	device := makeDevice(log, data, checkpoint, frontier, [3][]byte{})
	badLog := log
	badLog.PageCount = 2
	if got, err := Capture(device, badLog, data, checkpoint, frontier, 0); err != storagewalfrontierquorum.ErrEpoch || got != (storagewalfrontierquorum.Selection{}) || len(device.reads) != 0 {
		t.Fatalf("epoch/layout/read precedence=(%+v,%v) reads=%v", got, err, device.reads)
	}
	if got, err := Capture(device, log, data, checkpoint, frontier, maxPortableEpoch+1); err != storagewalfrontierquorum.ErrEpoch || got != (storagewalfrontierquorum.Selection{}) || len(device.reads) != 0 {
		t.Fatalf("epoch ceiling precedence=(%+v,%v) reads=%v", got, err, device.reads)
	}
	if got, err := Capture(device, badLog, data, checkpoint, frontier, 1); err != storagewaldatalayout.ErrLogTooSmall || got != (storagewalfrontierquorum.Selection{}) || len(device.reads) != 0 {
		t.Fatalf("layout/read precedence=(%+v,%v) reads=%v", got, err, device.reads)
	}
	if got, err := Capture(nil, log, data, checkpoint, frontier, 1); err != storagepageio.ErrInvalidDevice || got != (storagewalfrontierquorum.Selection{}) {
		t.Fatalf("nil device refusal=(%+v,%v)", got, err)
	}
	mismatch := &traceDevice{geometry: blockdevicecontract.Geometry{BlockCount: 64, BytesPerBlock: 16}, blocks: map[int64][]byte{}, readErr: map[int64]error{}, short: map[int64]bool{}}
	if got, err := Capture(mismatch, log, data, checkpoint, frontier, 1); err != storagepageio.ErrGeometryMismatch || got != (storagewalfrontierquorum.Selection{}) || len(mismatch.reads) != 0 {
		t.Fatalf("device geometry refusal=(%+v,%v) reads=%v", got, err, mismatch.reads)
	}
}

func TestCaptureActualTimedSparseHDD(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 1, Surfaces: 2, SectorsPerTrack: 32}
	blockGeometry, err := geometry.BlockGeometry()
	if err != nil {
		t.Fatal(err)
	}
	log, data, checkpoint, frontier := testLayouts(blockGeometry.BytesPerBlock, blockGeometry.BlockCount)
	device, err := hddsparseblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	old := storagewalfrontierrecord.Record{Epoch: 6, Generation: 9, LastCommitLSN: 31}
	newer := storagewalfrontierrecord.Record{Epoch: 6, Generation: 10, LastCommitLSN: 41}
	frames := [3][]byte{makeFrame(newer), makeFrame(old), makeFrame(newer)}
	pageBytes := int(frontier.BlocksPerPage * blockGeometry.BytesPerBlock)
	for pageID, frame := range frames {
		page := make([]byte, pageBytes)
		copy(page, frame)
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			start := int(offset * blockGeometry.BytesPerBlock)
			end := start + int(blockGeometry.BytesPerBlock)
			block := frontier.FirstBlock + int64(pageID)*frontier.BlocksPerPage + offset
			if err := device.WriteBlock(block, page[start:end]); err != nil {
				t.Fatal(err)
			}
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	counted := &countedHDD{device: device}
	got, err := Capture(counted, log, data, checkpoint, frontier, 6)
	if err != nil || got != (storagewalfrontierquorum.Selection{Record: newer, Matching: [3]bool{true, false, true}}) {
		t.Fatalf("timed sparse HDD capture=(%+v,%v)", got, err)
	}
	if counted.reads != int(frontier.PageCount*frontier.BlocksPerPage) || counted.writes != 0 || counted.flushes != 0 {
		t.Fatalf("timed HDD operations: reads=%d writes=%d flushes=%d", counted.reads, counted.writes, counted.flushes)
	}
	for pageID, frame := range frames {
		page := make([]byte, pageBytes)
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			block := frontier.FirstBlock + int64(pageID)*frontier.BlocksPerPage + offset
			gotBlock, err := device.ReadBlock(block)
			if err != nil {
				t.Fatal(err)
			}
			copy(page[int(offset*blockGeometry.BytesPerBlock):], gotBlock)
		}
		if !bytes.Equal(page[:storagewalfrontierrecord.FrameBytes], frame) || hasNonzeroPadding(page[storagewalfrontierrecord.FrameBytes:]) {
			t.Fatalf("timed HDD page %d changed or has nonzero pad", pageID)
		}
	}
}

func TestCaptureWrongEpochAndMalformedRecordVoting(t *testing.T) {
	log, data, checkpoint, frontier := testLayouts(8, 64)
	valid := storagewalfrontierrecord.Record{Epoch: 5, Generation: 3, LastCommitLSN: 8}
	other := storagewalfrontierrecord.Record{Epoch: 6, Generation: 1}
	frames := [3][]byte{makeFrame(valid), makeFrame(valid), makeFrame(other)}
	device := makeDevice(log, data, checkpoint, frontier, frames)
	got, err := Capture(device, log, data, checkpoint, frontier, 5)
	if err != storagewalfrontierquorum.ErrEpochMismatch || got != (storagewalfrontierquorum.Selection{}) {
		t.Fatalf("wrong epoch vote=(%+v,%v)", got, err)
	}
	invalid := makeFrame(valid)
	binary.LittleEndian.PutUint64(invalid[28:36], 1) // baseline generation with a nonzero commit rank.
	binary.LittleEndian.PutUint32(invalid[44:48], modelCRC(invalid[:44]))
	frames = [3][]byte{makeFrame(valid), makeFrame(valid), invalid}
	device = makeDevice(log, data, checkpoint, frontier, frames)
	got, err = Capture(device, log, data, checkpoint, frontier, 5)
	if err != nil || got != (storagewalfrontierquorum.Selection{Record: valid, Matching: [3]bool{true, true, false}}) {
		t.Fatalf("malformed generation did not abstain=(%+v,%v)", got, err)
	}
}

func FuzzCapturePages(f *testing.F) {
	base := storagewalfrontierrecord.Record{Epoch: 1, Generation: 2, LastCommitLSN: 4}
	newer := storagewalfrontierrecord.Record{Epoch: 1, Generation: 3, LastCommitLSN: 7}
	for _, records := range [][3]storagewalfrontierrecord.Record{
		{base, base, base},
		{newer, base, newer},
		{base, {}, base},
	} {
		pages := [3][]byte{}
		for i, record := range records {
			if record.Epoch != 0 {
				pages[i] = make([]byte, 52)
				copy(pages[i], makeFrame(record))
			}
		}
		f.Add(uint64(1), pages[0], pages[1], pages[2])
	}
	f.Fuzz(func(t *testing.T, epoch uint64, first, second, third []byte) {
		if len(first) > 128 || len(second) > 128 || len(third) > 128 {
			t.Skip()
		}
		log, data, checkpoint, frontier := testLayouts(13, 40)
		inputs := [3][]byte{first, second, third}
		device := &traceDevice{geometry: frontier.Geometry, blocks: make(map[int64][]byte), readErr: make(map[int64]error), short: make(map[int64]bool)}
		pageBytes := int(frontier.BlocksPerPage * frontier.Geometry.BytesPerBlock)
		width := int(frontier.Geometry.BytesPerBlock)
		var frames [3][]byte
		for i, source := range inputs {
			page := make([]byte, pageBytes)
			copy(page, source)
			if len(page) >= storagewalfrontierrecord.FrameBytes && !hasNonzeroPadding(page[storagewalfrontierrecord.FrameBytes:]) {
				frames[i] = bytes.Clone(page[:storagewalfrontierrecord.FrameBytes])
			}
			for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
				start := int(offset) * width
				device.blocks[frontier.FirstBlock+int64(i)*frontier.BlocksPerPage+offset] = bytes.Clone(page[start : start+width])
			}
		}
		want, wantErr := storagewalfrontierquorum.Select(epoch, frames)
		got, err := Capture(device, log, data, checkpoint, frontier, epoch)
		if err != wantErr || got != want {
			t.Fatalf("capture=(%+v,%v), lower-model=(%+v,%v)", got, err, want, wantErr)
		}
		if device.writes != 0 || device.flushes != 0 {
			t.Fatalf("Capture writes=%d flushes=%d", device.writes, device.flushes)
		}
	})
}

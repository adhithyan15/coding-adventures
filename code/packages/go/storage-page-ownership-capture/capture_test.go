package storagepageownershipcapture

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcell "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
)

var errReadInjected = errors.New("injected ownership-cell read failure")

func makeLayout(blockBytes int64) (storagepagelayout.Layout, int64) {
	blocksPerPage := (storagepageownershipcellMinWidth + blockBytes - 1) / blockBytes
	geometry := blockdevicecontract.Geometry{BlockCount: 512, BytesPerBlock: blockBytes}
	return storagepagelayout.Layout{Geometry: geometry, FirstBlock: 7, PageCount: 40, BlocksPerPage: blocksPerPage}, blocksPerPage
}

const storagepageownershipcellMinWidth = 56

func encodeState(t testing.TB, width, pageID int64, state storagepagelifecycle.State) []byte {
	t.Helper()
	page, err := storagepageownershipcell.EncodePage(width, pageID, state)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

type tracedDevice struct {
	inner   blockdevicecontract.Device
	reads   []int64
	writes  int
	flushes int
	failAt  int
	shortAt int
}

func (device *tracedDevice) Geometry() blockdevicecontract.Geometry { return device.inner.Geometry() }
func (device *tracedDevice) ReadBlock(block int64) ([]byte, error) {
	device.reads = append(device.reads, block)
	if len(device.reads) == device.failAt {
		return nil, errReadInjected
	}
	value, err := device.inner.ReadBlock(block)
	if err != nil {
		return nil, err
	}
	if len(device.reads) == device.shortAt {
		return value[:len(value)-1], nil
	}
	return value, nil
}
func (device *tracedDevice) WriteBlock(block int64, data []byte) error {
	device.writes++
	return device.inner.WriteBlock(block, data)
}
func (device *tracedDevice) Flush() error {
	device.flushes++
	return device.inner.Flush()
}

func seedCell(t *testing.T, device blockdevicecontract.Device, data storagepagelayout.Layout, cellID, pageID int64, state storagepagelifecycle.State) {
	t.Helper()
	pager, err := storagepageio.Open(device, data)
	if err != nil {
		t.Fatal(err)
	}
	page := encodeState(t, data.BlocksPerPage*data.Geometry.BytesPerBlock, pageID, state)
	if _, err := pager.WritePage(cellID, page); err != nil {
		t.Fatal(err)
	}
	if err := pager.Flush(); err != nil {
		t.Fatal(err)
	}
}

func TestCaptureReadsExactlyTheMappedCellAcrossBlockWidths(t *testing.T) {
	for _, blockBytes := range []int64{8, 13, 16, 32} {
		t.Run(string(rune('A'+blockBytes)), func(t *testing.T) {
			data, blocksPerPage := makeLayout(blockBytes)
			base, err := memoryblockdevice.New(data.Geometry)
			if err != nil {
				t.Fatal(err)
			}
			managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
			cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
			pageID := int64(4)
			cellID := int64(22)
			state := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 3}
			seedCell(t, base, data, cellID, pageID, state)
			trace := &tracedDevice{inner: base}
			got, err := Capture(trace, data, managed, cells, pageID)
			if err != nil || got != (Snapshot{CellID: cellID, State: state}) {
				t.Fatalf("capture=(%+v,%v)", got, err)
			}
			wantReads := make([]int64, blocksPerPage)
			first := data.FirstBlock + cellID*blocksPerPage
			for index := range wantReads {
				wantReads[index] = first + int64(index)
			}
			if !reflect.DeepEqual(trace.reads, wantReads) || trace.writes != 0 || trace.flushes != 0 {
				t.Fatalf("I/O reads=%v want=%v writes=%d flushes=%d", trace.reads, wantReads, trace.writes, trace.flushes)
			}
		})
	}
}

func TestCaptureCellZeroAndAllLifecycleStates(t *testing.T) {
	data, _ := makeLayout(8)
	base, err := memoryblockdevice.New(data.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	managed := storagepageownershipplacement.PageRange{First: 10, Count: 5}
	cells := storagepageownershipplacement.PageRange{First: 0, Count: 5}
	states := []storagepagelifecycle.State{
		{},
		{Phase: storagepagelifecycle.Reserved, Generation: 1},
		{Phase: storagepagelifecycle.Live, Generation: 2},
		{Phase: storagepagelifecycle.Retired, Generation: 3, Epoch: 7, CommitLSN: 12},
		{Phase: storagepagelifecycle.Reusable, Generation: 4},
	}
	for index, state := range states {
		pageID, cellID := int64(10+index), int64(index)
		seedCell(t, base, data, cellID, pageID, state)
		got, err := Capture(base, data, managed, cells, pageID)
		if err != nil || got != (Snapshot{CellID: cellID, State: state}) {
			t.Fatalf("page=%d capture=(%+v,%v)", pageID, got, err)
		}
	}
}

func TestCaptureRejectsPlacementBeforeAnyDeviceEffect(t *testing.T) {
	data, _ := makeLayout(8)
	base, err := memoryblockdevice.New(data.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	trace := &tracedDevice{inner: base}
	_, err = Capture(trace, data,
		storagepageownershipplacement.PageRange{First: 2, Count: 4},
		storagepageownershipplacement.PageRange{First: 4, Count: 4}, 2)
	if err != storagepageownershipplacement.ErrOverlap || len(trace.reads) != 0 || trace.writes != 0 || trace.flushes != 0 {
		t.Fatalf("placement refusal err=%v reads=%v writes=%d flushes=%d", err, trace.reads, trace.writes, trace.flushes)
	}
}

func TestCaptureForwardsSignedManagedPageBoundariesBeforeIO(t *testing.T) {
	data, _ := makeLayout(8)
	base, err := memoryblockdevice.New(data.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	trace := &tracedDevice{inner: base}
	managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
	cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
	for _, pageID := range []int64{-1, 6, int64(^uint64(0) >> 1)} {
		got, err := Capture(trace, data, managed, cells, pageID)
		if err != storagepageownershipplacement.ErrManagedPage || !reflect.DeepEqual(got, Snapshot{}) || len(trace.reads) != 0 {
			t.Fatalf("page %d boundary=(%+v,%v) reads=%v", pageID, got, err, trace.reads)
		}
	}
}

func TestCapturePreservesEveryReadFailureAndShortBlock(t *testing.T) {
	data, blocksPerPage := makeLayout(8)
	base, err := memoryblockdevice.New(data.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	pageID := int64(5)
	managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
	cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
	cellID := int64(23)
	seedCell(t, base, data, cellID, pageID, storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 1, Epoch: 1, CommitLSN: 2})
	for ordinal := 1; ordinal <= int(blocksPerPage); ordinal++ {
		trace := &tracedDevice{inner: base, failAt: ordinal}
		got, err := Capture(trace, data, managed, cells, pageID)
		if err != errReadInjected || !reflect.DeepEqual(got, Snapshot{}) || len(trace.reads) != ordinal {
			t.Fatalf("read failure %d: result=%+v err=%v reads=%v", ordinal, got, err, trace.reads)
		}
		trace = &tracedDevice{inner: base, shortAt: ordinal}
		got, err = Capture(trace, data, managed, cells, pageID)
		if err != storagepageio.ErrBlockWidthMismatch || !reflect.DeepEqual(got, Snapshot{}) || len(trace.reads) != ordinal {
			t.Fatalf("short read %d: result=%+v err=%v reads=%v", ordinal, got, err, trace.reads)
		}
	}
}

func TestCaptureRejectsMalformedOrAliasedCellWithZeroSnapshot(t *testing.T) {
	data, _ := makeLayout(8)
	base, err := memoryblockdevice.New(data.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
	cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
	pageID, cellID := int64(4), int64(22)
	seedCell(t, base, data, cellID, pageID+1, storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 1})
	got, err := Capture(base, data, managed, cells, pageID)
	if err != storagepageownershipcell.ErrCellPageID || !reflect.DeepEqual(got, Snapshot{}) {
		t.Fatalf("aliased cell=(%+v,%v)", got, err)
	}
	seedCell(t, base, data, cellID, pageID, storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 1})
	pager, err := storagepageio.Open(base, data)
	if err != nil {
		t.Fatal(err)
	}
	page := make([]byte, data.BlocksPerPage*data.Geometry.BytesPerBlock)
	page[0] = 0xff
	if _, err := pager.WritePage(cellID, page); err != nil {
		t.Fatal(err)
	}
	if err := pager.Flush(); err != nil {
		t.Fatal(err)
	}
	got, err = Capture(base, data, managed, cells, pageID)
	if err == nil || !reflect.DeepEqual(got, Snapshot{}) {
		t.Fatalf("malformed cell=(%+v,%v)", got, err)
	}
}

func TestCaptureUsesDurableCellAfterVolatileReplacementAndRestart(t *testing.T) {
	data, _ := makeLayout(8)
	base, err := memoryblockdevice.New(data.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
	cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
	pageID, cellID := int64(4), int64(22)
	durable := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 1}
	volatile := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 1, Epoch: 2, CommitLSN: 3}
	seedCell(t, base, data, cellID, pageID, durable)
	pager, err := storagepageio.Open(base, data)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := pager.WritePage(cellID, encodeState(t, 56, pageID, volatile)); err != nil {
		t.Fatal(err)
	}
	got, err := Capture(base, data, managed, cells, pageID)
	if err != nil || got.State != volatile {
		t.Fatalf("volatile observation=(%+v,%v)", got, err)
	}
	restarted, err := base.Restart()
	if err != nil {
		t.Fatal(err)
	}
	got, err = Capture(restarted, data, managed, cells, pageID)
	if err != nil || got.State != durable {
		t.Fatalf("durable observation=(%+v,%v)", got, err)
	}
}

func FuzzCaptureOwnershipCell(f *testing.F) {
	for _, raw := range [][]byte{{}, {0}, {1, 2, 3}, bytes.Repeat([]byte{0}, 56)} {
		f.Add(raw)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 512 {
			t.Skip()
		}
		data, _ := makeLayout(8)
		base, err := memoryblockdevice.New(data.Geometry)
		if err != nil {
			t.Fatal(err)
		}
		managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
		cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
		pageID, cellID := int64(4), int64(22)
		page := make([]byte, 56)
		copy(page, raw)
		pager, err := storagepageio.Open(base, data)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := pager.WritePage(cellID, page); err != nil {
			t.Fatal(err)
		}
		if err := pager.Flush(); err != nil {
			t.Fatal(err)
		}
		trace := &tracedDevice{inner: base}
		got, err := Capture(trace, data, managed, cells, pageID)
		if trace.writes != 0 || trace.flushes != 0 {
			t.Fatal("Capture performed a write or flush")
		}
		from, fromErr := CaptureFrom(func(id int64) ([]byte, error) {
			if id != cellID {
				t.Fatalf("CaptureFrom read cell %d, want %d", id, cellID)
			}
			return page, nil
		}, data, managed, cells, pageID)
		if fromErr != err || from != got {
			t.Fatalf("CaptureFrom=(%+v,%v), device Capture=(%+v,%v)", from, fromErr, got, err)
		}
		if err == nil {
			if got.CellID != cellID {
				t.Fatalf("cell ID %d, want %d", got.CellID, cellID)
			}
			if storagepagelifecycle.Validate(got.State) != nil {
				t.Fatalf("invalid state %+v", got.State)
			}
		} else if !reflect.DeepEqual(got, Snapshot{}) {
			t.Fatalf("refusal returned nonzero snapshot %+v: %v", got, err)
		}
	})
}

func TestCaptureFromResolvesBeforeReaderAndReadsExactlyOneCell(t *testing.T) {
	data, _ := makeLayout(8)
	managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
	cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
	pageID, cellID := int64(4), int64(22)
	state := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 3, Epoch: 2, CommitLSN: 9}
	page := encodeState(t, 56, pageID, state)
	reads := make([]int64, 0, 2)
	got, err := CaptureFrom(func(id int64) ([]byte, error) {
		reads = append(reads, id)
		return append([]byte(nil), page...), nil
	}, data, managed, cells, pageID)
	if err != nil || got != (Snapshot{CellID: cellID, State: state}) || !reflect.DeepEqual(reads, []int64{cellID}) {
		t.Fatalf("CaptureFrom=(%+v,%v), reads=%v", got, err, reads)
	}
}

func TestCaptureFromPlacementAndNilReaderPrecedence(t *testing.T) {
	data, _ := makeLayout(8)
	invalidLayout := data
	invalidLayout.PageCount = 0
	managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
	cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
	if got, err := CaptureFrom(nil, invalidLayout, managed, cells, 4); err != storagepagelayout.ErrInvalidLayout || got != (Snapshot{}) {
		t.Fatalf("invalid layout over nil reader=(%+v,%v)", got, err)
	}
	if got, err := CaptureFrom(nil, data, managed, cells, 1); err != storagepageownershipplacement.ErrManagedPage || got != (Snapshot{}) {
		t.Fatalf("invalid page over nil reader=(%+v,%v)", got, err)
	}
	if got, err := CaptureFrom(nil, data, managed, cells, 4); err != ErrCellReader || got != (Snapshot{}) {
		t.Fatalf("nil reader=(%+v,%v)", got, err)
	}
}

func TestCaptureFromPreservesReadAndIdentityErrors(t *testing.T) {
	data, _ := makeLayout(8)
	managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
	cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
	pageID, cellID := int64(4), int64(22)
	if got, err := CaptureFrom(func(int64) ([]byte, error) { return nil, errReadInjected }, data, managed, cells, pageID); err != errReadInjected || got != (Snapshot{}) {
		t.Fatalf("read error=(%+v,%v)", got, err)
	}
	wrong := encodeState(t, 56, pageID+1, storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 1})
	reads := 0
	if got, err := CaptureFrom(func(id int64) ([]byte, error) {
		reads++
		if id != cellID {
			t.Fatalf("read page %d", id)
		}
		return wrong, nil
	}, data, managed, cells, pageID); err != storagepageownershipcell.ErrCellPageID || got != (Snapshot{}) || reads != 1 {
		t.Fatalf("identity error=(%+v,%v), reads=%d", got, err, reads)
	}
}

func TestCaptureFromRequiresExactAdmittedDataPageWidth(t *testing.T) {
	data, _ := makeLayout(8)
	data.Geometry.BlockCount = 1024
	data.BlocksPerPage = 16
	managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
	cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
	pageID, cellID := int64(4), int64(22)
	state := storagepagelifecycle.State{Phase: storagepagelifecycle.Reserved, Generation: 1}
	reads := 0
	for _, width := range []int{55, 56, 64, 127, 129, 256, 65536, 65537} {
		t.Run(fmt.Sprintf("width-%d", width), func(t *testing.T) {
			page := make([]byte, width)
			if width >= 56 && width <= 65536 {
				page = encodeState(t, int64(width), pageID, state)
			}
			got, err := CaptureFrom(func(id int64) ([]byte, error) {
				reads++
				if id != cellID {
					t.Fatalf("reader page=%d want=%d", id, cellID)
				}
				return page, nil
			}, data, managed, cells, pageID)
			if err != storagepageownershipcell.ErrWidth || got != (Snapshot{}) {
				t.Fatalf("wrong-width capture=(%+v,%v), want zero/ErrWidth", got, err)
			}
		})
	}
	if reads != 8 {
		t.Fatalf("callback reads=%d want=8", reads)
	}
	valid := encodeState(t, 128, pageID, state)
	if got, err := CaptureFrom(func(int64) ([]byte, error) { return valid, nil }, data, managed, cells, pageID); err != nil || got != (Snapshot{CellID: cellID, State: state}) {
		t.Fatalf("exact-width capture=(%+v,%v)", got, err)
	}
	malformed := append([]byte(nil), valid...)
	malformed[0] ^= 1
	wantState, wantErr := storagepageownershipcell.DecodePage(malformed, pageID)
	if wantErr == nil {
		t.Fatal("corrupted ownership frame unexpectedly decoded")
	}
	if got, err := CaptureFrom(func(int64) ([]byte, error) { return malformed, nil }, data, managed, cells, pageID); err != wantErr || got != (Snapshot{}) || wantState != (storagepagelifecycle.State{}) {
		t.Fatalf("correct-width malformed=(%+v,%v), want codec error %v", got, err, wantErr)
	}
}

func TestCaptureFromPreservesReaderAndPlacementPrecedenceWithWidthAdmission(t *testing.T) {
	data, _ := makeLayout(8)
	data.Geometry.BlockCount = 1024
	data.BlocksPerPage = 16
	managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
	cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
	called := 0
	if got, err := CaptureFrom(func(int64) ([]byte, error) { called++; return nil, errReadInjected }, data,
		storagepageownershipplacement.PageRange{First: 20, Count: 4}, cells, 4); err != storagepageownershipplacement.ErrOverlap || got != (Snapshot{}) || called != 0 {
		t.Fatalf("placement over width/read=(%+v,%v), calls=%d", got, err, called)
	}
	if got, err := CaptureFrom(func(int64) ([]byte, error) { called++; return nil, errReadInjected }, data, managed, cells, 4); err != errReadInjected || got != (Snapshot{}) || called != 1 {
		t.Fatalf("reader error=(%+v,%v), calls=%d", got, err, called)
	}
}

func FuzzCaptureFromRequiresLayoutWidth(f *testing.F) {
	layout, _ := makeLayout(8)
	layout.Geometry.BlockCount = 1024
	layout.BlocksPerPage = 16
	const pageID = int64(4)
	validState := storagepagelifecycle.State{Phase: storagepagelifecycle.Reserved, Generation: 2}
	valid, err := storagepageownershipcell.EncodePage(128, pageID, validState)
	if err != nil {
		f.Fatal(err)
	}
	f.Add(uint16(56), valid[:56])
	f.Add(uint16(128), valid)
	f.Add(uint16(129), append(append([]byte(nil), valid...), 0))
	f.Add(uint16(0), []byte{})
	f.Fuzz(func(t *testing.T, widthInput uint16, raw []byte) {
		if len(raw) > 512 {
			t.Skip()
		}
		width := int(widthInput % 513)
		page := make([]byte, width)
		copy(page, raw)
		managed := storagepageownershipplacement.PageRange{First: 2, Count: 4}
		cells := storagepageownershipplacement.PageRange{First: 20, Count: 4}
		got, gotErr := CaptureFrom(func(int64) ([]byte, error) { return page, nil }, layout, managed, cells, pageID)
		var want storagepagelifecycle.State
		var wantErr error
		if width != 128 {
			wantErr = storagepageownershipcell.ErrWidth
		} else {
			want, wantErr = storagepageownershipcell.DecodePage(page, pageID)
		}
		if gotErr != wantErr {
			t.Fatalf("width=%d error=%v want=%v", width, gotErr, wantErr)
		}
		if wantErr != nil {
			if got != (Snapshot{}) {
				t.Fatalf("width=%d refusal returned %+v", width, got)
			}
		} else if got != (Snapshot{CellID: 22, State: want}) {
			t.Fatalf("width=%d capture=%+v want state=%+v", width, got, want)
		}
	})
}

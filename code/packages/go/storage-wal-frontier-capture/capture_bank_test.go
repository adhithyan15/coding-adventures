package storagewalfrontiercapture

import (
	"bytes"
	"reflect"
	"testing"

	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontierbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

func bankLayouts(width, count int64) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	log, data, checkpoint, frontier := testLayouts(width, count)
	frontier.PageCount = 4
	return log, data, checkpoint, frontier
}

func makeBankDevice(frontier storagepagelayout.Layout, frames [4][]byte) *traceDevice {
	device := &traceDevice{
		geometry: frontier.Geometry,
		blocks:   make(map[int64][]byte),
		readErr:  make(map[int64]error),
		short:    make(map[int64]bool),
	}
	width := int(frontier.Geometry.BytesPerBlock)
	pageBytes := int(frontier.BlocksPerPage) * width
	for pageID, frame := range frames {
		page := make([]byte, pageBytes)
		copy(page, frame)
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			start := int(offset) * width
			block := frontier.FirstBlock + int64(pageID)*frontier.BlocksPerPage + offset
			device.blocks[block] = bytes.Clone(page[start : start+width])
		}
	}
	return device
}

func TestValidateBankUsesFourMinimalPages(t *testing.T) {
	for _, width := range []int64{8, 13, 16, 64} {
		log, data, checkpoint, frontier := bankLayouts(width, 256)
		if err := ValidateBank(log, data, checkpoint, frontier); err != nil {
			t.Fatalf("width %d bank layout refused: %v", width, err)
		}
		wantBlocks := int64(1 + (storagewalfrontierrecord.FrameBytes-1)/int(width))
		if frontier.BlocksPerPage != wantBlocks {
			t.Fatalf("width %d blocks/page=%d want %d", width, frontier.BlocksPerPage, wantBlocks)
		}
	}
	log, data, checkpoint, frontier := bankLayouts(8, 56)
	if end := frontier.FirstBlock + frontier.PageCount*frontier.BlocksPerPage; end != 56 {
		t.Fatalf("exact boundary end=%d", end)
	}
	if err := ValidateBank(log, data, checkpoint, frontier); err != nil {
		t.Fatalf("exact boundary refused: %v", err)
	}
	frontier.PageCount = 3
	if err := ValidateBank(log, data, checkpoint, frontier); err != ErrFrontierShape {
		t.Fatalf("three-page bank shape error=%v", err)
	}
}

func TestValidateBankDetectsFourthPageOnlyOverlap(t *testing.T) {
	log, data, checkpoint, frontier := bankLayouts(8, 96)
	data.FirstBlock = frontier.FirstBlock + 3*frontier.BlocksPerPage
	if overlaps(frontier, log) || overlaps(frontier, checkpoint) {
		t.Fatal("witness also overlaps another reservation")
	}
	firstThree := frontier
	firstThree.PageCount = 3
	if overlaps(firstThree, data) {
		t.Fatal("witness overlaps one of first three frontier pages")
	}
	if err := ValidateBank(log, data, checkpoint, frontier); err != ErrFrontierOverlap {
		t.Fatalf("fourth-page-only overlap error=%v", err)
	}
}

func TestCaptureBankReadsFourPagesInOrder(t *testing.T) {
	log, data, checkpoint, frontier := bankLayouts(13, 64)
	old := storagewalfrontierrecord.Record{Epoch: 5, Generation: 4, LastCommitLSN: 12}
	newer := storagewalfrontierrecord.Record{Epoch: 5, Generation: 5, LastCommitLSN: 19}
	frames := [4][]byte{makeFrame(old), makeFrame(old), makeFrame(newer), makeFrame(newer)}
	device := makeBankDevice(frontier, frames)
	got, err := CaptureBank(device, log, data, checkpoint, frontier, 5)
	want := storagewalfrontierbankselection.Selection{Record: newer, Bank: 1, Matching: [4]bool{false, false, true, true}}
	if err != nil || got != want {
		t.Fatalf("bank capture=(%+v,%v), want %+v", got, err, want)
	}
	if !reflect.DeepEqual(device.reads, expectedReadOrder(frontier)) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("reads=%v writes=%d flushes=%d", device.reads, device.writes, device.flushes)
	}
}

func TestCaptureBankPaddingIsNonvote(t *testing.T) {
	log, data, checkpoint, frontier := bankLayouts(13, 64)
	old := storagewalfrontierrecord.Record{Epoch: 5, Generation: 4, LastCommitLSN: 12}
	newer := storagewalfrontierrecord.Record{Epoch: 5, Generation: 5, LastCommitLSN: 19}
	frames := [4][]byte{makeFrame(old), makeFrame(old), makeFrame(newer), makeFrame(newer)}
	device := makeBankDevice(frontier, frames)
	lastBlock := frontier.FirstBlock + 3*frontier.BlocksPerPage + frontier.BlocksPerPage - 1
	device.blocks[lastBlock][len(device.blocks[lastBlock])-1] = 1
	got, err := CaptureBank(device, log, data, checkpoint, frontier, 5)
	want := storagewalfrontierbankselection.Selection{Record: old, Bank: 0, Matching: [4]bool{true, true, false, false}}
	if err != nil || got != want {
		t.Fatalf("padded bank result=(%+v,%v), want %+v", got, err, want)
	}
	if device.writes != 0 || device.flushes != 0 {
		t.Fatalf("capture effects: writes=%d flushes=%d", device.writes, device.flushes)
	}
}

func TestCaptureBankPreservesEveryReadAndWidthRefusal(t *testing.T) {
	log, data, checkpoint, frontier := bankLayouts(13, 64)
	old := storagewalfrontierrecord.Record{Epoch: 5, Generation: 4, LastCommitLSN: 12}
	frames := [4][]byte{makeFrame(old), makeFrame(old), makeFrame(old), makeFrame(old)}
	order := expectedReadOrder(frontier)
	for index, block := range order {
		device := makeBankDevice(frontier, frames)
		device.readErr[block] = errInjectedRead
		got, err := CaptureBank(device, log, data, checkpoint, frontier, 5)
		if got != (storagewalfrontierbankselection.Selection{}) || err != errInjectedRead {
			t.Fatalf("read failure %d=(%+v,%v)", index, got, err)
		}
		if !reflect.DeepEqual(device.reads, order[:index+1]) || device.writes != 0 || device.flushes != 0 {
			t.Fatalf("read failure %d trace=%v effects=%d/%d", index, device.reads, device.writes, device.flushes)
		}

		device = makeBankDevice(frontier, frames)
		device.short[block] = true
		got, err = CaptureBank(device, log, data, checkpoint, frontier, 5)
		if got != (storagewalfrontierbankselection.Selection{}) || err != storagepageio.ErrBlockWidthMismatch {
			t.Fatalf("short read %d=(%+v,%v)", index, got, err)
		}
		if !reflect.DeepEqual(device.reads, order[:index+1]) || device.writes != 0 || device.flushes != 0 {
			t.Fatalf("short read %d trace=%v effects=%d/%d", index, device.reads, device.writes, device.flushes)
		}
	}
}

func TestCaptureBankEpochAndNoBankRefusals(t *testing.T) {
	log, data, checkpoint, frontier := bankLayouts(8, 64)
	invalid := frontier
	invalid.PageCount = 3
	device := makeBankDevice(frontier, [4][]byte{})
	if got, err := CaptureBank(device, log, data, checkpoint, invalid, 0); got != (storagewalfrontierbankselection.Selection{}) || err != storagewalfrontierbankselection.ErrEpoch || len(device.reads) != 0 {
		t.Fatalf("epoch precedence=(%+v,%v), reads=%v", got, err, device.reads)
	}
	if got, err := CaptureBank(device, log, data, checkpoint, invalid, 5); got != (storagewalfrontierbankselection.Selection{}) || err != ErrFrontierShape || len(device.reads) != 0 {
		t.Fatalf("layout refusal=(%+v,%v), reads=%v", got, err, device.reads)
	}
	old := storagewalfrontierrecord.Record{Epoch: 5, Generation: 4, LastCommitLSN: 12}
	newer := storagewalfrontierrecord.Record{Epoch: 5, Generation: 5, LastCommitLSN: 19}
	foreign := storagewalfrontierrecord.Record{Epoch: 6, Generation: 2, LastCommitLSN: 4}
	device = makeBankDevice(frontier, [4][]byte{makeFrame(old), makeFrame(old), makeFrame(foreign), makeFrame(old)})
	if got, err := CaptureBank(device, log, data, checkpoint, frontier, 5); got != (storagewalfrontierbankselection.Selection{}) || err != storagewalfrontierbankselection.ErrEpochMismatch {
		t.Fatalf("foreign frame epoch=(%+v,%v)", got, err)
	}
	device = makeBankDevice(frontier, [4][]byte{makeFrame(old), nil, makeFrame(newer), nil})
	if got, err := CaptureBank(device, log, data, checkpoint, frontier, 5); got != (storagewalfrontierbankselection.Selection{}) || err != storagewalfrontierbankselection.ErrNoBank {
		t.Fatalf("incomplete banks=(%+v,%v)", got, err)
	}
}

func FuzzCaptureBankPages(f *testing.F) {
	old := storagewalfrontierrecord.Record{Epoch: 5, Generation: 4, LastCommitLSN: 12}
	newer := storagewalfrontierrecord.Record{Epoch: 5, Generation: 5, LastCommitLSN: 19}
	f.Add(uint64(5), makeFrame(old), makeFrame(old), makeFrame(newer), makeFrame(newer))
	f.Add(uint64(5), makeFrame(old), []byte("torn"), makeFrame(old), makeFrame(old))
	f.Add(uint64(5), []byte{}, []byte{}, []byte{}, []byte{})
	f.Fuzz(func(t *testing.T, epoch uint64, a, b, c, d []byte) {
		inputs := [4][]byte{a, b, c, d}
		for _, frame := range inputs {
			if len(frame) > 128 {
				t.Skip()
			}
		}
		before := cloneFourFrames(inputs)
		log, data, checkpoint, frontier := bankLayouts(13, 64)
		device := makeBankDevice(frontier, inputs)
		var candidates [4][]byte
		pageBytes := int(frontier.BlocksPerPage * frontier.Geometry.BytesPerBlock)
		for i, frame := range inputs {
			page := make([]byte, pageBytes)
			copy(page, frame)
			if !hasNonzeroPadding(page[storagewalfrontierrecord.FrameBytes:]) {
				candidates[i] = bytes.Clone(page[:storagewalfrontierrecord.FrameBytes])
			}
		}
		want, wantErr := storagewalfrontierbankselection.Select(epoch, candidates)
		got, err := CaptureBank(device, log, data, checkpoint, frontier, epoch)
		if got != want || err != wantErr {
			t.Fatalf("capture=(%+v,%v), bank model=(%+v,%v)", got, err, want, wantErr)
		}
		if device.writes != 0 || device.flushes != 0 {
			t.Fatalf("capture effects=%d/%d", device.writes, device.flushes)
		}
		for i := range inputs {
			if !bytes.Equal(inputs[i], before[i]) {
				t.Fatalf("input page %d changed", i)
			}
		}
	})
}

func cloneFourFrames(source [4][]byte) [4][]byte {
	var result [4][]byte
	for i := range source {
		result[i] = bytes.Clone(source[i])
	}
	return result
}

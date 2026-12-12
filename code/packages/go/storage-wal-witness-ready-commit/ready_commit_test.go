package storagewalwitnessreadycommit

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
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
	storagewalwitnesspublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-publication"
)

var errInjected = errors.New("injected device refusal")

type testDevice struct {
	geometry         blockdevicecontract.Geometry
	durable          map[int64][]byte
	volatile         map[int64][]byte
	reads            int
	writes           int
	flushes          int
	failRead         int
	failWrite        int
	failFlush        int
	writeAfterEffect bool
	flushAfterEffect bool
	readErr          error
	events           []string
}

func newTestDevice() *testDevice {
	return &testDevice{
		geometry: blockdevicecontract.Geometry{BlockCount: 128, BytesPerBlock: 8},
		durable:  make(map[int64][]byte), volatile: make(map[int64][]byte),
	}
}

func (d *testDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }

func (d *testDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads++
	d.events = append(d.events, fmt.Sprintf("r:%d", block))
	if d.failRead != 0 && d.reads == d.failRead {
		if d.readErr != nil {
			return nil, d.readErr
		}
		return nil, errInjected
	}
	if data, ok := d.volatile[block]; ok {
		return bytes.Clone(data), nil
	}
	if data, ok := d.durable[block]; ok {
		return bytes.Clone(data), nil
	}
	return make([]byte, int(d.geometry.BytesPerBlock)), nil
}

func (d *testDevice) WriteBlock(block int64, data []byte) error {
	d.writes++
	d.events = append(d.events, fmt.Sprintf("w:%d", block))
	refuse := d.failWrite != 0 && d.writes == d.failWrite
	if !refuse || d.writeAfterEffect {
		d.volatile[block] = bytes.Clone(data)
	}
	if refuse {
		return errInjected
	}
	return nil
}

func (d *testDevice) Flush() error {
	d.flushes++
	d.events = append(d.events, "f")
	refuse := d.failFlush != 0 && d.flushes == d.failFlush
	if !refuse || d.flushAfterEffect {
		for block, data := range d.volatile {
			d.durable[block] = bytes.Clone(data)
		}
		d.volatile = make(map[int64][]byte)
	}
	if refuse {
		return errInjected
	}
	return nil
}

func (d *testDevice) restart() *testDevice {
	next := newTestDevice()
	for block, data := range d.durable {
		next.durable[block] = bytes.Clone(data)
	}
	return next
}

func testLayouts(geometry blockdevicecontract.Geometry) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	return storagepagelayout.Layout{Geometry: geometry, FirstBlock: 2, PageCount: 7, BlocksPerPage: 7},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 64, PageCount: 8, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 80, PageCount: 2, BlocksPerPage: 5}
}

func seedCheckpoints(t *testing.T, d *testDevice, phase storagewalcheckpointrecord.Phase, epoch uint64) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	t.Helper()
	log, data, checkpoint := testLayouts(d.geometry)
	prior, err := storagewalcheckpointrecord.Encode(storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1, PreviousLSN: 0})
	if err != nil {
		t.Fatal(err)
	}
	current, err := storagewalcheckpointrecord.Encode(storagewalcheckpointrecord.Record{Phase: phase, Epoch: epoch, PreviousLSN: 0})
	if err != nil {
		t.Fatal(err)
	}
	for ordinal, frame := range [][]byte{prior, current} {
		for offset := 0; offset < len(frame); offset += 8 {
			block := checkpoint.FirstBlock + int64(ordinal*5+offset/8)
			d.durable[block] = bytes.Clone(frame[offset : offset+8])
		}
	}
	return log, data, checkpoint
}

func seedBackendCheckpoints(t *testing.T, device blockdevicecontract.Device, phase storagewalcheckpointrecord.Phase, epoch uint64) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	t.Helper()
	log, data, checkpoint := testLayouts(device.Geometry())
	blockWidth := int(device.Geometry().BytesPerBlock)
	for ordinal, record := range []storagewalcheckpointrecord.Record{
		{Phase: storagewalcheckpointrecord.Ready, Epoch: 1},
		{Phase: phase, Epoch: epoch},
	} {
		frame, err := storagewalcheckpointrecord.Encode(record)
		if err != nil {
			t.Fatal(err)
		}
		for offset := 0; offset < len(frame); offset += blockWidth {
			if err := device.WriteBlock(checkpoint.FirstBlock+int64(ordinal*5+offset/blockWidth), frame[offset:offset+blockWidth]); err != nil {
				t.Fatal(err)
			}
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	return log, data, checkpoint
}

type cutHDD struct {
	*hddsparseblockdevice.Device
	cutAt   int
	flushes int
	cut     hddwritebackcache.BarrierCut
}

func (d *cutHDD) Flush() error {
	d.flushes++
	if d.flushes == d.cutAt {
		receipt, err := d.Device.FlushWithCut(d.cut)
		if err != nil {
			return err
		}
		if !receipt.Acknowledged {
			return errInjected
		}
		return nil
	}
	return d.Device.Flush()
}

func testImages() []storagewalpreparecommit.PageImage {
	return []storagewalpreparecommit.PageImage{
		{PageID: 2, Image: []byte{0x21, 0, 0xff, 4, 5, 6, 7, 8}},
		{PageID: 5, Image: []byte{0x51, 0x52, 0x53, 0, 0, 0xfe, 0xff, 0x59}},
	}
}

func TestInvalidEpochRefusesBeforeAnyRead(t *testing.T) {
	d := newTestDevice()
	log, data, checkpoint := testLayouts(d.geometry)
	d.failRead, d.readErr = 1, errInjected
	for _, epoch := range []uint64{0, maxPortableEpoch + 1} {
		got, err := Commit(d, log, data, checkpoint, epoch, 7, testImages())
		if !errors.Is(err, storagewalreadycommit.ErrInvalidEpoch) || !reflect.DeepEqual(got, Result{}) {
			t.Fatalf("epoch %d result=%+v err=%v", epoch, got, err)
		}
	}
	if d.reads != 0 || d.writes != 0 || d.flushes != 0 {
		t.Fatalf("effects=%d/%d/%d", d.reads, d.writes, d.flushes)
	}
}

func TestResettingPrecedesMismatchedEpoch(t *testing.T) {
	d := newTestDevice()
	log, data, checkpoint := seedCheckpoints(t, d, storagewalcheckpointrecord.Resetting, 23)
	got, err := Commit(d, log, data, checkpoint, 22, 9, testImages())
	if !errors.Is(err, storagewalreadycommit.ErrCheckpointResetting) || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("result=%+v err=%v", got, err)
	}
	if d.writes != 0 || d.flushes != 0 {
		t.Fatalf("writes/flushes=%d/%d", d.writes, d.flushes)
	}
}

func TestCheckpointErrorsAndEpochMismatchHaveZeroResult(t *testing.T) {
	for _, tc := range []struct {
		name              string
		phase             storagewalcheckpointrecord.Phase
		stored, requested uint64
		failRead          int
		want              error
	}{
		{"capture", storagewalcheckpointrecord.Ready, 23, 23, 1, errInjected},
		{"epoch", storagewalcheckpointrecord.Ready, 23, 22, 0, storagewalreadycommit.ErrCheckpointEpoch},
	} {
		t.Run(tc.name, func(t *testing.T) {
			d := newTestDevice()
			log, data, checkpoint := seedCheckpoints(t, d, tc.phase, tc.stored)
			d.failRead = tc.failRead
			got, err := Commit(d, log, data, checkpoint, tc.requested, 9, testImages())
			if !errors.Is(err, tc.want) || !reflect.DeepEqual(got, Result{}) {
				t.Fatalf("result=%+v err=%v", got, err)
			}
			if d.writes != 0 || d.flushes != 0 {
				t.Fatalf("writes/flushes=%d/%d", d.writes, d.flushes)
			}
		})
	}
}

func TestWitnessAckGatesEveryDataWrite(t *testing.T) {
	for ordinal := 1; ordinal <= 35; ordinal++ {
		for _, afterEffect := range []bool{false, true} {
			t.Run(fmt.Sprintf("%d-after-%t", ordinal, afterEffect), func(t *testing.T) {
				d := newTestDevice()
				log, data, checkpoint := seedCheckpoints(t, d, storagewalcheckpointrecord.Ready, 23)
				d.failWrite, d.writeAfterEffect = ordinal, afterEffect
				got, err := Commit(d, log, data, checkpoint, 23, 71, testImages())
				if !errors.Is(err, errInjected) {
					t.Fatalf("err=%v", err)
				}
				if got.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 23}) || got.Data != (storagewalredoapply.Receipt{}) {
					t.Fatalf("result=%+v", got)
				}
				if got.Publication.AcknowledgedSlots != (ordinal-1)/7 || got.Publication.LastAppend.WrittenBlocks != int64((ordinal-1)%7) || got.Publication.LastAppend.Acknowledged {
					t.Fatalf("publication receipt=%+v", got.Publication)
				}
				if d.writes != ordinal || d.flushes != (ordinal-1)/7 {
					t.Fatalf("writes/flushes=%d/%d", d.writes, d.flushes)
				}
				for _, event := range d.events {
					if event == "w:66" || event == "w:69" {
						t.Fatalf("data write before witness ack: %v", d.events)
					}
				}
			})
		}
	}
}

func TestPublicationPreflightFailureKeepsCheckpointWithoutEffects(t *testing.T) {
	d := newTestDevice()
	log, data, checkpoint := seedCheckpoints(t, d, storagewalcheckpointrecord.Ready, 23)
	images := []storagewalpreparecommit.PageImage{{PageID: -1, Image: bytes.Repeat([]byte{0x44}, 8)}}
	got, err := Commit(d, log, data, checkpoint, 23, 71, images)
	if !errors.Is(err, storagepagelayout.ErrInvalidPage) {
		t.Fatalf("error=%v", err)
	}
	if got.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 23}) || !reflect.DeepEqual(got.Publication, storagewalwitnesspublication.Result{}) || got.Data != (storagewalredoapply.Receipt{}) {
		t.Fatalf("preflight result=%+v", got)
	}
	if d.writes != 0 || d.flushes != 0 {
		t.Fatalf("preflight wrote/flushed=%d/%d", d.writes, d.flushes)
	}
}

func TestWitnessAckGatesDataAcrossEveryLogBarrier(t *testing.T) {
	for ordinal := 1; ordinal <= 5; ordinal++ {
		for _, afterEffect := range []bool{false, true} {
			t.Run(fmt.Sprintf("flush-%d-after-%t", ordinal, afterEffect), func(t *testing.T) {
				d := newTestDevice()
				log, data, checkpoint := seedCheckpoints(t, d, storagewalcheckpointrecord.Ready, 23)
				d.failFlush, d.flushAfterEffect = ordinal, afterEffect
				got, err := Commit(d, log, data, checkpoint, 23, 71, testImages())
				if !errors.Is(err, errInjected) || got.Publication.AcknowledgedSlots != ordinal-1 || got.Data != (storagewalredoapply.Receipt{}) {
					t.Fatalf("result=%+v err=%v", got, err)
				}
				if d.writes != ordinal*7 || d.flushes != ordinal {
					t.Fatalf("writes/flushes=%d/%d", d.writes, d.flushes)
				}
				if ordinal == 5 {
					restarted := d.restart()
					firstWitnessBlock := int64(2 + 4*7)
					block, present := restarted.durable[firstWitnessBlock]
					witnessVisible := present && len(block) >= 8 && string(block[4:8]) == "DBRF"
					if witnessVisible != afterEffect {
						t.Fatalf("final witness durable=%t after-effect=%t", witnessVisible, afterEffect)
					}
				}
			})
		}
	}
}

func TestDataFailureRetainsAcknowledgedPublicationReceipt(t *testing.T) {
	for ordinal := 36; ordinal <= 37; ordinal++ {
		for _, afterEffect := range []bool{false, true} {
			t.Run(fmt.Sprintf("write-%d-after-%t", ordinal, afterEffect), func(t *testing.T) {
				d := newTestDevice()
				log, data, checkpoint := seedCheckpoints(t, d, storagewalcheckpointrecord.Ready, 23)
				d.failWrite, d.writeAfterEffect = ordinal, afterEffect
				got, err := Commit(d, log, data, checkpoint, 23, 71, testImages())
				if !errors.Is(err, errInjected) || got.Publication.AcknowledgedSlots != 5 || len(got.Publication.Published.Records) != 4 {
					t.Fatalf("receipt=%+v err=%v", got, err)
				}
				if !got.Data.Interrupted || got.Data.AcknowledgedWrites != ordinal-36 || got.Data.WrittenBlocks != 0 {
					t.Fatalf("data=%+v", got.Data)
				}
				if d.writes != ordinal || d.flushes != 5+ordinal-36 {
					t.Fatalf("writes/flushes=%d/%d", d.writes, d.flushes)
				}
				restarted := d.restart()
				for index, image := range testImages() {
					block := int64(64 + image.PageID)
					wantDurable := index < ordinal-36
					if wantDurable != bytes.Equal(restarted.durable[block], image.Image) {
						t.Fatalf("data block %d durable=%v expected=%t", block, restarted.durable[block], wantDurable)
					}
				}
			})
		}
	}
	for ordinal := 6; ordinal <= 7; ordinal++ {
		for _, afterEffect := range []bool{false, true} {
			t.Run(fmt.Sprintf("flush-%d-after-%t", ordinal, afterEffect), func(t *testing.T) {
				d := newTestDevice()
				log, data, checkpoint := seedCheckpoints(t, d, storagewalcheckpointrecord.Ready, 23)
				d.failFlush, d.flushAfterEffect = ordinal, afterEffect
				got, err := Commit(d, log, data, checkpoint, 23, 71, testImages())
				if !errors.Is(err, errInjected) || got.Publication.AcknowledgedSlots != 5 || len(got.Publication.Published.Records) != 4 {
					t.Fatalf("receipt=%+v err=%v", got, err)
				}
				if !got.Data.Interrupted || got.Data.AcknowledgedWrites != ordinal-6 {
					t.Fatalf("data=%+v", got.Data)
				}
				if d.writes != 35+ordinal-5 || d.flushes != ordinal {
					t.Fatalf("writes/flushes=%d/%d", d.writes, d.flushes)
				}
				restarted := d.restart()
				for index, image := range testImages() {
					block := int64(64 + image.PageID)
					wantDurable := index < ordinal-6 || index == ordinal-6 && afterEffect
					if wantDurable != bytes.Equal(restarted.durable[block], image.Image) {
						t.Fatalf("data block %d durable=%v expected=%t", block, restarted.durable[block], wantDurable)
					}
				}
			})
		}
	}
}

func TestSuccessfulWitnessPublicationPrecedesDataAndReturnsBothReceipts(t *testing.T) {
	d := newTestDevice()
	log, data, checkpoint := seedCheckpoints(t, d, storagewalcheckpointrecord.Ready, 23)
	images := testImages()
	original := [][]byte{bytes.Clone(images[0].Image), bytes.Clone(images[1].Image)}
	got, err := Commit(d, log, data, checkpoint, 23, 71, images)
	if err != nil {
		t.Fatal(err)
	}
	if got.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 23}) || got.Publication.AcknowledgedSlots != 5 || len(got.Publication.Published.Records) != 4 || got.Data.AcknowledgedWrites != 2 {
		t.Fatalf("result=%+v", got)
	}
	if d.writes != 37 || d.flushes != 7 {
		t.Fatalf("writes/flushes=%d/%d", d.writes, d.flushes)
	}
	lastWitnessFlush, firstDataWrite, seenFlushes := -1, -1, 0
	for index, event := range d.events {
		if event == "f" {
			seenFlushes++
			if seenFlushes == 5 {
				lastWitnessFlush = index
			}
		}
		if event == "w:66" && firstDataWrite < 0 {
			firstDataWrite = index
		}
	}
	if lastWitnessFlush < 0 || firstDataWrite <= lastWitnessFlush {
		t.Fatalf("witness/data order: %v", d.events)
	}
	for _, item := range images {
		if !bytes.Equal(d.durable[64+item.PageID], item.Image) {
			t.Fatalf("page %d not durable", item.PageID)
		}
	}
	for index := range images {
		for byteIndex := range images[index].Image {
			images[index].Image[byteIndex] ^= 0xff
		}
	}
	matched := 0
	for _, record := range got.Publication.Published.Records {
		if record.Kind != storagewalrecord.WritePageImage {
			continue
		}
		var expected []byte
		switch record.PageID {
		case 2:
			expected = original[0]
		case 5:
			expected = original[1]
		default:
			t.Fatalf("unexpected published page %d", record.PageID)
		}
		if !bytes.Equal(record.Image, expected) {
			t.Fatalf("publication record %d aliases caller image", record.PageID)
		}
		matched++
	}
	if matched != len(original) {
		t.Fatalf("matched %d published data records", matched)
	}
}

func TestEmptyTransactionPublishesWitnessWithoutDataEffects(t *testing.T) {
	d := newTestDevice()
	log, data, checkpoint := seedCheckpoints(t, d, storagewalcheckpointrecord.Ready, 23)
	got, err := Commit(d, log, data, checkpoint, 23, 72, nil)
	if err != nil {
		t.Fatal(err)
	}
	if got.Publication.AcknowledgedSlots != 3 || len(got.Publication.Published.Records) != 2 || got.Data != (storagewalredoapply.Receipt{}) {
		t.Fatalf("result=%+v", got)
	}
	if d.writes != 21 || d.flushes != 3 {
		t.Fatalf("writes/flushes=%d/%d", d.writes, d.flushes)
	}
}

func TestRealMemoryAndSparseHDDApplyOnlyAfterWitness(t *testing.T) {
	newDevices := []struct {
		name string
		new  func() blockdevicecontract.Device
	}{
		{name: "memory", new: func() blockdevicecontract.Device {
			device, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 128, BytesPerBlock: 8})
			if err != nil {
				t.Fatal(err)
			}
			return device
		}},
		{name: "sparse-hdd", new: func() blockdevicecontract.Device {
			device, err := hddsparseblockdevice.New(hddgeometry.Geometry{Cylinders: 16, Surfaces: 2, SectorsPerTrack: 16})
			if err != nil {
				t.Fatal(err)
			}
			return device
		}},
	}
	for _, tc := range newDevices {
		t.Run(tc.name, func(t *testing.T) {
			device := tc.new()
			log, data, checkpoint := seedBackendCheckpoints(t, device, storagewalcheckpointrecord.Ready, 23)
			got, err := Commit(device, log, data, checkpoint, 23, 71, testImages())
			if err != nil {
				t.Fatal(err)
			}
			if got.Publication.AcknowledgedSlots != 5 || got.Data.AcknowledgedWrites != 2 {
				t.Fatalf("result=%+v", got)
			}
			for _, image := range testImages() {
				observed, err := device.ReadBlock(data.FirstBlock + image.PageID)
				if err != nil || !bytes.Equal(observed, image.Image) {
					t.Fatalf("data page %d = %x, err=%v", image.PageID, observed, err)
				}
			}
		})
	}
}

func TestRealSparseHDDFinalWitnessLostAckLeavesDataUnchanged(t *testing.T) {
	base, err := hddsparseblockdevice.New(hddgeometry.Geometry{Cylinders: 16, Surfaces: 2, SectorsPerTrack: 16})
	if err != nil {
		t.Fatal(err)
	}
	log, data, checkpoint := seedBackendCheckpoints(t, base, storagewalcheckpointrecord.Ready, 23)
	device := &cutHDD{
		Device: base,
		cutAt:  5,
		cut: hddwritebackcache.BarrierCut{
			Kind:        hddwritebackcache.AtSector,
			SectorIndex: 6,
			MediaCut:    hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.AfterMediaWriteBeforeResponse},
		},
	}
	got, err := Commit(device, log, data, checkpoint, 23, 71, testImages())
	if !errors.Is(err, errInjected) || got.Publication.AcknowledgedSlots != 4 || got.Data != (storagewalredoapply.Receipt{}) {
		t.Fatalf("result=%+v err=%v", got, err)
	}
	restarted, err := base.Restart()
	if err != nil {
		t.Fatal(err)
	}
	witness, err := restarted.ReadBlock(30)
	if err != nil || string(witness[4:8]) != "DBRF" {
		t.Fatalf("final witness block=%x err=%v", witness, err)
	}
	for _, image := range testImages() {
		observed, err := restarted.ReadBlock(data.FirstBlock + image.PageID)
		if err != nil || !bytes.Equal(observed, make([]byte, 8)) {
			t.Fatalf("data changed before witness acknowledgement at page %d: %x err=%v", image.PageID, observed, err)
		}
	}
}

func FuzzCommitEpochAndImages(f *testing.F) {
	f.Add(uint64(23), uint64(71), uint8(2), []byte{1, 2, 3, 4, 5, 6, 7, 8})
	f.Add(uint64(0), uint64(1), uint8(0), []byte{})
	f.Add(maxPortableEpoch+1, uint64(1), uint8(255), []byte{0})
	f.Add(uint64(22), uint64(8), uint8(7), []byte{9, 8, 7})
	f.Fuzz(func(t *testing.T, epoch, txID uint64, page uint8, image []byte) {
		if len(image) > 64 {
			t.Skip()
		}
		d := newTestDevice()
		log, data, checkpoint := seedCheckpoints(t, d, storagewalcheckpointrecord.Ready, 23)
		var images []storagewalpreparecommit.PageImage
		payload := make([]byte, 8)
		copy(payload, image)
		if len(image)&1 != 0 {
			images = []storagewalpreparecommit.PageImage{{PageID: int64(page % 8), Image: bytes.Clone(payload)}}
		}
		inputCopy := bytes.Clone(payload)
		boundedTxID := txID%255 + 1
		result, err := Commit(d, log, data, checkpoint, epoch, boundedTxID, images)
		if epoch == 0 || epoch > maxPortableEpoch {
			if !errors.Is(err, storagewalreadycommit.ErrInvalidEpoch) || !reflect.DeepEqual(result, Result{}) || d.reads != 0 {
				t.Fatalf("invalid epoch result=%+v err=%v reads=%d", result, err, d.reads)
			}
			return
		}
		if epoch != 23 {
			if !errors.Is(err, storagewalreadycommit.ErrCheckpointEpoch) || !reflect.DeepEqual(result, Result{}) || d.writes != 0 || d.flushes != 0 {
				t.Fatalf("mismatch result=%+v err=%v", result, err)
			}
			return
		}
		if err != nil {
			t.Fatalf("bounded valid transaction refused: %v", err)
		}
		writeCount := 0
		if len(images) != 0 {
			writeCount = 1
			if !bytes.Equal(d.durable[64+images[0].PageID], inputCopy) {
				t.Fatal("fuzzed image was not durably applied")
			}
		}
		if result.Checkpoint.Epoch != 23 || result.Publication.AcknowledgedSlots != 3+writeCount || result.Data.AcknowledgedWrites != writeCount {
			t.Fatalf("success receipt=%+v expected writes=%d", result, writeCount)
		}
	})
}

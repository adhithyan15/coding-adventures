package storagewalwitnesscheckpointadvance

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalwitnesspage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page"
)

func witnessedLayouts() (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	geometry := blockdevicecontract.Geometry{BlockCount: 128, BytesPerBlock: 8}
	return storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 5, BlocksPerPage: 7},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 40, PageCount: 1, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 48, PageCount: 2, BlocksPerPage: 5}
}

func witnessLogPages(t testing.TB, payload []byte, withWitness bool) [][]byte {
	t.Helper()
	width := int64(56)
	begin := storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 11}
	write := storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 11, PageID: 0, Image: bytes.Clone(payload)}
	commit := storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 11}
	first, err := storagewalpageslot.EncodePage(width, begin)
	if err != nil {
		t.Fatal(err)
	}
	second, err := storagewalpageslot.EncodePage(width, write)
	if err != nil {
		t.Fatal(err)
	}
	third, err := storagewalpageslot.EncodePage(width, commit)
	if err != nil {
		t.Fatal(err)
	}
	third[4+12] ^= 0x20
	pages := [][]byte{first, second, third}
	if withWitness {
		frame, err := storagewalwitnesspage.EncodePage(width, storagewalcommitwitness.Witness{LSN: 4, TxID: 11, CommitLSN: 3})
		if err != nil {
			t.Fatal(err)
		}
		pages = append(pages, frame)
	}
	return pages
}

func seedWitnessedDevice(t *testing.T, device blockdevicecontract.Device, log, checkpoint storagepagelayout.Layout, pages [][]byte, cp storagewalcheckpointrecord.Record) {
	t.Helper()
	pager, err := storagepageio.Open(device, log)
	if err != nil {
		t.Fatal(err)
	}
	pageBytes := int(log.BlocksPerPage * log.Geometry.BytesPerBlock)
	for index := int64(0); index < log.PageCount; index++ {
		page := make([]byte, pageBytes)
		if int(index) < len(pages) {
			copy(page, pages[index])
		}
		if _, err := pager.WritePage(index, page); err != nil {
			t.Fatal(err)
		}
	}
	pager, err = storagepageio.Open(device, checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storagewalcheckpointslot.Stage(cp)
	if err != nil {
		t.Fatal(err)
	}
	for index := int64(0); index < checkpoint.PageCount; index++ {
		page := make([]byte, checkpoint.BlocksPerPage*checkpoint.Geometry.BytesPerBlock)
		if index == 0 {
			copy(page, frame)
			page[storagewalcheckpointslot.GuardOffset] = 0
		}
		if _, err := pager.WritePage(index, page); err != nil {
			t.Fatal(err)
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
}

func TestWitnessedDamagedCommitAdvancesOnlyAfterAdmission(t *testing.T) {
	log, data, checkpoint := witnessedLayouts()
	payload := []byte{91, 82, 73, 64, 55, 46, 37, 28}
	device, err := memoryblockdevice.New(log.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	ready := cpRecord(storagewalcheckpointrecord.Ready, 8, 2)
	seedWitnessedDevice(t, device, log, checkpoint, witnessLogPages(t, payload, true), ready)
	trace := &tracedDevice{inner: device}

	report, err := Advance(trace, log, data, checkpoint, 9)
	wantReady := cpRecord(storagewalcheckpointrecord.Ready, 9, 4)
	if err != nil || report.Observed != ready || report.Replay.LastLSN != 4 || report.Replay.Replay.AcknowledgedWrites != 1 ||
		!reflect.DeepEqual(report.Reconstructed, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 11}) ||
		!report.Resetting.Confirmed || !report.Clear.Acknowledged || !report.Ready.Confirmed {
		t.Fatalf("witnessed advance=(%+v,%v)", report, err)
	}
	gotData, err := device.ReadBlock(data.FirstBlock)
	if err != nil || !bytes.Equal(gotData, payload) {
		t.Fatalf("admitted witnessed image=%v err=%v", gotData, err)
	}
	captured, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil || captured.Selection.Record != wantReady {
		t.Fatalf("successor checkpoint=(%+v,%v)", captured.Selection, err)
	}
	resetGuardBlock := checkpoint.FirstBlock + checkpoint.BlocksPerPage + storagewalcheckpointslot.GuardOffset/log.Geometry.BytesPerBlock
	resetGuardWrite, firstClearWrite := -1, -1
	for index, block := range trace.writes {
		if block == resetGuardBlock && resetGuardWrite < 0 {
			resetGuardWrite = index
		}
		if block == log.FirstBlock && firstClearWrite < 0 {
			firstClearWrite = index
		}
	}
	if resetGuardWrite < 0 || firstClearWrite <= resetGuardWrite {
		t.Fatalf("WAL clear did not follow durable Resetting publication: writes=%v guard=%d clear=%d", trace.writes, resetGuardWrite, firstClearWrite)
	}
	for _, page := range readLayoutPages(t, device, log) {
		if !bytes.Equal(page, make([]byte, len(page))) {
			t.Fatal("old physical WAL was not cleared")
		}
	}
	newRecord := storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 99}
	appendReceipt, err := storagewalappend.Append(device, log, newRecord)
	if err != nil || !appendReceipt.Acknowledged || appendReceipt.Page != 0 {
		t.Fatalf("new epoch did not start at rank one: receipt=%+v err=%v", appendReceipt, err)
	}
}

func TestUnwitnessedDamagedCommitCannotAuthorizeClear(t *testing.T) {
	log, data, checkpoint := witnessedLayouts()
	device, err := memoryblockdevice.New(log.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	ready := cpRecord(storagewalcheckpointrecord.Ready, 3, 1)
	pages := witnessLogPages(t, []byte{1, 3, 5, 7, 9, 11, 13, 15}, false)
	seedWitnessedDevice(t, device, log, checkpoint, pages, ready)
	beforeLog := readLayoutPages(t, device, log)
	beforeCheckpoint := readLayoutPages(t, device, checkpoint)
	report, err := Advance(device, log, data, checkpoint, 4)
	var damaged *storagewalappend.DamagedTailError
	if !errors.As(err, &damaged) || report.Observed != ready || !reflect.DeepEqual(report.Resetting, storagewalcheckpointpublication.Receipt{}) ||
		!reflect.DeepEqual(readLayoutPages(t, device, log), beforeLog) || !reflect.DeepEqual(readLayoutPages(t, device, checkpoint), beforeCheckpoint) {
		t.Fatalf("unwitnessed tail advanced or changed storage=(%+v,%v)", report, err)
	}
}

func readLayoutPages(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout) [][]byte {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	pages := make([][]byte, layout.PageCount)
	for index := range pages {
		pages[index], err = pager.ReadPage(int64(index))
		if err != nil {
			t.Fatal(err)
		}
	}
	return pages
}

func flattenWitnessPages(pages [][]byte) []byte {
	var raw []byte
	for _, page := range pages {
		raw = append(raw, page...)
	}
	return raw
}

func FuzzAdvanceWitnessedCapturedPages(f *testing.F) {
	seedPayload := []byte{11, 22, 33, 44, 55, 66, 77, 88}
	good := witnessLogPages(f, seedPayload, true)
	f.Add(flattenWitnessPages(good))
	withoutWitness := witnessLogPages(f, seedPayload, false)
	f.Add(flattenWitnessPages(withoutWitness))
	f.Add(bytes.Repeat([]byte{0}, 56*5))
	f.Fuzz(func(t *testing.T, raw []byte) {
		const width = 56
		if len(raw) > width*5 {
			t.Skip()
		}
		log, data, checkpoint := witnessedLayouts()
		device, err := memoryblockdevice.New(log.Geometry)
		if err != nil {
			t.Fatal(err)
		}
		ready := cpRecord(storagewalcheckpointrecord.Ready, 1, 0)
		pages := make([][]byte, log.PageCount)
		for index := range pages {
			pages[index] = make([]byte, width)
			start := index * width
			if start < len(raw) {
				copy(pages[index], raw[start:min(start+width, len(raw))])
			}
		}
		seedWitnessedDevice(t, device, log, checkpoint, pages, ready)
		result, err := Advance(device, log, data, checkpoint, 2)
		if result.Observed != ready {
			t.Fatalf("lost selected checkpoint: %+v", result)
		}
		if err != nil {
			if result.Ready.Confirmed {
				t.Fatalf("refusal returned Ready confirmation: %+v (%v)", result, err)
			}
			return
		}
		if result.Ready.Confirmed {
			if !result.Resetting.Confirmed || !result.Clear.Acknowledged || result.Replay.LastLSN > uint64(log.PageCount) {
				t.Fatalf("inconsistent completed transition: %+v", result)
			}
			for _, page := range readLayoutPages(t, device, log) {
				if !bytes.Equal(page, make([]byte, len(page))) {
					t.Fatal("successful advance retained old WAL bytes")
				}
			}
		}
	})
}

package storagewalwitnesspublication

import (
	"bytes"
	"errors"
	"fmt"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
	storagewalwitnessentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-entry"
	storagewalwitnesspage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page"
	storagewalwitnessprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-prepare"
	storagewalwitnessscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-scan"
)

var (
	publicationGeometry = blockdevicecontract.Geometry{BlockCount: 128, BytesPerBlock: 8}
	publicationLog      = storagepagelayout.Layout{Geometry: publicationGeometry, FirstBlock: 2, PageCount: 7, BlocksPerPage: 7}
	publicationData     = storagepagelayout.Layout{Geometry: publicationGeometry, FirstBlock: 64, PageCount: 8, BlocksPerPage: 1}
)

type testDevice struct {
	geometry             blockdevicecontract.Geometry
	durable              map[int64][]byte
	volatile             map[int64][]byte
	reads                []int64
	writes               []int64
	writeCalls           int
	flushes              int
	failReadAt           int
	failWriteAt          int
	failWriteAfterEffect bool
	failFlushAt          int
	flushDurableOnError  bool
	readFailure          error
	writeFailure         error
	flushFailure         error
}

func newTestDevice() *testDevice {
	return &testDevice{
		geometry:     publicationGeometry,
		durable:      make(map[int64][]byte),
		volatile:     make(map[int64][]byte),
		failReadAt:   -1,
		failWriteAt:  -1,
		failFlushAt:  -1,
		readFailure:  errors.New("scripted read failure"),
		writeFailure: errors.New("scripted write failure"),
		flushFailure: errors.New("scripted flush failure"),
	}
}

func (device *testDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }

func (device *testDevice) ReadBlock(block int64) ([]byte, error) {
	call := len(device.reads)
	device.reads = append(device.reads, block)
	if call == device.failReadAt {
		return nil, device.readFailure
	}
	if data, ok := device.volatile[block]; ok {
		return append([]byte(nil), data...), nil
	}
	if data, ok := device.durable[block]; ok {
		return append([]byte(nil), data...), nil
	}
	return make([]byte, int(device.geometry.BytesPerBlock)), nil
}

func (device *testDevice) WriteBlock(block int64, data []byte) error {
	call := device.writeCalls
	device.writeCalls++
	device.writes = append(device.writes, block)
	if call == device.failWriteAt {
		if device.failWriteAfterEffect {
			device.volatile[block] = append([]byte(nil), data...)
		}
		return device.writeFailure
	}
	device.volatile[block] = append([]byte(nil), data...)
	return nil
}

func (device *testDevice) Flush() error {
	call := device.flushes
	device.flushes++
	if call == device.failFlushAt {
		if device.flushDurableOnError {
			device.persist()
		}
		return device.flushFailure
	}
	device.persist()
	return nil
}

func (device *testDevice) persist() {
	for block, data := range device.volatile {
		device.durable[block] = append([]byte(nil), data...)
	}
}

func (device *testDevice) restart() *testDevice {
	next := newTestDevice()
	for block, data := range device.durable {
		next.durable[block] = append([]byte(nil), data...)
	}
	return next
}

func TestPublishWritesAndFlushesEveryPageThenWitness(t *testing.T) {
	images := testImages()
	inputCopy := append([]byte(nil), images[0].Image...)
	device := newTestDevice()
	result, err := Publish(device, publicationLog, publicationData, 20, images)
	wantPlan, planErr := storagewalwitnessprepare.Prepare(publicationLog, publicationData, nil, 20, images)
	if planErr != nil {
		t.Fatal(planErr)
	}
	if err != nil || result.AcknowledgedSlots != 5 || result.LastLSN != 5 || !result.LastAppend.Acknowledged || result.LastAppend.Page != 4 || result.LastAppend.WrittenBlocks != 7 || !samePlan(result.Published, wantPlan) {
		t.Fatalf("Publish=(%+v,%v), plan=%+v", result, err, wantPlan)
	}
	if len(device.reads) != int(publicationLog.PageCount*publicationLog.BlocksPerPage) || len(device.writes) != 35 || device.flushes != 5 {
		t.Fatalf("calls: reads=%d writes=%d flushes=%d", len(device.reads), len(device.writes), device.flushes)
	}
	for i, block := range device.reads {
		if block != 2+int64(i) {
			t.Fatalf("read[%d]=%d", i, block)
		}
	}
	for i, block := range device.writes {
		if block != 2+int64(i) {
			t.Fatalf("write[%d]=%d", i, block)
		}
	}
	if !sameScanEntries(t, device.restart(), publicationLog, 5) {
		t.Fatal("restarted media did not contain all records and witness")
	}
	assertPublishedSuffix(t, device.restart(), publicationLog, 0, result.Published)
	if count := writesWithin(device.writes, publicationData); count != 0 {
		t.Fatalf("publication wrote %d data blocks", count)
	}
	if !bytes.Equal(inputCopy, images[0].Image) {
		t.Fatal("Publish mutated caller image")
	}
	images[0].Image[0] ^= 0xff
	if bytes.Equal(inputCopy, images[0].Image) || !bytes.Equal(result.Published.Records[1].Image, inputCopy) {
		t.Fatal("published image aliases caller input")
	}
}

func TestPublishZeroImageCommitHasAdjacentWitness(t *testing.T) {
	device := newTestDevice()
	result, err := Publish(device, publicationLog, publicationData, 31, nil)
	if err != nil || result.AcknowledgedSlots != 3 || result.LastLSN != 3 || len(result.Published.Records) != 2 || result.Published.Records[1].Kind != storagewalrecord.CommitTransaction || result.Published.Witness.LSN != 3 || result.Published.Witness.CommitLSN != 2 {
		t.Fatalf("zero-image publish=(%+v,%v)", result, err)
	}
	if device.flushes != 3 || len(device.writes) != 21 {
		t.Fatalf("writes=%d flushes=%d", len(device.writes), device.flushes)
	}
	assertPublishedSuffix(t, device.restart(), publicationLog, 0, result.Published)
}

func TestPublishSupportsLegacyAndWitnessedPrefixesAtPhysicalRanks(t *testing.T) {
	for _, tc := range []struct {
		name        string
		seed        func(*testing.T, *testDevice)
		want        uint64
		prefixPages int
	}{
		{name: "legacy", seed: seedLegacyPrefix, want: 3, prefixPages: 2},
		{name: "witnessed", seed: seedWitnessedPrefix, want: 4, prefixPages: 3},
	} {
		t.Run(tc.name, func(t *testing.T) {
			device := newTestDevice()
			tc.seed(t, device)
			result, err := Publish(device, publicationLog, publicationData, 20, nil)
			if err != nil || len(result.Published.Records) < 2 || result.Published.Records[0].LSN != tc.want || result.Published.Witness.LSN != tc.want+2 {
				t.Fatalf("rank publish=(%+v,%v) want first LSN %d", result, err, tc.want)
			}
			if len(device.writes) == 0 || device.writes[0] != publicationLog.FirstBlock+int64(tc.prefixPages)*publicationLog.BlocksPerPage {
				t.Fatalf("first write block=%v, want first vacant page %d", device.writes, publicationLog.FirstBlock+int64(tc.prefixPages)*publicationLog.BlocksPerPage)
			}
			assertPublishedSuffix(t, device.restart(), publicationLog, tc.prefixPages, result.Published)
		})
	}
}

func TestPublishPreflightRefusalsReturnZeroWithoutWrites(t *testing.T) {
	t.Run("layouts before device", func(t *testing.T) {
		invalid := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{}, FirstBlock: -1}
		if got, err := Publish(nil, invalid, publicationData, 1, nil); !zeroResult(got) || !errors.Is(err, blockdevicecontract.ErrInvalidGeometry) {
			t.Fatalf("Publish=(%+v,%v)", got, err)
		}
	})
	t.Run("raw capture lower bound", func(t *testing.T) {
		if got, err := Publish(nil, publicationLog, publicationData, 1, nil); !zeroResult(got) || !errors.Is(err, storagepageio.ErrInvalidDevice) {
			t.Fatalf("Publish=(%+v,%v)", got, err)
		}
	})
	t.Run("damaged tail reports append damage identity", func(t *testing.T) {
		device := newTestDevice()
		seedRecord(t, device, publicationLog, 0, storagewalrecord.BeginTransaction, 10)
		seedRawPage(t, device, publicationLog, 1, bytesOf(0x7f, 56))
		got, err := Publish(device, publicationLog, publicationData, 20, nil)
		var damaged *storagewalappend.DamagedTailError
		if !zeroResult(got) || !errors.As(err, &damaged) || damaged.Page != 1 || !errors.Is(err, storagewalappend.ErrDamagedTail) || !errors.Is(err, storagewalpageslot.ErrSlotFrameLength) {
			t.Fatalf("Publish=(%+v,%v), damaged=%+v", got, err, damaged)
		}
		assertNoWrites(t, device)
	})
	t.Run("damaged page before later occupied page retains scanner refusal", func(t *testing.T) {
		device := newTestDevice()
		seedRawPage(t, device, publicationLog, 0, bytesOf(0x7f, 56))
		seedRecord(t, device, publicationLog, 1, storagewalrecord.BeginTransaction, 10)
		got, err := Publish(device, publicationLog, publicationData, 20, nil)
		if !zeroResult(got) || !errors.Is(err, storagewalscan.ErrPageAfterTail) {
			t.Fatalf("Publish=(%+v,%v)", got, err)
		}
		assertNoWrites(t, device)
	})
	t.Run("occupied after vacancy", func(t *testing.T) {
		device := newTestDevice()
		seedRecord(t, device, publicationLog, 1, storagewalrecord.BeginTransaction, 10)
		got, err := Publish(device, publicationLog, publicationData, 20, nil)
		if !zeroResult(got) || !errors.Is(err, storagewalscan.ErrPageAfterTail) {
			t.Fatalf("Publish=(%+v,%v)", got, err)
		}
		assertNoWrites(t, device)
	})
	t.Run("insufficient physical slots", func(t *testing.T) {
		device := newTestDevice()
		shortLog := publicationLog
		shortLog.PageCount = 3
		seedRecord(t, device, shortLog, 0, storagewalrecord.BeginTransaction, 10)
		got, err := Publish(device, shortLog, publicationData, 20, nil)
		if !zeroResult(got) || !errors.Is(err, storagewalpreparecommit.ErrInsufficientSlots) {
			t.Fatalf("Publish=(%+v,%v)", got, err)
		}
		assertNoWrites(t, device)
	})
	t.Run("full transaction capacity", func(t *testing.T) {
		device := newTestDevice()
		shortLog := publicationLog
		shortLog.PageCount = 4
		got, err := Publish(device, shortLog, publicationData, 20, testImages())
		if !zeroResult(got) || !errors.Is(err, storagewalpreparecommit.ErrInsufficientSlots) {
			t.Fatalf("Publish=(%+v,%v)", got, err)
		}
		assertNoWrites(t, device)
	})
	t.Run("full reservation", func(t *testing.T) {
		device := newTestDevice()
		shortLog := publicationLog
		shortLog.PageCount = 3
		seedRecord(t, device, shortLog, 0, storagewalrecord.BeginTransaction, 10)
		seedRecord(t, device, shortLog, 1, storagewalrecord.CommitTransaction, 10)
		seedRecord(t, device, shortLog, 2, storagewalrecord.BeginTransaction, 11)
		got, err := Publish(device, shortLog, publicationData, 20, nil)
		if !zeroResult(got) || !errors.Is(err, storagewalpreparecommit.ErrInsufficientSlots) {
			t.Fatalf("full reservation=(%+v,%v)", got, err)
		}
		assertNoWrites(t, device)
	})
}

func TestPublishReturnsFirstCaptureReadFailureWithoutEffects(t *testing.T) {
	for failed := 0; failed < int(publicationLog.PageCount*publicationLog.BlocksPerPage); failed++ {
		t.Run(fmt.Sprintf("read-%02d", failed), func(t *testing.T) {
			device := newTestDevice()
			device.failReadAt = failed
			got, err := Publish(device, publicationLog, publicationData, 20, nil)
			if !zeroResult(got) || !errors.Is(err, device.readFailure) || len(device.reads) != failed+1 {
				t.Fatalf("Publish=(%+v,%v) reads=%d", got, err, len(device.reads))
			}
			assertNoWrites(t, device)
		})
	}
}

func TestPublishReceiptsEveryPartialPageWriteFailureAndRestart(t *testing.T) {
	plan, err := storagewalwitnessprepare.Prepare(publicationLog, publicationData, nil, 20, testImages())
	if err != nil {
		t.Fatal(err)
	}
	for failed := 0; failed < 35; failed++ {
		for _, afterEffect := range []bool{false, true} {
			t.Run(fmt.Sprintf("write-%02d-after-%t", failed, afterEffect), func(t *testing.T) {
				device := newTestDevice()
				device.failWriteAt = failed
				device.failWriteAfterEffect = afterEffect
				result, err := Publish(device, publicationLog, publicationData, 20, testImages())
				slot, within := failed/7, failed%7
				want := storagewalappend.Receipt{Attempted: true, Page: int64(slot), WrittenBlocks: int64(within)}
				if !errors.Is(err, device.writeFailure) || result.AcknowledgedSlots != slot || result.LastLSN != lsnAt(plan, slot) || result.LastAppend != want || !zeroPlan(result.Published) {
					t.Fatalf("write refusal=(%+v,%v), slot=%d offset=%d", result, err, slot, within)
				}
				if device.flushes != slot {
					t.Fatalf("flushes=%d want only previous pages %d", device.flushes, slot)
				}
				if !sameScanEntries(t, device.restart(), publicationLog, slot) {
					t.Fatalf("restart admitted unacknowledged page at write %d", failed)
				}
			})
		}
	}
}

func TestPublishReceiptsEveryFlushFailureAndDurableLostAck(t *testing.T) {
	plan, err := storagewalwitnessprepare.Prepare(publicationLog, publicationData, nil, 20, testImages())
	if err != nil {
		t.Fatal(err)
	}
	for failed := 0; failed < 5; failed++ {
		for _, durableOnError := range []bool{false, true} {
			t.Run(fmt.Sprintf("flush-%d-durable-%t", failed, durableOnError), func(t *testing.T) {
				device := newTestDevice()
				device.failFlushAt = failed
				device.flushDurableOnError = durableOnError
				result, err := Publish(device, publicationLog, publicationData, 20, testImages())
				want := storagewalappend.Receipt{Attempted: true, Page: int64(failed), WrittenBlocks: 7}
				if !errors.Is(err, device.flushFailure) || result.AcknowledgedSlots != failed || result.LastLSN != lsnAt(plan, failed) || result.LastAppend != want || !zeroPlan(result.Published) {
					t.Fatalf("flush refusal=(%+v,%v)", result, err)
				}
				if device.flushes != failed+1 {
					t.Fatalf("flush calls=%d want %d", device.flushes, failed+1)
				}
				visible := failed
				if durableOnError {
					visible++
				}
				if !sameScanEntries(t, device.restart(), publicationLog, visible) {
					t.Fatalf("restart prefix mismatch after flush %d durable=%t", failed, durableOnError)
				}
			})
		}
	}
}

func TestPublishValidatesEntireEncodedPlanBeforeAnyWrite(t *testing.T) {
	for _, tc := range []struct {
		name string
		plan storagewalwitnessprepare.Plan
		want error
	}{
		{
			name: "later record",
			plan: storagewalwitnessprepare.Plan{
				Records: []storagewalrecord.Record{
					{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 7},
					{Kind: 255, LSN: 2, TxID: 7},
				},
				Witness: storagewalcommitwitness.Witness{LSN: 3, TxID: 7, CommitLSN: 2},
			},
			want: storagewalrecord.ErrKind,
		},
		{
			name: "witness frame",
			plan: storagewalwitnessprepare.Plan{
				Records: []storagewalrecord.Record{
					{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 7},
					{Kind: storagewalrecord.CommitTransaction, LSN: 2, TxID: 7},
				},
				Witness: storagewalcommitwitness.Witness{LSN: 4, TxID: 7, CommitLSN: 2},
			},
			want: storagewalcommitwitness.ErrCommitLSN,
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			device := newTestDevice()
			pager, err := storagepageio.Open(device, publicationLog)
			if err != nil {
				t.Fatal(err)
			}
			got, err := publishPlan(pager, 0, 56, tc.plan)
			if !zeroResult(got) || !errors.Is(err, tc.want) {
				t.Fatalf("publishPlan=(%+v,%v), want %v", got, err, tc.want)
			}
			assertNoWrites(t, device)
		})
	}
}

func TestBoundedSeededWitnessPublication(t *testing.T) {
	for seed := uint32(1); seed <= 10_000; seed++ {
		state := seed
		images := testImages()
		state = state*1664525 + 1013904223
		if state&1 != 0 {
			images = nil
		}
		device := newTestDevice()
		result, err := Publish(device, publicationLog, publicationData, uint64(seed), images)
		if err != nil || result.AcknowledgedSlots != len(result.Published.Records)+1 || !result.LastAppend.Acknowledged || result.LastLSN != result.Published.Witness.LSN || result.Published.Witness.CommitLSN != result.Published.Records[len(result.Published.Records)-1].LSN {
			t.Fatalf("seed=%d Publish=(%+v,%v)", seed, result, err)
		}
	}
}

func FuzzWitnessPublication(f *testing.F) {
	f.Add([]byte{0, 0, 0})
	f.Add([]byte{1, 2, 1})
	f.Add([]byte{2, 1, 2})
	f.Add([]byte{3, 4, 1})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			t.Skip()
		}
		prefixMode, faultMode, choice := byte(0), byte(0), byte(0)
		if len(input) > 0 {
			prefixMode = input[0] % 3
		}
		if len(input) > 1 {
			faultMode = input[1] % 3
		}
		if len(input) > 2 {
			choice = input[2]
		}
		images := testImages()
		if choice&1 != 0 {
			images = nil
		}
		device := newTestDevice()
		switch prefixMode {
		case 1:
			seedLegacyPrefix(t, device)
		case 2:
			seedWitnessedPrefix(t, device)
		}
		prefixPages := 0
		switch prefixMode {
		case 1:
			prefixPages = 2
		case 2:
			prefixPages = 3
		}
		if prefixMode == 2 || choice&1 != 0 {
			images = nil
		}
		wantPlan, planErr := storagewalwitnessprepare.Prepare(publicationLog, publicationData, scanSeedPrefix(t, device, prefixPages), 20, images)
		if planErr != nil {
			t.Fatalf("oracle plan: %v", planErr)
		}
		slots := len(wantPlan.Records) + 1
		failedSlot := 0
		if slots > 1 {
			failedSlot = int(choice) % slots
		}
		switch faultMode {
		case 1:
			device.failWriteAt = failedSlot*7 + int(choice%7)
		case 2:
			device.failFlushAt = failedSlot
			device.flushDurableOnError = choice&2 != 0
		}
		result, err := Publish(device, publicationLog, publicationData, 20, images)
		switch faultMode {
		case 0:
			if err != nil || result.AcknowledgedSlots != slots || !samePlan(result.Published, wantPlan) || !result.LastAppend.Acknowledged || result.LastLSN != wantPlan.Witness.LSN {
				t.Fatalf("clean publish=(%+v,%v), plan=%+v", result, err, wantPlan)
			}
			if !sameScanEntries(t, device.restart(), publicationLog, prefixPages+slots) {
				t.Fatal("clean restart differs from complete planned suffix")
			}
		case 1:
			pageOffset := int(choice % 7)
			wantReceipt := storagewalappend.Receipt{Attempted: true, Page: int64(prefixPages + failedSlot), WrittenBlocks: int64(pageOffset)}
			if !errors.Is(err, device.writeFailure) || result.AcknowledgedSlots != failedSlot || result.LastLSN != lsnAt(wantPlan, failedSlot) || result.LastAppend != wantReceipt || !zeroPlan(result.Published) {
				t.Fatalf("write fault=(%+v,%v)", result, err)
			}
		case 2:
			wantReceipt := storagewalappend.Receipt{Attempted: true, Page: int64(prefixPages + failedSlot), WrittenBlocks: 7}
			if !errors.Is(err, device.flushFailure) || result.AcknowledgedSlots != failedSlot || result.LastLSN != lsnAt(wantPlan, failedSlot) || result.LastAppend != wantReceipt || !zeroPlan(result.Published) {
				t.Fatalf("flush fault=(%+v,%v)", result, err)
			}
		}
		if device.flushes < result.AcknowledgedSlots || len(device.writes) == 0 && faultMode == 0 {
			t.Fatalf("invalid effect counts: writes=%d flushes=%d result=%+v", len(device.writes), device.flushes, result)
		}
	})
}

func testImages() []storagewalpreparecommit.PageImage {
	return []storagewalpreparecommit.PageImage{
		{PageID: 1, Image: bytes.Repeat([]byte{0xa5}, 8)},
		{PageID: 5, Image: bytes.Repeat([]byte{0x6c}, 8)},
	}
}

func seedRecord(t *testing.T, device *testDevice, layout storagepagelayout.Layout, page int64, kind storagewalrecord.Kind, tx uint64) {
	t.Helper()
	record := storagewalrecord.Record{Kind: kind, LSN: uint64(page + 1), TxID: tx}
	encoded, err := storagewalpageslot.EncodePage(layout.BlocksPerPage*layout.Geometry.BytesPerBlock, record)
	if err != nil {
		t.Fatal(err)
	}
	seedRawPage(t, device, layout, page, encoded)
}

func seedWitnessedPrefix(t *testing.T, device *testDevice) {
	t.Helper()
	seedRecord(t, device, publicationLog, 0, storagewalrecord.BeginTransaction, 10)
	commit := storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 2, TxID: 10}
	encoded, err := storagewalpageslot.EncodePage(56, commit)
	if err != nil {
		t.Fatal(err)
	}
	seedRawPage(t, device, publicationLog, 1, encoded)
	witness, err := storagewalwitnesspage.EncodePage(56, storagewalcommitwitness.Witness{LSN: 3, TxID: 10, CommitLSN: 2})
	if err != nil {
		t.Fatal(err)
	}
	seedRawPage(t, device, publicationLog, 2, witness)
}

func seedLegacyPrefix(t *testing.T, device *testDevice) {
	t.Helper()
	seedRecord(t, device, publicationLog, 0, storagewalrecord.BeginTransaction, 10)
	seedRecord(t, device, publicationLog, 1, storagewalrecord.CommitTransaction, 10)
}

func seedRawPage(t *testing.T, device *testDevice, layout storagepagelayout.Layout, page int64, data []byte) {
	t.Helper()
	start := layout.FirstBlock + page*layout.BlocksPerPage
	for offset := int64(0); offset < layout.BlocksPerPage; offset++ {
		low := offset * layout.Geometry.BytesPerBlock
		high := low + layout.Geometry.BytesPerBlock
		device.durable[start+offset] = append([]byte(nil), data[low:high]...)
	}
}

func scanSeedPrefix(t *testing.T, device *testDevice, count int) []storagewalwitnessentry.Entry {
	t.Helper()
	pager, pages, err := storagewalreservation.CapturePages(device, publicationLog)
	if err != nil || pager == (storagepageio.Pager{}) {
		t.Fatalf("seed capture=(%+v,%v)", pager, err)
	}
	scan, err := storagewalwitnessscan.ScanPages(pages)
	if err != nil || len(scan.Entries) != count {
		t.Fatalf("seed scan=(%+v,%v) count=%d", scan, err, count)
	}
	return scan.Entries
}

func sameScanEntries(t *testing.T, device *testDevice, layout storagepagelayout.Layout, count int) bool {
	t.Helper()
	pager, pages, err := storagewalreservation.CapturePages(device, layout)
	if err != nil || pager == (storagepageio.Pager{}) {
		return false
	}
	scan, err := storagewalwitnessscan.ScanPages(pages)
	return err == nil && len(scan.Entries) == count
}

func assertPublishedSuffix(t *testing.T, device *testDevice, layout storagepagelayout.Layout, prefixPages int, plan storagewalwitnessprepare.Plan) {
	t.Helper()
	pager, pages, err := storagewalreservation.CapturePages(device, layout)
	if err != nil || pager == (storagepageio.Pager{}) {
		t.Fatalf("suffix capture=(%+v,%v)", pager, err)
	}
	scan, err := storagewalwitnessscan.ScanPages(pages)
	if err != nil || len(scan.Entries) != prefixPages+len(plan.Records)+1 {
		t.Fatalf("suffix scan=(%+v,%v)", scan, err)
	}
	for index, want := range plan.Records {
		entry := scan.Entries[prefixPages+index]
		if entry.Witness != (storagewalcommitwitness.Witness{}) || !sameRecord(entry.Record, want) {
			t.Fatalf("record entry[%d]=%+v want=%+v", index, entry, want)
		}
	}
	last := scan.Entries[len(scan.Entries)-1]
	if !sameRecord(last.Record, storagewalrecord.Record{}) || last.Witness != plan.Witness {
		t.Fatalf("witness entry=%+v want=%+v", last, plan.Witness)
	}
}

func sameRecord(a, b storagewalrecord.Record) bool {
	return a.Kind == b.Kind && a.LSN == b.LSN && a.TxID == b.TxID && a.PageID == b.PageID && bytes.Equal(a.Image, b.Image)
}

func samePlan(a, b storagewalwitnessprepare.Plan) bool {
	if a.Witness != b.Witness || len(a.Records) != len(b.Records) {
		return false
	}
	for i := range a.Records {
		x, y := a.Records[i], b.Records[i]
		if x.Kind != y.Kind || x.LSN != y.LSN || x.TxID != y.TxID || x.PageID != y.PageID || !bytes.Equal(x.Image, y.Image) {
			return false
		}
	}
	return true
}

func zeroPlan(plan storagewalwitnessprepare.Plan) bool {
	return plan.Records == nil && plan.Witness == (storagewalcommitwitness.Witness{})
}

func zeroResult(result Result) bool {
	return result.AcknowledgedSlots == 0 && result.LastLSN == 0 && result.LastAppend == (storagewalappend.Receipt{}) && zeroPlan(result.Published)
}

func lsnAt(plan storagewalwitnessprepare.Plan, index int) uint64 {
	if index < len(plan.Records) {
		return plan.Records[index].LSN
	}
	return plan.Witness.LSN
}

func assertNoWrites(t *testing.T, device *testDevice) {
	t.Helper()
	if len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("preflight wrote: writes=%v flushes=%d", device.writes, device.flushes)
	}
}

func writesWithin(writes []int64, layout storagepagelayout.Layout) int {
	start := layout.FirstBlock
	end := start + layout.PageCount*layout.BlocksPerPage
	count := 0
	for _, block := range writes {
		if block >= start && block < end {
			count++
		}
	}
	return count
}

var _ blockdevicecontract.Device = (*testDevice)(nil)

func bytesOf(value byte, width int) []byte {
	return bytes.Repeat([]byte{value}, width)
}

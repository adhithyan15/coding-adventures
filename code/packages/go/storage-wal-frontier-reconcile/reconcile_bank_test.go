package storagewalfrontierreconcile

import (
	"bytes"
	"reflect"
	"testing"

	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddsparseblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device"
	hddwritecrashcuts "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts"
	hddwritebackcache "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontierbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

func bankTestLayouts(width, blocks int64) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	log, data, checkpoint, frontier := testLayouts(width, blocks)
	frontier.PageCount = 4
	return log, data, checkpoint, frontier
}

func newBankTraceDevice(frontier storagepagelayout.Layout, records [4]storagewalfrontierrecord.Record) *traceDevice {
	device := &traceDevice{geometry: frontier.Geometry, blocks: make(map[int64][]byte), failWrite: -1}
	for slot, record := range records {
		page := recordPage(frontier, record)
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			start := int(offset * frontier.Geometry.BytesPerBlock)
			end := start + int(frontier.Geometry.BytesPerBlock)
			block := frontier.FirstBlock + int64(slot)*frontier.BlocksPerPage + offset
			device.blocks[block] = bytes.Clone(page[start:end])
		}
	}
	return device
}

func TestReconcileBankRepairsOnlyUnmatchedSlots(t *testing.T) {
	log, data, checkpoint, frontier := bankTestLayouts(13, 64)
	selected := expectedRecord()
	older := minorityRecord()
	cases := []struct {
		name    string
		records [4]storagewalfrontierrecord.Record
		bank    int
		mask    [4]bool
		slots   []int64
	}{
		{"all matching", [4]storagewalfrontierrecord.Record{selected, selected, selected, selected}, 0, [4]bool{true, true, true, true}, nil},
		{"bank zero repairs slot two", [4]storagewalfrontierrecord.Record{selected, selected, older, selected}, 0, [4]bool{true, true, false, true}, []int64{2}},
		{"bank zero repairs slots two and three", [4]storagewalfrontierrecord.Record{selected, selected, older, older}, 0, [4]bool{true, true, false, false}, []int64{2, 3}},
		{"bank one repairs slot zero", [4]storagewalfrontierrecord.Record{older, selected, selected, selected}, 1, [4]bool{false, true, true, true}, []int64{0}},
		{"bank one repairs slots zero and one", [4]storagewalfrontierrecord.Record{older, older, selected, selected}, 1, [4]bool{false, false, true, true}, []int64{0, 1}},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			device := newBankTraceDevice(frontier, test.records)
			got, err := ReconcileBank(device, log, data, checkpoint, frontier, selected)
			observed := storagewalfrontierbankselection.Selection{Record: selected, Bank: test.bank, Matching: test.mask}
			want := BankReport{Observed: observed, Confirmed: true}
			if len(test.slots) != 0 {
				want.Attempted = true
				want.LastSlot = test.slots[len(test.slots)-1]
				want.WrittenBlocks = frontier.BlocksPerPage
				want.ConfirmedRepairs = len(test.slots)
			}
			if err != nil || got != want {
				t.Fatalf("ReconcileBank=(%+v,%v), want %+v", got, err, want)
			}
			var wantWrites []int64
			for _, slot := range test.slots {
				for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
					wantWrites = append(wantWrites, frontier.FirstBlock+slot*frontier.BlocksPerPage+offset)
				}
			}
			if !reflect.DeepEqual(device.writes, wantWrites) || device.flushes != len(test.slots) {
				t.Fatalf("writes=%v flushes=%d want writes=%v flushes=%d", device.writes, device.flushes, wantWrites, len(test.slots))
			}
			pager, err := storagepageio.Open(device, frontier)
			if err != nil {
				t.Fatal(err)
			}
			for slot := int64(0); slot < 4; slot++ {
				page, err := pager.ReadPage(slot)
				if err != nil || !bytes.Equal(page, recordPage(frontier, selected)) {
					t.Fatalf("slot %d=(%x,%v)", slot, page, err)
				}
			}
		})
	}
}

func TestReconcileBankRefusalsHaveNoEffects(t *testing.T) {
	log, data, checkpoint, frontier := bankTestLayouts(8, 64)
	selected := expectedRecord()
	older := minorityRecord()
	device := newBankTraceDevice(frontier, [4]storagewalfrontierrecord.Record{selected, selected, selected, selected})
	wrong := selected
	wrong.LastCommitLSN++
	if got, err := ReconcileBank(device, log, data, checkpoint, frontier, wrong); got != (BankReport{}) || err != ErrFrontierChanged || len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("changed expected=(%+v,%v), effects=%v/%d", got, err, device.writes, device.flushes)
	}
	device = newBankTraceDevice(frontier, [4]storagewalfrontierrecord.Record{selected, older, selected, older})
	device.readErr = errInjectedFlush
	if got, err := ReconcileBank(device, log, data, checkpoint, frontier, selected); got != (BankReport{}) || err != errInjectedFlush || len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("capture error=(%+v,%v), effects=%v/%d", got, err, device.writes, device.flushes)
	}
	device = newBankTraceDevice(frontier, [4]storagewalfrontierrecord.Record{selected, older, older, selected})
	device.readErr = nil
	device.blocks[frontier.FirstBlock+frontier.BlocksPerPage] = bytes.Clone(device.blocks[frontier.FirstBlock+frontier.BlocksPerPage])
	device.blocks[frontier.FirstBlock+frontier.BlocksPerPage][0] ^= 1
	if got, err := ReconcileBank(device, log, data, checkpoint, frontier, selected); got != (BankReport{}) || err != storagewalfrontierbankselection.ErrNoBank || len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("no bank=(%+v,%v), effects=%v/%d", got, err, device.writes, device.flushes)
	}
}

func TestReconcileBankWriteFailuresReportLastSlotPrefix(t *testing.T) {
	log, data, checkpoint, frontier := bankTestLayouts(13, 64)
	selected, older := expectedRecord(), minorityRecord()
	cases := []struct {
		bank    int
		mask    [4]bool
		records [4]storagewalfrontierrecord.Record
		slots   [2]int64
	}{
		{0, [4]bool{true, true, false, false}, [4]storagewalfrontierrecord.Record{selected, selected, older, older}, [2]int64{2, 3}},
		{1, [4]bool{false, false, true, true}, [4]storagewalfrontierrecord.Record{older, older, selected, selected}, [2]int64{0, 1}},
	}
	for _, test := range cases {
		for index, slot := range test.slots {
			for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
				device := newBankTraceDevice(frontier, test.records)
				device.failWrite = frontier.FirstBlock + slot*frontier.BlocksPerPage + offset
				got, err := ReconcileBank(device, log, data, checkpoint, frontier, selected)
				want := BankReport{Observed: storagewalfrontierbankselection.Selection{Record: selected, Bank: test.bank, Matching: test.mask}, Attempted: true, LastSlot: slot, WrittenBlocks: offset, ConfirmedRepairs: index}
				if err != errInjectedWrite || got != want {
					t.Fatalf("bank %d slot %d block %d=(%+v,%v), want %+v", test.bank, slot, offset, got, err, want)
				}
				if device.flushes != index {
					t.Fatalf("bank %d slot %d block %d flushes=%d want %d", test.bank, slot, offset, device.flushes, index)
				}
			}
		}
	}
}

type nthFlushDevice struct {
	*traceDevice
	failAt int
}

func (device *nthFlushDevice) Flush() error {
	device.flushes++
	if device.flushes == device.failAt {
		return errInjectedFlush
	}
	return nil
}

func TestReconcileBankFlushFailurePreservesAcknowledgedPrefix(t *testing.T) {
	log, data, checkpoint, frontier := bankTestLayouts(8, 64)
	selected, older := expectedRecord(), minorityRecord()
	cases := []struct {
		bank    int
		mask    [4]bool
		records [4]storagewalfrontierrecord.Record
		slots   [2]int64
	}{
		{0, [4]bool{true, true, false, false}, [4]storagewalfrontierrecord.Record{selected, selected, older, older}, [2]int64{2, 3}},
		{1, [4]bool{false, false, true, true}, [4]storagewalfrontierrecord.Record{older, older, selected, selected}, [2]int64{0, 1}},
	}
	for _, test := range cases {
		for failAt := 1; failAt <= 2; failAt++ {
			base := newBankTraceDevice(frontier, test.records)
			device := &nthFlushDevice{traceDevice: base, failAt: failAt}
			got, err := ReconcileBank(device, log, data, checkpoint, frontier, selected)
			want := BankReport{Observed: storagewalfrontierbankselection.Selection{Record: selected, Bank: test.bank, Matching: test.mask}, Attempted: true, LastSlot: test.slots[failAt-1], WrittenBlocks: frontier.BlocksPerPage, ConfirmedRepairs: failAt - 1}
			if err != errInjectedFlush || got != want || device.flushes != failAt {
				t.Fatalf("bank %d flush %d=(%+v,%v), flushes=%d, want %+v", test.bank, failAt, got, err, device.flushes, want)
			}
		}
	}
}

func bankTimedLayouts() (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, hddgeometry.Geometry) {
	log, data, checkpoint, frontier, geometry := timedLayouts()
	frontier.PageCount = 4
	return log, data, checkpoint, frontier, geometry
}

func newTimedBankBaseline(t *testing.T, frontier storagepagelayout.Layout, geometry hddgeometry.Geometry, records [4]storagewalfrontierrecord.Record) *hddsparseblockdevice.Device {
	t.Helper()
	device, err := hddsparseblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	for slot, record := range records {
		page := recordPage(frontier, record)
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			start := int(offset * frontier.Geometry.BytesPerBlock)
			end := start + int(frontier.Geometry.BytesPerBlock)
			block := frontier.FirstBlock + int64(slot)*frontier.BlocksPerPage + offset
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

type bankCutDevice struct {
	*timedDevice
	cuts []*hddwritebackcache.BarrierCut
}

func (device *bankCutDevice) Flush() error {
	device.flushes++
	index := device.flushes - 1
	if index >= len(device.cuts) || device.cuts[index] == nil {
		return device.device.Flush()
	}
	receipt, err := device.device.FlushWithCut(*device.cuts[index])
	if err != nil {
		return err
	}
	if !receipt.Acknowledged {
		return errLostAck
	}
	return nil
}

func assertTimedBankImage(t *testing.T, device *hddsparseblockdevice.Device, frontier storagepagelayout.Layout) {
	t.Helper()
	page := recordPage(frontier, expectedRecord())
	for block := int64(0); block < device.Geometry().BlockCount; block++ {
		got, err := device.ReadBlock(block)
		if err != nil {
			t.Fatal(err)
		}
		want := make([]byte, int(device.Geometry().BytesPerBlock))
		if block >= frontier.FirstBlock && block < frontier.FirstBlock+frontier.PageCount*frontier.BlocksPerPage {
			offset := (block - frontier.FirstBlock) % frontier.BlocksPerPage
			start := int(offset * frontier.Geometry.BytesPerBlock)
			copy(want, page[start:start+len(want)])
		}
		if !bytes.Equal(got, want) {
			t.Fatalf("block %d bytes=%x want=%x", block, got, want)
		}
	}
}

func bankBarrierCuts(blocksPerPage int64) []*hddwritebackcache.BarrierCut {
	cuts := []*hddwritebackcache.BarrierCut{{Kind: hddwritebackcache.BeforeFirstSector}}
	for sector := int64(0); sector < blocksPerPage; sector++ {
		prefix := 4
		cuts = append(cuts, timedCut(sector, hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.DuringMediaWrite, WrittenPrefix: &prefix}))
	}
	cuts = append(cuts,
		timedCut(blocksPerPage-1, hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.AfterMediaWriteBeforeResponse}),
		&hddwritebackcache.BarrierCut{Kind: hddwritebackcache.AfterAllMedia},
		&hddwritebackcache.BarrierCut{Kind: hddwritebackcache.BarrierComplete},
	)
	return cuts
}

func TestTimedHDDReconcileBankCutsAndRestart(t *testing.T) {
	log, data, checkpoint, frontier, geometry := bankTimedLayouts()
	cuts := bankBarrierCuts(frontier.BlocksPerPage)
	selected, older := expectedRecord(), minorityRecord()
	cases := []struct {
		name    string
		bank    int
		mask    [4]bool
		records [4]storagewalfrontierrecord.Record
		slots   [2]int64
	}{
		{"bank-zero", 0, [4]bool{true, true, false, false}, [4]storagewalfrontierrecord.Record{selected, selected, older, older}, [2]int64{2, 3}},
		{"bank-one", 1, [4]bool{false, false, true, true}, [4]storagewalfrontierrecord.Record{older, older, selected, selected}, [2]int64{0, 1}},
	}
	for _, bankCase := range cases {
		for flushIndex := 0; flushIndex < 2; flushIndex++ {
			for cutIndex, cut := range cuts {
				t.Run(bankCase.name+"-"+string(rune('a'+flushIndex))+"-"+string(rune('A'+cutIndex)), func(t *testing.T) {
					base := newTimedBankBaseline(t, frontier, geometry, bankCase.records)
					sequence := []*hddwritebackcache.BarrierCut{{Kind: hddwritebackcache.BarrierComplete}, {Kind: hddwritebackcache.BarrierComplete}}
					sequence[flushIndex] = cut
					device := &bankCutDevice{timedDevice: &timedDevice{device: base, failWrite: -1}, cuts: sequence}
					got, err := ReconcileBank(device, log, data, checkpoint, frontier, selected)
					observed := storagewalfrontierbankselection.Selection{Record: selected, Bank: bankCase.bank, Matching: bankCase.mask}
					if cut.Kind == hddwritebackcache.BarrierComplete {
						want := BankReport{Observed: observed, Attempted: true, LastSlot: bankCase.slots[1], WrittenBlocks: frontier.BlocksPerPage, ConfirmedRepairs: 2, Confirmed: true}
						if err != nil || got != want {
							t.Fatalf("complete=(%+v,%v), want %+v", got, err, want)
						}
						assertTimedBankImage(t, base, frontier)
						return
					}
					wantRepairs := flushIndex
					want := BankReport{Observed: observed, Attempted: true, LastSlot: bankCase.slots[flushIndex], WrittenBlocks: frontier.BlocksPerPage, ConfirmedRepairs: wantRepairs}
					if err != errLostAck || got != want {
						t.Fatalf("interrupted=(%+v,%v), want %+v", got, err, want)
					}
					restarted, err := base.Restart()
					if err != nil {
						t.Fatal(err)
					}
					retryDevice := &bankCutDevice{timedDevice: &timedDevice{device: restarted, failWrite: -1}}
					retry, retryErr := ReconcileBank(retryDevice, log, data, checkpoint, frontier, selected)
					if retryErr != nil || !retry.Confirmed {
						t.Fatalf("retry=(%+v,%v)", retry, retryErr)
					}
					persisted := cut.Kind == hddwritebackcache.AfterAllMedia || (cut.Kind == hddwritebackcache.AtSector && cut.SectorIndex == frontier.BlocksPerPage-1 && cut.MediaCut.Kind == hddwritecrashcuts.AfterMediaWriteBeforeResponse)
					wantRemaining := 2 - flushIndex
					if persisted {
						wantRemaining--
					}
					if retry.ConfirmedRepairs != wantRemaining || retry.Attempted != (wantRemaining != 0) {
						t.Fatalf("retry receipt=%+v, expected remaining repairs %d", retry, wantRemaining)
					}
					assertTimedBankImage(t, restarted, frontier)
				})
			}
		}
	}
}

func TestTimedHDDBankWriteFailuresRestartAndResume(t *testing.T) {
	log, data, checkpoint, frontier, geometry := bankTimedLayouts()
	selected, older := expectedRecord(), minorityRecord()
	cases := []struct {
		name    string
		bank    int
		mask    [4]bool
		records [4]storagewalfrontierrecord.Record
		slots   [2]int64
	}{
		{"bank-zero", 0, [4]bool{true, true, false, false}, [4]storagewalfrontierrecord.Record{selected, selected, older, older}, [2]int64{2, 3}},
		{"bank-one", 1, [4]bool{false, false, true, true}, [4]storagewalfrontierrecord.Record{older, older, selected, selected}, [2]int64{0, 1}},
	}
	for _, bankCase := range cases {
		for index, slot := range bankCase.slots {
			for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
				t.Run(bankCase.name+"-"+string(rune('a'+index))+"-"+string(rune('a'+offset)), func(t *testing.T) {
					base := newTimedBankBaseline(t, frontier, geometry, bankCase.records)
					failBlock := frontier.FirstBlock + slot*frontier.BlocksPerPage + offset
					device := &timedDevice{device: base, failWrite: failBlock}
					got, err := ReconcileBank(device, log, data, checkpoint, frontier, selected)
					want := BankReport{Observed: storagewalfrontierbankselection.Selection{Record: selected, Bank: bankCase.bank, Matching: bankCase.mask}, Attempted: true, LastSlot: slot, WrittenBlocks: offset, ConfirmedRepairs: index}
					if err != errInjectedWrite || got != want {
						t.Fatalf("write failure=(%+v,%v), want %+v", got, err, want)
					}
					restarted, err := base.Restart()
					if err != nil {
						t.Fatal(err)
					}
					retry, retryErr := ReconcileBank(&timedDevice{device: restarted, failWrite: -1}, log, data, checkpoint, frontier, selected)
					wantRepairs := 2 - index
					if retryErr != nil || !retry.Confirmed || retry.ConfirmedRepairs != wantRepairs {
						t.Fatalf("retry=(%+v,%v)", retry, retryErr)
					}
					assertTimedBankImage(t, restarted, frontier)
				})
			}
		}
	}
}

func FuzzReconcileBankAdmission(f *testing.F) {
	_, _, _, frontier := bankTestLayouts(13, 64)
	selected, older := expectedRecord(), minorityRecord()
	for _, records := range [][4]storagewalfrontierrecord.Record{
		{selected, selected, selected, selected},
		{selected, selected, older, older},
		{older, selected, selected, selected},
	} {
		device := newBankTraceDevice(frontier, records)
		var pages [4][]byte
		pager, err := storagepageio.Open(device, frontier)
		if err != nil {
			f.Fatal(err)
		}
		for slot := int64(0); slot < 4; slot++ {
			pages[slot], err = pager.ReadPage(slot)
			if err != nil {
				f.Fatal(err)
			}
		}
		f.Add(selected.Epoch, selected.Generation, selected.LastCommitLSN, pages[0], pages[1], pages[2], pages[3])
	}
	f.Fuzz(func(t *testing.T, epoch, generation, rank uint64, p0, p1, p2, p3 []byte) {
		for _, page := range [][]byte{p0, p1, p2, p3} {
			if len(page) > 128 {
				t.Skip()
			}
		}
		log, data, checkpoint, frontier := bankTestLayouts(13, 64)
		inputs := [4][]byte{p0, p1, p2, p3}
		device := &traceDevice{geometry: frontier.Geometry, blocks: make(map[int64][]byte), failWrite: -1}
		for slot, source := range inputs {
			page := make([]byte, int(frontier.BlocksPerPage*frontier.Geometry.BytesPerBlock))
			copy(page, source)
			start := int64(slot) * frontier.BlocksPerPage
			for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
				i := int(offset * frontier.Geometry.BytesPerBlock)
				block := frontier.FirstBlock + start + offset
				device.blocks[block] = bytes.Clone(page[i : i+int(frontier.Geometry.BytesPerBlock)])
			}
		}
		expected := storagewalfrontierrecord.Record{Epoch: epoch, Generation: generation, LastCommitLSN: rank}
		observed, observeErr := storagewalfrontiercapture.CaptureBank(device, log, data, checkpoint, frontier, epoch)
		device = cloneTrace(device)
		want := BankReport{}
		var wantErr error
		if observeErr != nil {
			wantErr = observeErr
		} else if observed.Record != expected {
			wantErr = ErrFrontierChanged
		} else if observed.Matching == ([4]bool{true, true, true, true}) {
			want = BankReport{Observed: observed, Confirmed: true}
		} else {
			last := int64(0)
			repairs := 0
			for slot, matches := range observed.Matching {
				if !matches {
					last = int64(slot)
					repairs++
				}
			}
			want = BankReport{Observed: observed, Attempted: true, LastSlot: last, WrittenBlocks: frontier.BlocksPerPage, ConfirmedRepairs: repairs, Confirmed: true}
		}
		got, err := ReconcileBank(device, log, data, checkpoint, frontier, expected)
		if got != want || err != wantErr {
			t.Fatalf("ReconcileBank=(%+v,%v), model=(%+v,%v)", got, err, want, wantErr)
		}
		if got.Attempted && len(device.writes) != int(got.ConfirmedRepairs)*int(frontier.BlocksPerPage) {
			t.Fatalf("repair writes=%v after %+v", device.writes, got)
		}
	})
}

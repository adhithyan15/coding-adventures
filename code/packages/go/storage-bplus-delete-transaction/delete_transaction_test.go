package storagebplusdeletetransaction

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusimagevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafchainscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-chain-scan"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebpluspathadmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-path-admission"
	storagebpluspointtraversal "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen"
)

const (
	pageWidth int64  = 128
	epoch     uint64 = 7
	txID      uint64 = 41
	catalogID int64  = 0
)

var errCut = errors.New("injected transaction cut")

type observedDevice struct {
	base                   blockdevicecontract.Device
	reads, writes, flushes int
	readBlocks             []int64
	failWrite, failFlush   int
	failRead               bool
	after                  bool
}

func (d *observedDevice) Geometry() blockdevicecontract.Geometry { return d.base.Geometry() }
func (d *observedDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads++
	d.readBlocks = append(d.readBlocks, block)
	if d.failRead {
		return nil, errCut
	}
	return d.base.ReadBlock(block)
}
func (d *observedDevice) WriteBlock(block int64, data []byte) error {
	d.writes++
	if d.writes == d.failWrite && !d.after {
		return errCut
	}
	if err := d.base.WriteBlock(block, data); err != nil {
		return err
	}
	if d.writes == d.failWrite {
		return errCut
	}
	return nil
}
func (d *observedDevice) Flush() error {
	d.flushes++
	if d.flushes == d.failFlush && !d.after {
		return errCut
	}
	if err := d.base.Flush(); err != nil {
		return err
	}
	if d.flushes == d.failFlush {
		return errCut
	}
	return nil
}

func layouts(g blockdevicecontract.Geometry) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	return storagepagelayout.Layout{Geometry: g, FirstBlock: 256, PageCount: 16, BlocksPerPage: 32},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 0, PageCount: 16, BlocksPerPage: 16},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 768, PageCount: 2, BlocksPerPage: 5}
}

func mustLeaf(t *testing.T, next int64, entries ...storagebplusleafpage.Entry) []byte {
	t.Helper()
	got, err := storagebplusleafpage.Encode(pageWidth, storagebplusleafpage.Leaf{NextPage: next, Entries: entries})
	if err != nil {
		t.Fatal(err)
	}
	return got
}
func mustPage(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func seed(t *testing.T, ready storagewalcheckpointrecord.Phase) (*memoryblockdevice.Memory, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	t.Helper()
	g := blockdevicecontract.Geometry{BlockCount: 1024, BytesPerBlock: 8}
	log, data, checkpoint := layouts(g)
	base, err := memoryblockdevice.New(g)
	mustPage(t, err)
	pager, err := storagepageio.Open(base, data)
	mustPage(t, err)
	catalog, err := storagebplusrootpage.Encode(pageWidth, 1)
	mustPage(t, err)
	mustPage(t, func() error { _, e := pager.WritePage(catalogID, catalog); return e }())
	leaf := mustLeaf(t, storagebplusleafpage.NoNextPage,
		storagebplusleafpage.Entry{Key: []byte("a"), Value: []byte("A")},
		storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")},
		storagebplusleafpage.Entry{Key: []byte("z"), Value: []byte("Z")})
	mustPage(t, func() error { _, e := pager.WritePage(1, leaf); return e }())
	if err := pager.Flush(); err != nil {
		t.Fatal(err)
	}
	installReadyCheckpoint(t, base, checkpoint, ready)
	return base, log, data, checkpoint
}

func seedDeep(t *testing.T) (*memoryblockdevice.Memory, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	t.Helper()
	g := blockdevicecontract.Geometry{BlockCount: 1024, BytesPerBlock: 8}
	log, data, checkpoint := layouts(g)
	base, err := memoryblockdevice.New(g)
	mustPage(t, err)
	pager, err := storagepageio.Open(base, data)
	mustPage(t, err)
	catalog, err := storagebplusrootpage.Encode(pageWidth, 1)
	mustPage(t, err)
	_, err = pager.WritePage(0, catalog)
	mustPage(t, err)
	root, err := storagebplusinternalpage.Encode(pageWidth, storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 3}}})
	mustPage(t, err)
	left := mustLeaf(t, 3, storagebplusleafpage.Entry{Key: []byte("a"), Value: []byte("A")})
	right := mustLeaf(t, storagebplusleafpage.NoNextPage, storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")}, storagebplusleafpage.Entry{Key: []byte("z"), Value: []byte("Z")})
	for id, image := range map[int64][]byte{1: root, 2: left, 3: right} {
		_, err = pager.WritePage(id, image)
		mustPage(t, err)
	}
	mustPage(t, pager.Flush())
	installReadyCheckpoint(t, base, checkpoint, storagewalcheckpointrecord.Ready)
	return base, log, data, checkpoint
}

func installReadyCheckpoint(t *testing.T, device blockdevicecontract.Device, checkpoint storagepagelayout.Layout, phase storagewalcheckpointrecord.Phase) {
	t.Helper()
	frame, err := storagewalcheckpointrecord.Encode(storagewalcheckpointrecord.Record{Phase: phase, Epoch: epoch})
	mustPage(t, err)
	page := make([]byte, int(checkpoint.BlocksPerPage*checkpoint.Geometry.BytesPerBlock))
	copy(page, frame)
	pager, err := storagepageio.Open(device, checkpoint)
	mustPage(t, err)
	_, err = pager.WritePage(0, page)
	mustPage(t, err)
	mustPage(t, pager.Flush())
}

func pageIDs(count int64) []int64 {
	ids := make([]int64, int(count))
	for i := range ids {
		ids[i] = int64(i)
	}
	return ids
}

func pagesFor(t *testing.T, device blockdevicecontract.Device, data storagepagelayout.Layout, ids ...int64) map[int64][]byte {
	t.Helper()
	pager, err := storagepageio.Open(device, data)
	mustPage(t, err)
	pages := make(map[int64][]byte, len(ids))
	for _, id := range ids {
		b, e := pager.ReadPage(id)
		mustPage(t, e)
		pages[id] = b
	}
	return pages
}

func verifyRestart(t *testing.T, base *memoryblockdevice.Memory, data, checkpoint storagepagelayout.Layout) {
	t.Helper()
	restarted, err := base.Restart()
	mustPage(t, err)
	log, _, _ := layouts(data.Geometry)
	if _, err := storagewalreopen.Reopen(restarted, log, data, checkpoint); err != nil {
		t.Fatalf("Ready reopen: %v", err)
	}
	pages := pagesFor(t, restarted, data, 0, 1)
	if _, err := storagebplusimagevalidation.Validate(0, pages[0], map[int64][]byte{1: pages[1]}); err != nil {
		t.Fatalf("restarted image invalid: %v", err)
	}
	for _, item := range []struct {
		key     string
		present bool
		value   string
	}{{"a", true, "A"}, {"m", false, ""}, {"z", true, "Z"}, {"missing", false, ""}} {
		value, present, e := storagebpluspointtraversal.Lookup(restarted, data, 1, []byte(item.key))
		if e != nil || present != item.present || string(value) != item.value {
			t.Fatalf("restart lookup %q=(%q,%v,%v)", item.key, value, present, e)
		}
	}
	entries, err := storagebplusleafchainscan.Scan(restarted, data, 1, 8)
	if err != nil || len(entries) != 2 || string(entries[0].Key) != "a" || string(entries[1].Key) != "z" {
		t.Fatalf("restart scan=%+v err=%v", entries, err)
	}
	cp := pagesFor(t, restarted, checkpoint, 0, 1)
	frame, err := storagewalcheckpointrecord.Encode(storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: epoch})
	mustPage(t, err)
	if !bytes.Equal(cp[0][:len(frame)], frame) {
		t.Fatal("checkpoint changed while deleting")
	}
}

func TestDeleteCommitsOneImageAndReturnsExactReadyReceipt(t *testing.T) {
	base, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
	before, err := base.Restart()
	mustPage(t, err)
	// Independently obtain the one expected leaf image, then call the admitted lower commit.
	leaf := mustLeaf(t, storagebplusleafpage.NoNextPage, storagebplusleafpage.Entry{Key: []byte("a"), Value: []byte("A")}, storagebplusleafpage.Entry{Key: []byte("z"), Value: []byte("Z")})
	lower, err := storagewalreadycommit.Commit(before, log, data, checkpoint, epoch, txID, []storagewalpreparecommit.PageImage{{PageID: 1, Image: leaf}})
	mustPage(t, err)
	device := &observedDevice{base: base}
	got, err := Delete(device, log, data, checkpoint, epoch, txID, catalogID, []byte("m"))
	if err != nil || !got.PlannedRemoval || !reflect.DeepEqual(got.Commit, lower) {
		t.Fatalf("Delete=(%+v,%v) lower=%+v", got, err, lower)
	}
	if got.Commit.Commit.Data.AcknowledgedWrites != 1 || got.Commit.Commit.Data.Interrupted {
		t.Fatalf("data receipt=%+v", got.Commit.Commit.Data)
	}
	verifyRestart(t, base, data, checkpoint)
	if device.writes == 0 || device.flushes == 0 {
		t.Fatalf("commit effects writes/flushes=%d/%d", device.writes, device.flushes)
	}
	// A deeper routed tree is also covered by the existing capture/plan layers; this test
	// pins the actual transaction image and restart semantics for the root-leaf case.
}

func TestMissNoWALPublication(t *testing.T) {
	base, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
	d := &observedDevice{base: base}
	got, err := Delete(d, log, data, checkpoint, epoch, txID, catalogID, []byte("q"))
	if err != nil || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("miss=(%+v,%v)", got, err)
	}
	if d.writes != 0 || d.flushes != 0 {
		t.Fatalf("miss effects writes/flushes=%d/%d", d.writes, d.flushes)
	}
	for _, block := range d.readBlocks {
		if block >= log.FirstBlock && block < log.FirstBlock+log.PageCount*log.BlocksPerPage || block >= checkpoint.FirstBlock {
			t.Fatalf("miss read WAL/checkpoint block %d", block)
		}
	}
	verifyOld(t, base, data)
	// Even a damaged WAL and an invalid epoch remain irrelevant to an absent-key no-op.
	logPager, err := storagepageio.Open(base, log)
	mustPage(t, err)
	badLog := make([]byte, int(log.BlocksPerPage*log.Geometry.BytesPerBlock))
	badLog[0] = 0xff
	_, err = logPager.WritePage(0, badLog)
	mustPage(t, err)
	mustPage(t, logPager.Flush())
	beforeReads := len(d.readBlocks)
	invalidEpoch, err := Delete(d, log, data, checkpoint, 0, txID, catalogID, []byte("q"))
	if err != nil || !reflect.DeepEqual(invalidEpoch, Result{}) || d.writes != 0 || d.flushes != 0 {
		t.Fatalf("miss unexpectedly authorized/validated epoch: result=%+v err=%v", invalidEpoch, err)
	}
	for _, block := range d.readBlocks[beforeReads:] {
		if block >= log.FirstBlock || block >= checkpoint.FirstBlock {
			t.Fatalf("missing-key call read unused WAL/checkpoint block %d", block)
		}
	}
}

func verifyOld(t *testing.T, base *memoryblockdevice.Memory, data storagepagelayout.Layout) {
	t.Helper()
	restarted, err := base.Restart()
	mustPage(t, err)
	value, present, err := storagebpluspointtraversal.Lookup(restarted, data, 1, []byte("m"))
	if err != nil || !present || string(value) != "M" {
		t.Fatalf("old key=(%q,%v,%v)", value, present, err)
	}
}

func TestCheckpointRefusalOccursAfterPlanButBeforeCommit(t *testing.T) {
	for _, phase := range []storagewalcheckpointrecord.Phase{storagewalcheckpointrecord.Ready, storagewalcheckpointrecord.Resetting} {
		t.Run(map[storagewalcheckpointrecord.Phase]string{storagewalcheckpointrecord.Ready: "wrong epoch", storagewalcheckpointrecord.Resetting: "resetting"}[phase], func(t *testing.T) {
			base, log, data, checkpoint := seed(t, phase)
			d := &observedDevice{base: base}
			requested := epoch
			if phase == storagewalcheckpointrecord.Ready {
				requested++
			}
			got, err := Delete(d, log, data, checkpoint, requested, txID, catalogID, []byte("m"))
			wantErr := storagewalreadycommit.ErrCheckpointResetting
			if phase == storagewalcheckpointrecord.Ready {
				wantErr = storagewalreadycommit.ErrCheckpointEpoch
			}
			if err != wantErr || !got.PlannedRemoval || !reflect.DeepEqual(got.Commit, storagewalreadycommit.Result{}) {
				t.Fatalf("refusal=(%+v,%v)", got, err)
			}
			if d.writes != 0 || d.flushes != 0 {
				t.Fatalf("refusal effects=%d/%d", d.writes, d.flushes)
			}
			verifyOld(t, base, data)
		})
	}
	base, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
	d := &observedDevice{base: base}
	got, err := Delete(d, log, data, checkpoint, 0, txID, catalogID, []byte("m"))
	if err != storagewalreadycommit.ErrInvalidEpoch || !got.PlannedRemoval || !reflect.DeepEqual(got.Commit, storagewalreadycommit.Result{}) || d.writes != 0 || d.flushes != 0 {
		t.Fatalf("invalid epoch result=%+v err=%v effects=%d/%d", got, err, d.writes, d.flushes)
	}
}

func TestRouteRefusalPrecedesCommitAndPreservesExactError(t *testing.T) {
	base, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
	pager, err := storagepageio.Open(base, data)
	mustPage(t, err)
	root, err := storagebplusinternalpage.Encode(pageWidth, storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 3}}})
	mustPage(t, err)
	_, err = pager.WritePage(1, root)
	mustPage(t, err)
	_, err = pager.WritePage(2, mustLeaf(t, 3, storagebplusleafpage.Entry{Key: []byte("a"), Value: []byte("A")}))
	mustPage(t, err)
	_, err = pager.WritePage(3, mustLeaf(t, storagebplusleafpage.NoNextPage, storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")}))
	mustPage(t, err)
	mustPage(t, pager.Flush())
	// A page-I/O error from route capture is returned unchanged and cannot reach WAL.
	device := &observedDevice{base: base, failRead: true}
	got, err := Delete(device, log, data, checkpoint, epoch, txID, catalogID, []byte("m"))
	if err == nil || !reflect.DeepEqual(got, Result{}) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("read refusal=(%+v,%v) writes/flushes=%d/%d", got, err, device.writes, device.flushes)
	}
}

func TestCapturedCanonicalOutOfRangeLeafIsRejectedBeforeWAL(t *testing.T) {
	base, log, data, checkpoint := seedDeep(t)
	pager, err := storagepageio.Open(base, data)
	mustPage(t, err)
	wrongRange := mustLeaf(t, storagebplusleafpage.NoNextPage,
		storagebplusleafpage.Entry{Key: []byte("b"), Value: []byte("B")},
		storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")})
	_, err = pager.WritePage(3, wrongRange)
	mustPage(t, err)
	mustPage(t, pager.Flush())
	// The I/O capture accepts a canonical selected leaf; the delete planner's
	// stricter update-path admission catches its out-of-range existing key.
	if _, err := storagebpluscataloglookup.CapturePath(base, data, catalogID, []byte("m")); err != nil {
		t.Fatalf("capture should reach canonical leaf: %v", err)
	}
	d := &observedDevice{base: base}
	got, err := Delete(d, log, data, checkpoint, epoch, txID, catalogID, []byte("m"))
	if err != storagebpluspathadmission.ErrPathRange || !reflect.DeepEqual(got, Result{}) || d.writes != 0 || d.flushes != 0 {
		t.Fatalf("out-of-range plan=(%+v,%v) effects=%d/%d", got, err, d.writes, d.flushes)
	}
}

func TestCorruptCatalogAndLeafRefusalsArePreservedBeforeWAL(t *testing.T) {
	for _, target := range []string{"catalog", "leaf"} {
		t.Run(target, func(t *testing.T) {
			base, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
			pager, err := storagepageio.Open(base, data)
			mustPage(t, err)
			bad := make([]byte, int(pageWidth))
			for i := range bad {
				bad[i] = 0xff
			}
			page := int64(0)
			if target == "leaf" {
				page = 1
			}
			_, err = pager.WritePage(page, bad)
			mustPage(t, err)
			mustPage(t, pager.Flush())
			d := &observedDevice{base: base}
			got, callErr := Delete(d, log, data, checkpoint, epoch, txID, catalogID, []byte("m"))
			if !reflect.DeepEqual(got, Result{}) || callErr == nil || d.writes != 0 || d.flushes != 0 {
				t.Fatalf("corrupt %s=(%+v,%v) effects=%d/%d", target, got, callErr, d.writes, d.flushes)
			}
			if target == "catalog" && !errors.Is(callErr, storagebplusrootpage.ErrRootPadding) {
				t.Fatalf("catalog error identity=%v", callErr)
			}
		})
	}
	base, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
	pager, err := storagepageio.Open(base, data)
	mustPage(t, err)
	blank, err := storagebplusrootpage.Encode(pageWidth, 0)
	mustPage(t, err)
	for i := range blank {
		blank[i] = 0
	}
	_, err = pager.WritePage(0, blank)
	mustPage(t, err)
	mustPage(t, pager.Flush())
	d := &observedDevice{base: base}
	got, err := Delete(d, log, data, checkpoint, epoch, txID, catalogID, []byte("m"))
	if err != storagebpluscataloglookup.ErrVacantCatalog || !reflect.DeepEqual(got, Result{}) || d.writes != 0 || d.flushes != 0 {
		t.Fatalf("vacant=(%+v,%v) effects=%d/%d", got, err, d.writes, d.flushes)
	}
}

func TestEveryWALWriteAndBarrierCutReopensToOldOrNewWholeTree(t *testing.T) {
	base, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
	baseline := &observedDevice{base: base}
	result, err := Delete(baseline, log, data, checkpoint, epoch, txID, catalogID, []byte("m"))
	if err != nil || !result.PlannedRemoval {
		t.Fatalf("baseline=(%+v,%v)", result, err)
	}
	writes, flushes := baseline.writes, baseline.flushes
	if writes == 0 || flushes == 0 {
		t.Fatalf("baseline counts=%d/%d", writes, flushes)
	}
	for _, kind := range []string{"write", "flush"} {
		count := writes
		if kind == "flush" {
			count = flushes
		}
		for n := 1; n <= count; n++ {
			for _, after := range []bool{false, true} {
				t.Run(fmtCut(kind, n, after), func(t *testing.T) {
					device, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
					cut := &observedDevice{base: device, after: after}
					if kind == "write" {
						cut.failWrite = n
					} else {
						cut.failFlush = n
					}
					got, err := Delete(cut, log, data, checkpoint, epoch, txID, catalogID, []byte("m"))
					if !got.PlannedRemoval || err != errCut {
						t.Fatalf("cut=%+v err=%v", got, err)
					}
					// A cut may leave the acknowledged deletion durable or the old tree. Restart
					// must never expose a partial page or a tree that fails global validation.
					fresh, e := device.Restart()
					mustPage(t, e)
					pages := pagesFor(t, fresh, data, 0, 1)
					if _, e := storagebplusimagevalidation.Validate(0, pages[0], map[int64][]byte{1: pages[1]}); e != nil {
						t.Fatalf("cut produced invalid image: %v", e)
					}
					v, present, e := storagebpluspointtraversal.Lookup(fresh, data, 1, []byte("m"))
					if e != nil || (present && string(v) != "M") || (!present && len(v) != 0) {
						t.Fatalf("cut lookup=(%q,%v,%v)", v, present, e)
					}
					if present {
						scan, e := storagebplusleafchainscan.Scan(fresh, data, 1, 8)
						if e != nil || len(scan) != 3 {
							t.Fatalf("old scan=%+v err=%v", scan, e)
						}
					} else {
						verifyRestart(t, device, data, checkpoint)
					}
					if kind == "write" && (cut.writes != n || cut.flushes > flushes) {
						t.Fatalf("write cut continued: writes=%d flushes=%d", cut.writes, cut.flushes)
					}
					if kind == "flush" && (cut.flushes != n || cut.writes > writes) {
						t.Fatalf("flush cut continued: writes=%d flushes=%d", cut.writes, cut.flushes)
					}
				})
			}
		}
	}
}

func fmtCut(kind string, n int, after bool) string {
	state := "before"
	if after {
		state = "after"
	}
	return fmt.Sprintf("%s-%s-%03d", kind, state, n)
}

func TestMissNoWALPublicationMutantWitness(t *testing.T) { TestMissNoWALPublication(t) }
func TestPlannedImageReachesWALMutantWitness(t *testing.T) {
	TestDeleteCommitsOneImageAndReturnsExactReadyReceipt(t)
}

func TestDeepDeleteAtLowerFenceCommitsAndScans(t *testing.T) {
	base, log, data, checkpoint := seedDeep(t)
	d := &observedDevice{base: base}
	result, err := Delete(d, log, data, checkpoint, epoch, txID, catalogID, []byte("m"))
	if err != nil || !result.PlannedRemoval || result.Commit.Commit.Data.AcknowledgedWrites != 1 {
		t.Fatalf("deep Delete=(%+v,%v)", result, err)
	}
	fresh, err := base.Restart()
	mustPage(t, err)
	pages := pagesFor(t, fresh, data, 0, 1, 2, 3)
	if _, err := storagebplusimagevalidation.Validate(0, pages[0], map[int64][]byte{1: pages[1], 2: pages[2], 3: pages[3]}); err != nil {
		t.Fatalf("deep image invalid: %v", err)
	}
	value, present, err := storagebpluspointtraversal.Lookup(fresh, data, 1, []byte("m"))
	if err != nil || present || len(value) != 0 {
		t.Fatalf("deleted lower-fence lookup=(%q,%v,%v)", value, present, err)
	}
	entries, err := storagebplusleafchainscan.Scan(fresh, data, 2, 8)
	if err != nil || len(entries) != 2 || string(entries[0].Key) != "a" || string(entries[1].Key) != "z" {
		t.Fatalf("deep scan=%+v err=%v", entries, err)
	}
}

func TestDamagedWALTailIsPreservedBeforeReplay(t *testing.T) {
	base, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
	pager, err := storagepageio.Open(base, log)
	mustPage(t, err)
	bad := make([]byte, int(log.BlocksPerPage*log.Geometry.BytesPerBlock))
	bad[0] = 0xff
	_, err = pager.WritePage(0, bad)
	mustPage(t, err)
	mustPage(t, pager.Flush())
	d := &observedDevice{base: base}
	got, err := Delete(d, log, data, checkpoint, epoch, txID, catalogID, []byte("m"))
	var damaged *storagewalappend.DamagedTailError
	if !got.PlannedRemoval || !errors.As(err, &damaged) || d.writes != 0 || d.flushes != 0 {
		t.Fatalf("damaged tail=(%+v,%v) writes/flushes=%d/%d", got, err, d.writes, d.flushes)
	}
}

func FuzzDeleteTransactionAgainstKeyModel(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1}, {'m'}, {'q'}, {0xff, 0x00}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 32 {
			t.Skip()
		}
		base, log, data, checkpoint := seed(t, storagewalcheckpointrecord.Ready)
		key := []byte("q")
		if len(input) > 0 && input[0]&1 == 1 {
			key = []byte("m")
		}
		before := &observedDevice{base: base}
		result, err := Delete(before, log, data, checkpoint, epoch, txID, catalogID, key)
		if err != nil {
			t.Fatal(err)
		}
		deleted := bytes.Equal(key, []byte("m"))
		if result.PlannedRemoval != deleted {
			t.Fatalf("key %q planned=%v want=%v", key, result.PlannedRemoval, deleted)
		}
		if !deleted && (before.writes != 0 || before.flushes != 0 || !reflect.DeepEqual(result, Result{})) {
			t.Fatalf("miss emitted effects/result: %+v %d/%d", result, before.writes, before.flushes)
		}
		fresh, err := base.Restart()
		mustPage(t, err)
		value, present, err := storagebpluspointtraversal.Lookup(fresh, data, 1, []byte("m"))
		if err != nil || present == deleted || (present && string(value) != "M") {
			t.Fatalf("model restart=(%q,%v,%v), deleted=%v", value, present, err, deleted)
		}
	})
}

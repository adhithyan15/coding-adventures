package storagebplusdevicevalidation

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-block-device"
	hddwritebackcache "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebplusimagevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

const testPageWidth int64 = 64

type traceDevice struct {
	geometry     blockdevicecontract.Geometry
	blocks       map[int64][]byte
	reads        []int64
	writes       []int64
	flushes      int
	failBlock    int64
	failure      error
	shortBlock   int64
	shortEnabled bool
}

func (device *traceDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }
func (device *traceDevice) ReadBlock(block int64) ([]byte, error) {
	device.reads = append(device.reads, block)
	if block == device.failBlock && device.failure != nil {
		return nil, device.failure
	}
	if block == device.shortBlock && device.shortEnabled {
		return []byte{0}, nil
	}
	return append([]byte(nil), device.blocks[block]...), nil
}
func (device *traceDevice) WriteBlock(block int64, data []byte) error {
	device.writes = append(device.writes, block)
	device.blocks[block] = append([]byte(nil), data...)
	return nil
}
func (device *traceDevice) Flush() error { device.flushes++; return nil }

type encodedTree struct {
	catalog []byte
	pages   map[int64][]byte
	report  storagebplusimagevalidation.Report
}

func makeTree(t *testing.T, width int64, deep bool) encodedTree {
	t.Helper()
	encodeLeaf := func(next int64, key string) []byte {
		page, err := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{
			NextPage: next,
			Entries:  []storagebplusleafpage.Entry{{Key: []byte(key), Value: []byte("v:" + key)}},
		})
		if err != nil {
			t.Fatal(err)
		}
		return page
	}
	encodeInternal := func(left int64, key string, right int64) []byte {
		page, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{
			LeftPage:   left,
			Separators: []storagebplusinternalpage.Separator{{Key: []byte(key), RightPage: right}},
		})
		if err != nil {
			t.Fatal(err)
		}
		return page
	}
	pages := make(map[int64][]byte)
	rootID := int64(1)
	var expected storagebplusimagevalidation.Report
	if deep {
		pages[1] = encodeInternal(2, "m", 3)
		pages[2] = encodeInternal(4, "g", 5)
		pages[3] = encodeInternal(6, "t", 7)
		pages[4] = encodeLeaf(5, "a")
		pages[5] = encodeLeaf(6, "h")
		pages[6] = encodeLeaf(7, "n")
		pages[7] = encodeLeaf(storagebplusleafpage.NoNextPage, "z")
		expected = storagebplusimagevalidation.Report{RootID: rootID, Height: 3, Pages: 7, Leaves: 4}
	} else {
		pages[1] = encodeInternal(2, "m", 3)
		pages[2] = encodeLeaf(3, "a")
		pages[3] = encodeLeaf(storagebplusleafpage.NoNextPage, "z")
		expected = storagebplusimagevalidation.Report{RootID: rootID, Height: 2, Pages: 3, Leaves: 2}
	}
	catalog, err := storagebplusrootpage.Encode(width, rootID)
	if err != nil {
		t.Fatal(err)
	}
	return encodedTree{catalog: catalog, pages: pages, report: expected}
}

func placePages(t *testing.T, device *traceDevice, layout storagepagelayout.Layout, tree encodedTree) {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	all := make(map[int64][]byte, len(tree.pages)+1)
	all[0] = tree.catalog
	for id, page := range tree.pages {
		all[id] = page
	}
	for id, page := range all {
		if _, err := pager.WritePage(id, page); err != nil {
			t.Fatalf("place page %d: %v", id, err)
		}
	}
	device.writes = nil
}

func expectedBlockTrace(layout storagepagelayout.Layout, pages ...int64) []int64 {
	var blocks []int64
	for _, page := range pages {
		first := layout.FirstBlock + page*layout.BlocksPerPage
		for offset := int64(0); offset < layout.BlocksPerPage; offset++ {
			blocks = append(blocks, first+offset)
		}
	}
	return blocks
}

func TestValidateFollowsExactDeviceDFSAtNonzeroOffset(t *testing.T) {
	layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 18, BytesPerBlock: 32}, FirstBlock: 2, PageCount: 8, BlocksPerPage: 2}
	device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: -1}
	tree := makeTree(t, testPageWidth, true)
	placePages(t, device, layout, tree)
	got, err := Validate(device, layout, 0)
	wantPages := []int64{0, 1, 2, 4, 5, 3, 6, 7}
	wantBlocks := expectedBlockTrace(layout, wantPages...)
	if err != nil || got != tree.report {
		t.Fatalf("Validate=(%+v,%v), want %+v", got, err, tree.report)
	}
	if !reflect.DeepEqual(device.reads, wantBlocks) {
		t.Fatalf("block trace=%v, want left-to-right DFS %v", device.reads, wantBlocks)
	}
	if len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("validation emitted writes=%v flushes=%d", device.writes, device.flushes)
	}
}

func TestValidateStopsAtEachDeviceReadFailureAndShortBlock(t *testing.T) {
	layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 18, BytesPerBlock: 32}, FirstBlock: 2, PageCount: 8, BlocksPerPage: 2}
	tree := makeTree(t, testPageWidth, true)
	ordered := expectedBlockTrace(layout, 0, 1, 2, 4, 5, 3, 6, 7)
	for index, failedBlock := range ordered {
		t.Run(fmt.Sprintf("read-error-%02d", index), func(t *testing.T) {
			failure := errors.New("injected block read")
			device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: failedBlock, failure: failure, shortBlock: -1}
			placePages(t, device, layout, tree)
			device.reads = nil
			got, err := Validate(device, layout, 0)
			if got != (storagebplusimagevalidation.Report{}) || err != failure {
				t.Fatalf("failure at block %d: report=%+v err=%v", failedBlock, got, err)
			}
			if want := ordered[:index+1]; !reflect.DeepEqual(device.reads, want) {
				t.Fatalf("reads=%v, want failure prefix %v", device.reads, want)
			}
			if len(device.writes) != 0 || device.flushes != 0 {
				t.Fatalf("refusal wrote=%v flushed=%d", device.writes, device.flushes)
			}
		})
		t.Run(fmt.Sprintf("short-block-%02d", index), func(t *testing.T) {
			device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: failedBlock, shortEnabled: true}
			placePages(t, device, layout, tree)
			device.reads = nil
			got, err := Validate(device, layout, 0)
			if got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storagepageio.ErrBlockWidthMismatch) {
				t.Fatalf("short block %d: report=%+v err=%v", failedBlock, got, err)
			}
			if want := ordered[:index+1]; !reflect.DeepEqual(device.reads, want) {
				t.Fatalf("reads=%v, want short-block prefix %v", device.reads, want)
			}
		})
	}
}

func TestValidateStructuralFailurePrecedesLaterIO(t *testing.T) {
	layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 18, BytesPerBlock: 32}, FirstBlock: 2, PageCount: 8, BlocksPerPage: 2}
	tree := makeTree(t, testPageWidth, true)
	tree.pages[1][0] = 'X'
	device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: 6, failure: errors.New("later block failure"), shortBlock: -1}
	placePages(t, device, layout, tree)
	device.reads = nil
	got, err := Validate(device, layout, 0)
	if got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storageslottedpage.ErrPageMagic) {
		t.Fatalf("corrupt root=(%+v,%v)", got, err)
	}
	if want := expectedBlockTrace(layout, 0, 1); !reflect.DeepEqual(device.reads, want) {
		t.Fatalf("structural failure reads=%v want=%v", device.reads, want)
	}
	if len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("validation wrote=%v flushed=%d", device.writes, device.flushes)
	}
}

func TestValidateRejectsBranchAliasWithoutRepeatingPageRead(t *testing.T) {
	layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 18, BytesPerBlock: 32}, FirstBlock: 2, PageCount: 8, BlocksPerPage: 2}
	tree := makeTree(t, testPageWidth, false)
	aliased, err := storagebplusinternalpage.Encode(testPageWidth, storagebplusinternalpage.Internal{
		LeftPage:   2,
		Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 2}},
	})
	if err != nil {
		t.Fatal(err)
	}
	tree.pages[1] = aliased
	device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: -1}
	placePages(t, device, layout, tree)
	device.reads = nil
	got, err := Validate(device, layout, 0)
	if got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storagebplusimagevalidation.ErrTreeAlias) {
		t.Fatalf("alias validation=(%+v,%v)", got, err)
	}
	if want := expectedBlockTrace(layout, 0, 1, 2); !reflect.DeepEqual(device.reads, want) {
		t.Fatalf("alias block trace=%v want=%v", device.reads, want)
	}
	if len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("alias validation wrote=%v flushed=%d", device.writes, device.flushes)
	}
}

func TestValidateRejectsCorruptPaddingBeforeLaterIO(t *testing.T) {
	layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 18, BytesPerBlock: 32}, FirstBlock: 2, PageCount: 8, BlocksPerPage: 2}
	tree := makeTree(t, testPageWidth, true)
	tree.pages[1][28] = 1
	device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: 6, failure: errors.New("later child failure"), shortBlock: -1}
	placePages(t, device, layout, tree)
	device.reads = nil
	got, err := Validate(device, layout, 0)
	if got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storageslottedpage.ErrPageGap) {
		t.Fatalf("nonzero root padding=(%+v,%v)", got, err)
	}
	if want := expectedBlockTrace(layout, 0, 1); !reflect.DeepEqual(device.reads, want) {
		t.Fatalf("corrupt padding read later page: got=%v want=%v", device.reads, want)
	}
}

func TestValidateDeviceDepthBoundaryAtSixtyFourPages(t *testing.T) {
	const blocksPerPage = int64(64)
	makeChain := func(treePages int64) (storagepagelayout.Layout, *traceDevice, encodedTree) {
		pageCount := treePages + 1
		geometry := blockdevicecontract.Geometry{BlockCount: pageCount * blocksPerPage, BytesPerBlock: 1}
		layout := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: pageCount, BlocksPerPage: blocksPerPage}
		pages := make(map[int64][]byte, treePages)
		for id := int64(1); id < treePages; id++ {
			page, err := storagebplusinternalpage.Encode(testPageWidth, storagebplusinternalpage.Internal{LeftPage: id + 1})
			if err != nil {
				t.Fatal(err)
			}
			pages[id] = page
		}
		pages[treePages], _ = storagebplusleafpage.Encode(testPageWidth, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
		catalog, err := storagebplusrootpage.Encode(testPageWidth, 1)
		if err != nil {
			t.Fatal(err)
		}
		tree := encodedTree{catalog: catalog, pages: pages, report: storagebplusimagevalidation.Report{RootID: 1, Height: int(treePages), Pages: int(treePages), Leaves: 1}}
		device := &traceDevice{geometry: geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: -1}
		placePages(t, device, layout, tree)
		device.reads = nil
		return layout, device, tree
	}
	layout, device, tree := makeChain(64)
	got, err := Validate(device, layout, 0)
	if err != nil || got != tree.report {
		t.Fatalf("64-page chain=(%+v,%v), want %+v", got, err, tree.report)
	}
	if want := expectedBlockTrace(layout, append([]int64{0}, sequence(1, 64)...)...); !reflect.DeepEqual(device.reads, want) {
		t.Fatalf("64-page reads=%d want %d", len(device.reads), len(want))
	}
	layout, device, _ = makeChain(65)
	got, err = Validate(device, layout, 0)
	if got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storagebplusimagevalidation.ErrTreeDepth) {
		t.Fatalf("65-page chain=(%+v,%v)", got, err)
	}
	if want := expectedBlockTrace(layout, append([]int64{0}, sequence(1, 64)...)...); !reflect.DeepEqual(device.reads, want) {
		t.Fatalf("depth refusal read %d blocks, want %d", len(device.reads), len(want))
	}
}

func sequence(first, last int64) []int64 {
	values := make([]int64, 0, last-first+1)
	for value := first; value <= last; value++ {
		values = append(values, value)
	}
	return values
}

func TestValidatePreservesLayoutAndCatalogPageErrors(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 8, BytesPerBlock: 8}
	device := &traceDevice{geometry: geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: -1}
	validLayout := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 4, BlocksPerPage: 1}
	if got, err := Validate(device, validLayout, 4); got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storagepagelayout.ErrInvalidPage) {
		t.Fatalf("catalog page outside reservation=(%+v,%v)", got, err)
	}
	if len(device.reads) != 0 {
		t.Fatalf("invalid catalog page read blocks %v", device.reads)
	}
	invalid := validLayout
	invalid.FirstBlock = 8
	if got, err := Validate(device, invalid, 0); got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storagepagelayout.ErrInvalidLayout) {
		t.Fatalf("invalid layout=(%+v,%v)", got, err)
	}
	mismatch := validLayout
	mismatch.Geometry.BytesPerBlock = 16
	if got, err := Validate(device, mismatch, 0); got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storagepageio.ErrGeometryMismatch) {
		t.Fatalf("geometry mismatch=(%+v,%v)", got, err)
	}
	var nilDevice blockdevicecontract.Device
	if got, err := Validate(nilDevice, validLayout, 0); got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storagepageio.ErrInvalidDevice) {
		t.Fatalf("nil device=(%+v,%v)", got, err)
	}
	if len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("refused validation wrote=%v flushed=%d", device.writes, device.flushes)
	}
}

func TestVacantCatalogReadsOnlyCatalogPage(t *testing.T) {
	layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 34, BytesPerBlock: 8}, FirstBlock: 2, PageCount: 4, BlocksPerPage: 8}
	device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: -1}
	blank := make([]byte, testPageWidth)
	for block := int64(0); block < layout.BlocksPerPage; block++ {
		start := block * layout.Geometry.BytesPerBlock
		device.blocks[layout.FirstBlock+block] = append([]byte(nil), blank[start:start+layout.Geometry.BytesPerBlock]...)
	}
	device.writes = nil
	got, err := Validate(device, layout, 0)
	if err != nil || got != (storagebplusimagevalidation.Report{}) {
		t.Fatalf("vacant result=(%+v,%v)", got, err)
	}
	if want := expectedBlockTrace(layout, 0); !reflect.DeepEqual(device.reads, want) {
		t.Fatalf("vacant reads=%v, want only catalog %v", device.reads, want)
	}
	if len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("vacant validation wrote=%v flushed=%d", device.writes, device.flushes)
	}
}

func writeTree(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout, tree encodedTree) {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := pager.WritePage(0, tree.catalog); err != nil {
		t.Fatal(err)
	}
	for id, page := range tree.pages {
		if _, err := pager.WritePage(id, page); err != nil {
			t.Fatal(err)
		}
	}
	if err := pager.Flush(); err != nil {
		t.Fatal(err)
	}
}

func TestReopenedMemoryAndFixedHDDValidateTheSameImage(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 32, BytesPerBlock: 8}
	layout := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 4, BlocksPerPage: 8}
	tree := makeTree(t, testPageWidth, false)
	memory, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	hdd := hddblockdevice.New()
	writeTree(t, memory, layout, tree)
	writeTree(t, hdd, layout, tree)
	memoryRestart, err := memory.Restart()
	if err != nil {
		t.Fatal(err)
	}
	hddRestart, err := hdd.Restart()
	if err != nil {
		t.Fatal(err)
	}
	for name, device := range map[string]blockdevicecontract.Device{"memory": memoryRestart, "HDD": hddRestart} {
		got, err := Validate(device, layout, 0)
		if err != nil || got != tree.report {
			t.Fatalf("%s restarted validation=(%+v,%v), want %+v", name, got, err, tree.report)
		}
	}
}

func TestFixedHDDRestartValidatesTreesAfterCrashCuts(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 32, BytesPerBlock: 8}
	layout := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 4, BlocksPerPage: 8}
	tree := makeTree(t, testPageWidth, false)
	hdd := hddblockdevice.New()
	writeTree(t, hdd, layout, tree)
	pager, err := storagepageio.Open(hdd, layout)
	if err != nil {
		t.Fatal(err)
	}
	oldLeft, err := pager.ReadPage(2)
	if err != nil {
		t.Fatal(err)
	}
	oldRight, err := pager.ReadPage(3)
	if err != nil {
		t.Fatal(err)
	}
	newLeft, err := storagebplusleafpage.Encode(testPageWidth, storagebplusleafpage.Leaf{
		NextPage: 3,
		Entries:  []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("new-left")}},
	})
	if err != nil {
		t.Fatal(err)
	}
	newRight, err := storagebplusleafpage.Encode(testPageWidth, storagebplusleafpage.Leaf{
		NextPage: storagebplusleafpage.NoNextPage,
		Entries:  []storagebplusleafpage.Entry{{Key: []byte("z"), Value: []byte("new-right")}},
	})
	if err != nil {
		t.Fatal(err)
	}
	writeLeaves := func() {
		t.Helper()
		if _, err := pager.WritePage(2, newLeft); err != nil {
			t.Fatal(err)
		}
		if _, err := pager.WritePage(3, newRight); err != nil {
			t.Fatal(err)
		}
	}
	reopened := func(name string, wantLeft, wantRight []byte) {
		t.Helper()
		restart, err := hdd.Restart()
		if err != nil {
			t.Fatal(err)
		}
		reader, err := storagepageio.Open(restart, layout)
		if err != nil {
			t.Fatal(err)
		}
		got, err := Validate(restart, layout, 0)
		if err != nil || got != tree.report {
			t.Fatalf("%s restarted validation=(%+v,%v)", name, got, err)
		}
		left, err := reader.ReadPage(2)
		if err != nil || !bytes.Equal(left, wantLeft) {
			t.Fatalf("%s left page mismatch err=%v", name, err)
		}
		right, err := reader.ReadPage(3)
		if err != nil || !bytes.Equal(right, wantRight) {
			t.Fatalf("%s right page mismatch err=%v", name, err)
		}
	}
	writeLeaves()
	if _, err := hdd.FlushWithCut(hddwritebackcache.BarrierCut{Kind: hddwritebackcache.BeforeFirstSector}); err != nil {
		t.Fatal(err)
	}
	reopened("before-first-sector", oldLeft, oldRight)
	writeLeaves()
	if _, err := hdd.FlushWithCut(hddwritebackcache.BarrierCut{Kind: hddwritebackcache.AfterAllMedia}); err != nil {
		t.Fatal(err)
	}
	reopened("all-media-lost-ack", newLeft, newRight)
}

func TestCatalogRoutingMutantWitness(t *testing.T) {
	layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 18, BytesPerBlock: 32}, FirstBlock: 2, PageCount: 8, BlocksPerPage: 2}
	device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: -1}
	tree := makeTree(t, testPageWidth, true)
	placePages(t, device, layout, tree)
	got, err := Validate(device, layout, 0)
	if err != nil || got != tree.report {
		t.Fatalf("catalog routing witness: report=%+v err=%v", got, err)
	}
}

func TestLeafValidationMutantWitness(t *testing.T) {
	layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 8, BytesPerBlock: 64}, FirstBlock: 0, PageCount: 4, BlocksPerPage: 1}
	device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: -1}
	tree := makeTree(t, testPageWidth, false)
	for pageID, image := range tree.pages {
		if pageID == 2 {
			var err error
			image, err = storageslottedpage.Encode(testPageWidth, []storageslottedpage.Slot{{Live: true, Data: []byte("DBBL")}})
			if err != nil {
				t.Fatal(err)
			}
		}
		device.blocks[pageID] = append([]byte(nil), image...)
	}
	device.blocks[0] = tree.catalog
	got, err := Validate(device, layout, 0)
	if got != (storagebplusimagevalidation.Report{}) || !errors.Is(err, storagebplusleafpage.ErrLeafHeader) {
		t.Fatalf("leaf validation witness: report=%+v err=%v", got, err)
	}
}

func FuzzValidateDeviceImage(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 2}, {0xff, 0x80, 0x11}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			t.Skip()
		}
		layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 18, BytesPerBlock: 32}, FirstBlock: 2, PageCount: 8, BlocksPerPage: 2}
		tree := makeTree(t, testPageWidth, true)
		device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: -1}
		placePages(t, device, layout, tree)
		if len(input) > 0 {
			page := int64(input[0] % 8)
			if page != 0 {
				block := layout.FirstBlock + page*layout.BlocksPerPage
				if input[0]&1 != 0 {
					device.blocks[block][0] ^= input[0]
				} else if page == 4 || page == 5 || page == 6 || page == 7 {
					device.blocks[block][20] ^= input[0]
				}
			}
		}
		got, err := Validate(device, layout, 0)
		if err == nil {
			if got != tree.report {
				t.Fatalf("valid report=%+v want=%+v", got, tree.report)
			}
		} else if got != (storagebplusimagevalidation.Report{}) {
			t.Fatalf("refused report=%+v, want zero; err=%v", got, err)
		}
		if len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("read-only validator emitted writes=%v flushes=%d", device.writes, device.flushes)
		}
	})
}

func TestPageBytesAreStableDuringValidation(t *testing.T) {
	layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 18, BytesPerBlock: 32}, FirstBlock: 2, PageCount: 8, BlocksPerPage: 2}
	tree := makeTree(t, testPageWidth, true)
	device := &traceDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failBlock: -1, shortBlock: -1}
	placePages(t, device, layout, tree)
	before := make(map[int64][]byte, len(device.blocks))
	for id, page := range device.blocks {
		before[id] = append([]byte(nil), page...)
	}
	if got, err := Validate(device, layout, 0); err != nil || got != tree.report {
		t.Fatalf("Validate=(%+v,%v)", got, err)
	}
	for id, page := range before {
		if !bytes.Equal(page, device.blocks[id]) {
			t.Fatalf("validation changed block %d", id)
		}
	}
}

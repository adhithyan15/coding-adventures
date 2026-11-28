package storagebpluscataloglookup

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-block-device"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

type memoryDevice struct {
	geometry  blockdevicecontract.Geometry
	blocks    map[int64][]byte
	reads     []int64
	writes    int
	flushes   int
	failBlock int64
	fail      error
}

func newMemory() *memoryDevice {
	return &memoryDevice{geometry: blockdevicecontract.Geometry{BlockCount: 32, BytesPerBlock: 8}, blocks: map[int64][]byte{}, failBlock: -1}
}
func (d *memoryDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *memoryDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if block == d.failBlock {
		return nil, d.fail
	}
	if b, ok := d.blocks[block]; ok {
		return append([]byte(nil), b...), nil
	}
	return make([]byte, d.geometry.BytesPerBlock), nil
}
func (d *memoryDevice) WriteBlock(block int64, data []byte) error {
	d.writes++
	if err := d.geometry.CheckWrite(block, data); err != nil {
		return err
	}
	d.blocks[block] = append([]byte(nil), data...)
	return nil
}
func (d *memoryDevice) Flush() error { d.flushes++; return nil }

func testLayout() storagepagelayout.Layout {
	return storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 32, BytesPerBlock: 8}, FirstBlock: 0, PageCount: 4, BlocksPerPage: 8}
}

func treePages(t *testing.T) map[int64][]byte {
	t.Helper()
	catalog, err := storagebplusrootpage.Encode(64, 1)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusinternalpage.Encode(64, storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 3}}})
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusleafpage.Encode(64, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("left-a")}}})
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Encode(64, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("m"), Value: []byte("right-m")}}})
	if err != nil {
		t.Fatal(err)
	}
	return map[int64][]byte{0: catalog, 1: root, 2: left, 3: right}
}

func installMemory(t *testing.T, device *memoryDevice, pages map[int64][]byte) {
	installMemoryLayout(t, device, testLayout(), pages)
}

func installMemoryLayout(t *testing.T, device *memoryDevice, layout storagepagelayout.Layout, pages map[int64][]byte) {
	t.Helper()
	for pageID, image := range pages {
		span, err := layout.Span(pageID)
		if err != nil {
			t.Fatal(err)
		}
		for offset := int64(0); offset < span.BlockCount; offset++ {
			start := int(offset * layout.Geometry.BytesPerBlock)
			if err := device.WriteBlock(span.FirstBlock+offset, image[start:start+8]); err != nil {
				t.Fatal(err)
			}
		}
	}
	device.reads = nil
	device.writes = 0
	device.flushes = 0
}

func installBlockDevicePages(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout, pages map[int64][]byte) {
	t.Helper()
	for pageID, image := range pages {
		span, err := layout.Span(pageID)
		if err != nil {
			t.Fatal(err)
		}
		for offset := int64(0); offset < span.BlockCount; offset++ {
			start := int(offset * layout.Geometry.BytesPerBlock)
			if err := device.WriteBlock(span.FirstBlock+offset, image[start:start+int(layout.Geometry.BytesPerBlock)]); err != nil {
				t.Fatal(err)
			}
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
}

func TestLookupUsesPersistedCatalogRoot(t *testing.T) {
	device := newMemory()
	installMemory(t, device, treePages(t))
	value, present, err := Lookup(device, testLayout(), 0, []byte("m"))
	if err != nil || !present || string(value) != "right-m" {
		t.Fatalf("persisted root lookup mismatch: value=%q present=%v err=%v", value, present, err)
	}
	wantReads := []int64{0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 24, 25, 26, 27, 28, 29, 30, 31}
	if !reflect.DeepEqual(device.reads, wantReads) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("wrong lookup effects: reads=%v writes=%d flushes=%d", device.reads, device.writes, device.flushes)
	}
	value[0] = 'X'
	again, present, err := Lookup(device, testLayout(), 0, []byte("m"))
	if err != nil || !present || string(again) != "right-m" {
		t.Fatalf("lookup value was not detached: %q %v %v", again, present, err)
	}
}

func TestCapturePathInternalRoot(t *testing.T) {
	device := newMemory()
	pages := treePages(t)
	installMemory(t, device, pages)
	snapshot, err := CapturePath(device, testLayout(), 0, []byte("m"))
	if err != nil || snapshot.CatalogID != 0 || !bytes.Equal(snapshot.CatalogImage, pages[0]) || len(snapshot.Path.Ancestors) != 1 || snapshot.Path.Ancestors[0].PageID != 1 || snapshot.Path.Ancestors[0].ChildOrdinal != 1 || !bytes.Equal(snapshot.Path.Ancestors[0].Image, pages[1]) || snapshot.Path.LeafID != 3 || !bytes.Equal(snapshot.Path.Leaf, pages[3]) {
		t.Fatalf("catalog path mismatch: snapshot=%+v err=%v", snapshot, err)
	}
	wantReads := []int64{0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 24, 25, 26, 27, 28, 29, 30, 31}
	if !reflect.DeepEqual(device.reads, wantReads) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("capture effects reads=%v writes=%d flushes=%d", device.reads, device.writes, device.flushes)
	}
	snapshot.CatalogImage[0] ^= 0xff
	snapshot.Path.Ancestors[0].Image[0] ^= 0xff
	snapshot.Path.Leaf[0] ^= 0xff
	again, err := CapturePath(device, testLayout(), 0, []byte("m"))
	if err != nil || !bytes.Equal(again.CatalogImage, pages[0]) || !bytes.Equal(again.Path.Ancestors[0].Image, pages[1]) || !bytes.Equal(again.Path.Leaf, pages[3]) {
		t.Fatal("captured catalog/path images are not detached")
	}
}

func TestCapturePathFromLeafRoot(t *testing.T) {
	layout := testLayout()
	device := newMemory()
	catalog, err := storagebplusrootpage.Encode(64, 1)
	if err != nil {
		t.Fatal(err)
	}
	leaf, err := storagebplusleafpage.Encode(64, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	pages := map[int64][]byte{0: catalog, 1: leaf}
	installMemory(t, device, pages)
	snapshot, err := CapturePath(device, layout, 0, []byte("missing"))
	if err != nil || snapshot.CatalogID != 0 || !bytes.Equal(snapshot.CatalogImage, catalog) || snapshot.Path.Ancestors != nil || snapshot.Path.LeafID != 1 || !bytes.Equal(snapshot.Path.Leaf, leaf) {
		t.Fatalf("leaf-root snapshot=%+v err=%v", snapshot, err)
	}
	if !reflect.DeepEqual(device.reads, append([]int64{0, 1, 2, 3, 4, 5, 6, 7}, []int64{8, 9, 10, 11, 12, 13, 14, 15}...)) {
		t.Fatalf("leaf-root capture reads=%v", device.reads)
	}
}

func TestCapturePathMultilevelNonzeroCatalogAndRelativeRootZero(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 48, BytesPerBlock: 8}
	layout := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 6, BlocksPerPage: 8}
	device := &memoryDevice{geometry: geometry, blocks: map[int64][]byte{}, failBlock: -1}
	catalog, err := storagebplusrootpage.Encode(64, 0)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusinternalpage.Encode(64, storagebplusinternalpage.Internal{LeftPage: 1, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 2}}})
	if err != nil {
		t.Fatal(err)
	}
	child, err := storagebplusinternalpage.Encode(64, storagebplusinternalpage.Internal{LeftPage: 3, Separators: []storagebplusinternalpage.Separator{{Key: []byte("t"), RightPage: 4}}})
	if err != nil {
		t.Fatal(err)
	}
	leaf, err := storagebplusleafpage.Encode(64, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("z"), Value: []byte("target")}}})
	if err != nil {
		t.Fatal(err)
	}
	pages := map[int64][]byte{0: root, 2: child, 3: catalog, 4: leaf}
	installMemoryLayout(t, device, layout, pages)
	snapshot, err := CapturePath(device, layout, 3, []byte("z"))
	if err != nil || snapshot.CatalogID != 3 || !bytes.Equal(snapshot.CatalogImage, catalog) || len(snapshot.Path.Ancestors) != 2 || snapshot.Path.Ancestors[0].PageID != 0 || snapshot.Path.Ancestors[0].ChildOrdinal != 1 || !bytes.Equal(snapshot.Path.Ancestors[0].Image, root) || snapshot.Path.Ancestors[1].PageID != 2 || snapshot.Path.Ancestors[1].ChildOrdinal != 1 || !bytes.Equal(snapshot.Path.Ancestors[1].Image, child) || snapshot.Path.LeafID != 4 || !bytes.Equal(snapshot.Path.Leaf, leaf) {
		t.Fatalf("multilevel snapshot=%+v err=%v", snapshot, err)
	}
	wantReads := []int64{24, 25, 26, 27, 28, 29, 30, 31, 0, 1, 2, 3, 4, 5, 6, 7, 16, 17, 18, 19, 20, 21, 22, 23, 32, 33, 34, 35, 36, 37, 38, 39}
	if !reflect.DeepEqual(device.reads, wantReads) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("multilevel effects reads=%v writes=%d flushes=%d", device.reads, device.writes, device.flushes)
	}
}

func TestCapturePathVacancyAndSelfLink(t *testing.T) {
	device := newMemory()
	value, present, err := Lookup(device, testLayout(), 0, nil)
	if err != nil || value != nil || present {
		t.Fatalf("legacy vacancy result=%x/%v err=%v", value, present, err)
	}
	device.reads = nil
	snapshot, err := CapturePath(device, testLayout(), 0, nil)
	if !errors.Is(err, ErrVacantCatalog) || !reflect.DeepEqual(snapshot, Snapshot{}) || !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("vacant capture=%+v err=%v reads=%v effects=%d/%d", snapshot, err, device.reads, device.writes, device.flushes)
	}
	catalog, err := storagebplusrootpage.Encode(64, 0)
	if err != nil {
		t.Fatal(err)
	}
	installMemory(t, device, map[int64][]byte{0: catalog})
	snapshot, err = CapturePath(device, testLayout(), 0, nil)
	if !errors.Is(err, ErrCatalogLink) || !reflect.DeepEqual(snapshot, Snapshot{}) || !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) {
		t.Fatalf("self-link capture=%+v err=%v reads=%v", snapshot, err, device.reads)
	}
}

func TestCapturePathRefusesPartialSnapshot(t *testing.T) {
	device := newMemory()
	installMemory(t, device, treePages(t))
	failure := errors.New("capture path leaf block refused")
	device.failBlock, device.fail = 24, failure
	snapshot, err := CapturePath(device, testLayout(), 0, []byte("z"))
	wantReads := []int64{0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 24}
	if !errors.Is(err, failure) || !reflect.DeepEqual(snapshot, Snapshot{}) || !reflect.DeepEqual(device.reads, wantReads) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("partial snapshot escaped path refusal: %+v err=%v reads=%v effects=%d/%d", snapshot, err, device.reads, device.writes, device.flushes)
	}
}

func TestCapturePathReadFailuresMatchLookup(t *testing.T) {
	for _, block := range append(append([]int64(nil), []int64{0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15}...), []int64{24, 25, 26, 27, 28, 29, 30, 31}...) {
		device := newMemory()
		installMemory(t, device, treePages(t))
		failure := errors.New("capture path block read refused")
		device.failBlock, device.fail = block, failure
		_, _, lookupErr := Lookup(device, testLayout(), 0, []byte("m"))
		lookupReads := append([]int64(nil), device.reads...)
		device.reads = nil
		snapshot, captureErr := CapturePath(device, testLayout(), 0, []byte("m"))
		if captureErr != lookupErr || !errors.Is(captureErr, failure) || !reflect.DeepEqual(snapshot, Snapshot{}) || !reflect.DeepEqual(device.reads, lookupReads) || device.writes != 0 || device.flushes != 0 {
			t.Fatalf("block %d capture=%+v err=%v reads=%v; Lookup err=%v reads=%v", block, snapshot, captureErr, device.reads, lookupErr, lookupReads)
		}
	}
}

func TestVacantCatalogStopsBeforeTraversal(t *testing.T) {
	device := newMemory()
	value, present, err := Lookup(device, testLayout(), 0, []byte("a"))
	if value != nil || present || err != nil {
		t.Fatalf("vacant catalog result: %x %v %v", value, present, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("vacancy performed extra effects: %v %d %d", device.reads, device.writes, device.flushes)
	}
}

func TestCatalogSelfLinkRefused(t *testing.T) {
	device := newMemory()
	catalog, err := storagebplusrootpage.Encode(64, 0)
	if err != nil {
		t.Fatal(err)
	}
	installMemory(t, device, map[int64][]byte{0: catalog})
	value, present, err := Lookup(device, testLayout(), 0, nil)
	if value != nil || present || !errors.Is(err, ErrCatalogLink) {
		t.Fatalf("self-link result: %x %v %v", value, present, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) {
		t.Fatalf("self-link read beyond catalog: %v", device.reads)
	}
}

func TestMalformedCatalogAndInvalidRootErrorsPreserved(t *testing.T) {
	device := newMemory()
	bad := make([]byte, 64)
	bad[0] = 1
	installMemory(t, device, map[int64][]byte{0: bad})
	value, present, err := Lookup(device, testLayout(), 0, nil)
	if value != nil || present || !errors.Is(err, storagerecordframe.ErrMagic) {
		t.Fatalf("catalog decode error lost: %x %v %v", value, present, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) {
		t.Fatalf("malformed catalog traversed: %v", device.reads)
	}
	device.reads = nil
	snapshot, captureErr := CapturePath(device, testLayout(), 0, nil)
	if captureErr != err || !errors.Is(captureErr, storagerecordframe.ErrMagic) || !reflect.DeepEqual(snapshot, Snapshot{}) || !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) {
		t.Fatalf("malformed catalog capture=%+v err=%v reads=%v", snapshot, captureErr, device.reads)
	}

	device = newMemory()
	catalog, err := storagebplusrootpage.Encode(64, 99)
	if err != nil {
		t.Fatal(err)
	}
	installMemory(t, device, map[int64][]byte{0: catalog})
	value, present, err = Lookup(device, testLayout(), 0, nil)
	if value != nil || present || !errors.Is(err, storagepagelayout.ErrInvalidPage) {
		t.Fatalf("invalid root error lost: %x %v %v", value, present, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) {
		t.Fatalf("invalid root caused unexpected reads: %v", device.reads)
	}
	device.reads = nil
	snapshot, captureErr = CapturePath(device, testLayout(), 0, nil)
	if captureErr != err || !errors.Is(captureErr, storagepagelayout.ErrInvalidPage) || !reflect.DeepEqual(snapshot, Snapshot{}) || !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) {
		t.Fatalf("invalid root capture=%+v err=%v reads=%v", snapshot, captureErr, device.reads)
	}
}

func TestCatalogPaddingErrorAndNonzeroReservedOffset(t *testing.T) {
	device := newMemory()
	catalog, err := storagebplusrootpage.Encode(64, 1)
	if err != nil {
		t.Fatal(err)
	}
	catalog[63] = 1
	installMemory(t, device, map[int64][]byte{0: catalog})
	value, present, err := Lookup(device, testLayout(), 0, nil)
	if value != nil || present || !errors.Is(err, storagebplusrootpage.ErrRootPadding) {
		t.Fatalf("catalog padding error lost: %x %v %v", value, present, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) {
		t.Fatalf("padding error traversed pages: %v", device.reads)
	}
	device.reads = nil
	snapshot, captureErr := CapturePath(device, testLayout(), 0, nil)
	if captureErr != err || !errors.Is(captureErr, storagebplusrootpage.ErrRootPadding) || !reflect.DeepEqual(snapshot, Snapshot{}) || !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7}) {
		t.Fatalf("catalog padding capture=%+v err=%v reads=%v", snapshot, captureErr, device.reads)
	}

	geometry := blockdevicecontract.Geometry{BlockCount: 40, BytesPerBlock: 8}
	layout := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 5, BlocksPerPage: 8}
	device = &memoryDevice{geometry: geometry, blocks: map[int64][]byte{}, failBlock: -1}
	catalog, err = storagebplusrootpage.Encode(64, 1)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusinternalpage.Encode(64, storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 4}}})
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusleafpage.Encode(64, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("left")}}})
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Encode(64, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("m"), Value: []byte("right")}}})
	if err != nil {
		t.Fatal(err)
	}
	installMemoryLayout(t, device, layout, map[int64][]byte{1: root, 2: left, 3: catalog, 4: right})
	value, present, err = Lookup(device, layout, 3, []byte("a"))
	if err != nil || !present || string(value) != "left" {
		t.Fatalf("nonzero catalog offset lookup: %q %v %v", value, present, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{24, 25, 26, 27, 28, 29, 30, 31, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23}) {
		t.Fatalf("reserved page offset reads: %v", device.reads)
	}
}

func TestLookupAfterMemoryRestartFromPersistedBlocks(t *testing.T) {
	layout := testLayout()
	device, err := memoryblockdevice.New(layout.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	installBlockDevicePages(t, device, layout, treePages(t))
	restarted, err := device.Restart()
	if err != nil {
		t.Fatal(err)
	}
	value, present, err := Lookup(restarted, layout, 0, []byte("a"))
	if err != nil || !present || string(value) != "left-a" {
		t.Fatalf("memory restart lookup: %q %v %v", value, present, err)
	}
	snapshot, err := CapturePath(restarted, layout, 0, []byte("a"))
	if err != nil || snapshot.CatalogID != 0 || len(snapshot.Path.Ancestors) != 1 || snapshot.Path.LeafID != 2 {
		t.Fatalf("memory restart capture: %+v %v", snapshot, err)
	}
}

func TestCatalogReadAndOpenErrorsArePreserved(t *testing.T) {
	device := newMemory()
	readFailure := errors.New("catalog block read failed")
	device.failBlock, device.fail = 3, readFailure
	value, present, err := Lookup(device, testLayout(), 0, nil)
	if value != nil || present || !errors.Is(err, readFailure) || !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3}) {
		t.Fatalf("read error: %x %v %v reads=%v", value, present, err, device.reads)
	}
	badLayout := storagepagelayout.Layout{}
	device.reads = nil
	value, present, err = Lookup(device, badLayout, 0, nil)
	if value != nil || present || !errors.Is(err, blockdevicecontract.ErrInvalidGeometry) || len(device.reads) != 0 {
		t.Fatalf("open error: %x %v %v reads=%v", value, present, err, device.reads)
	}
}

func TestLookupSelectedTraversalReadErrorPreserved(t *testing.T) {
	device := newMemory()
	installMemory(t, device, treePages(t))
	readFailure := errors.New("chosen leaf failed")
	device.failBlock, device.fail = 24, readFailure
	value, present, err := Lookup(device, testLayout(), 0, []byte("z"))
	if value != nil || present || !errors.Is(err, readFailure) {
		t.Fatalf("chosen-path read error: %x %v %v", value, present, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 24}) {
		t.Fatalf("unexpected reads after failure: %v", device.reads)
	}
}

func TestLookupAfterHDDBackendRestart(t *testing.T) {
	pages := treePages(t)
	disk := hddblockdevice.New()
	layout := testLayout()
	installBlockDevicePages(t, disk, layout, pages)
	restarted, err := disk.Restart()
	if err != nil {
		t.Fatal(err)
	}
	value, present, err := Lookup(restarted, layout, 0, []byte("m"))
	if err != nil || !present || string(value) != "right-m" {
		t.Fatalf("HDD/restart lookup: %q %v %v", value, present, err)
	}
	snapshot, err := CapturePath(restarted, layout, 0, []byte("m"))
	if err != nil || snapshot.CatalogID != 0 || len(snapshot.Path.Ancestors) != 1 || snapshot.Path.Ancestors[0].ChildOrdinal != 1 || snapshot.Path.LeafID != 3 {
		t.Fatalf("HDD/restart capture: %+v %v", snapshot, err)
	}
}

func FuzzCatalogLookupMatchesRootModel(f *testing.F) {
	f.Add([]byte("a"))
	f.Add([]byte("m"))
	f.Add([]byte("z"))
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, key []byte) {
		if len(key) > 32 {
			t.Skip()
		}
		device := newMemory()
		installMemory(t, device, treePages(t))
		value, present, err := Lookup(device, testLayout(), 0, key)
		if err != nil {
			t.Fatal(err)
		}
		want, wantPresent := referenceTreeValue(key)
		if present != wantPresent || !bytes.Equal(value, want) {
			t.Fatalf("catalog model mismatch key=%x got=%x/%v want=%x/%v", key, value, present, want, wantPresent)
		}
		snapshot, err := CapturePath(device, testLayout(), 0, key)
		wantOrdinal, wantLeaf := 0, int64(2)
		if bytes.Compare(key, []byte("m")) >= 0 {
			wantOrdinal, wantLeaf = 1, 3
		}
		if err != nil || snapshot.CatalogID != 0 || len(snapshot.Path.Ancestors) != 1 || snapshot.Path.Ancestors[0].ChildOrdinal != wantOrdinal || snapshot.Path.LeafID != wantLeaf {
			t.Fatalf("catalog path model mismatch key=%x snapshot=%+v err=%v", key, snapshot, err)
		}
	})
}

func referenceTreeValue(key []byte) ([]byte, bool) {
	if bytes.Equal(key, []byte("a")) {
		return []byte("left-a"), true
	}
	if bytes.Equal(key, []byte("m")) {
		return []byte("right-m"), true
	}
	return nil, false
}

func TestCatalogLookupHasExactSelectedRoot(t *testing.T) {
	device := newMemory()
	installMemory(t, device, treePages(t))
	value, present, err := Lookup(device, testLayout(), 0, []byte("a"))
	if err != nil || !present || string(value) != "left-a" {
		t.Fatalf("catalog-selected lookup mismatch: %q %v %v", value, present, err)
	}
}

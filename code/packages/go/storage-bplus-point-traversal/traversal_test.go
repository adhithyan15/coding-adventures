package storagebpluspointtraversal

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"math/rand"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddsimulator "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-simulator"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagekeyvaluerecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

type memoryDevice struct {
	geometry  blockdevicecontract.Geometry
	blocks    map[int64][]byte
	reads     []int64
	writes    int
	failBlock int64
	fail      error
}

func newMemory(blockCount, bytesPerBlock int64) *memoryDevice {
	return &memoryDevice{geometry: blockdevicecontract.Geometry{BlockCount: blockCount, BytesPerBlock: bytesPerBlock}, blocks: map[int64][]byte{}, failBlock: -1}
}
func (d *memoryDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *memoryDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if block == d.failBlock {
		return nil, d.fail
	}
	data, ok := d.blocks[block]
	if !ok {
		return make([]byte, d.geometry.BytesPerBlock), nil
	}
	return append([]byte(nil), data...), nil
}
func (d *memoryDevice) WriteBlock(block int64, data []byte) error {
	d.writes++
	if err := d.geometry.CheckWrite(block, data); err != nil {
		return err
	}
	d.blocks[block] = append([]byte(nil), data...)
	return nil
}
func (d *memoryDevice) Flush() error { return nil }

func layoutFor(blockCount, bytesPerBlock, first, pages, blocksPerPage int64) storagepagelayout.Layout {
	return storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: blockCount, BytesPerBlock: bytesPerBlock}, FirstBlock: first, PageCount: pages, BlocksPerPage: blocksPerPage}
}

func installPage(t *testing.T, device *memoryDevice, layout storagepagelayout.Layout, pageID int64, page []byte) {
	t.Helper()
	span, err := layout.Span(pageID)
	if err != nil {
		t.Fatal(err)
	}
	for offset := int64(0); offset < span.BlockCount; offset++ {
		start := int(offset * layout.Geometry.BytesPerBlock)
		end := start + int(layout.Geometry.BytesPerBlock)
		if err := device.WriteBlock(span.FirstBlock+offset, page[start:end]); err != nil {
			t.Fatal(err)
		}
	}
}

func installTree(t *testing.T, queryKey []byte) (*memoryDevice, storagepagelayout.Layout) {
	t.Helper()
	layout := layoutFor(12, 64, 0, 6, 2)
	device := newMemory(12, 64)
	root, err := storagebplusinternalpage.Encode(128, storagebplusinternalpage.Internal{LeftPage: 1, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 2}}})
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: 3, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("left-a")}, {Key: []byte("f"), Value: []byte("left-f")}}})
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("m"), Value: []byte("right-m")}, {Key: []byte("z"), Value: []byte("right-z")}}})
	if err != nil {
		t.Fatal(err)
	}
	for id, page := range map[int64][]byte{0: root, 1: left, 2: right} {
		installPage(t, device, layout, id, page)
	}
	device.reads = nil
	device.writes = 0
	_ = queryKey
	return device, layout
}

func TestLookupRoutesEqualityAndFindsPersistedValues(t *testing.T) {
	device, layout := installTree(t, nil)
	for _, tc := range []struct {
		key, want string
		present   bool
	}{{"a", "left-a", true}, {"g", "", false}, {"m", "right-m", true}, {"z", "right-z", true}, {"zz", "", false}} {
		value, present, err := Lookup(device, layout, 0, []byte(tc.key))
		if err != nil || present != tc.present || string(value) != tc.want {
			t.Fatalf("Lookup(%q)=%q,%v,%v", tc.key, value, present, err)
		}
	}
	if device.writes != 0 {
		t.Fatalf("lookup performed %d writes", device.writes)
	}
}

func TestLookupUsesSelectedChild(t *testing.T) {
	device, layout := installTree(t, nil)
	value, present, err := Lookup(device, layout, 0, []byte("m"))
	if err != nil || !present || string(value) != "right-m" {
		t.Fatalf("wrong child selected: got %q/%v, err=%v", value, present, err)
	}
	device.reads = nil
	path, err := CapturePath(device, layout, 0, []byte("m"))
	if err != nil || len(path.Ancestors) != 1 || path.Ancestors[0].PageID != 0 || path.Ancestors[0].ChildOrdinal != 1 || path.LeafID != 2 {
		t.Fatalf("captured path mismatch: %+v err=%v", path, err)
	}
	if !bytes.Equal(path.Ancestors[0].Image, devicePage(t, device, layout, 0)) || !bytes.Equal(path.Leaf, devicePage(t, device, layout, 2)) {
		t.Fatal("captured images differ from visited persisted pages")
	}
	if !reflect.DeepEqual(device.reads, []int64{0, 1, 4, 5}) || device.writes != 0 {
		t.Fatalf("capture effects reads=%v writes=%d", device.reads, device.writes)
	}
}

func devicePage(t *testing.T, device *memoryDevice, layout storagepagelayout.Layout, id int64) []byte {
	t.Helper()
	span, err := layout.Span(id)
	if err != nil {
		t.Fatal(err)
	}
	page := make([]byte, 0, int(span.BlockCount*layout.Geometry.BytesPerBlock))
	for offset := int64(0); offset < span.BlockCount; offset++ {
		block, ok := device.blocks[span.FirstBlock+offset]
		if !ok {
			block = make([]byte, layout.Geometry.BytesPerBlock)
		}
		page = append(page, block...)
	}
	return page
}

func TestCapturePathRetainsOrdinalAndDetachedImages(t *testing.T) {
	layout := layoutFor(4, 128, 0, 4, 1)
	device := newMemory(4, 128)
	root, err := storagebplusinternalpage.Encode(128, storagebplusinternalpage.Internal{
		LeftPage: 1,
		Separators: []storagebplusinternalpage.Separator{
			{Key: []byte("m"), RightPage: 1},
			{Key: []byte("t"), RightPage: 1},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	leaf, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{
		NextPage: storagebplusleafpage.NoNextPage,
		Entries:  []storagebplusleafpage.Entry{{Key: []byte("m"), Value: []byte("M")}, {Key: []byte("t"), Value: []byte("T")}},
	})
	if err != nil {
		t.Fatal(err)
	}
	installPage(t, device, layout, 0, root)
	installPage(t, device, layout, 1, leaf)
	wantOrdinals := []int{0, 1, 2, 2}
	for i, query := range [][]byte{[]byte("a"), []byte("m"), []byte("t"), []byte("z")} {
		device.reads = nil
		path, err := CapturePath(device, layout, 0, query)
		if err != nil || len(path.Ancestors) != 1 || path.Ancestors[0].ChildOrdinal != wantOrdinals[i] || path.Ancestors[0].PageID != 0 || path.LeafID != 1 {
			t.Fatalf("query %q: path=%+v err=%v", query, path, err)
		}
		if !reflect.DeepEqual(device.reads, []int64{0, 1}) {
			t.Fatalf("query %q reads=%v", query, device.reads)
		}
	}
	original, err := CapturePath(device, layout, 0, []byte("m"))
	if err != nil {
		t.Fatal(err)
	}
	originalAncestor := append([]byte(nil), original.Ancestors[0].Image...)
	originalLeaf := append([]byte(nil), original.Leaf...)
	original.Ancestors[0].Image[0] ^= 0xff
	original.Leaf[0] ^= 0xff
	again, err := CapturePath(device, layout, 0, []byte("m"))
	if err != nil || !bytes.Equal(again.Ancestors[0].Image, originalAncestor) || !bytes.Equal(again.Leaf, originalLeaf) {
		t.Fatal("captured path images alias device or prior results")
	}
}

func TestCapturePathFailureReturnsZero(t *testing.T) {
	device, layout := installTree(t, nil)
	failure := errors.New("injected path leaf failure")
	device.failBlock = 4
	device.fail = failure
	path, err := CapturePath(device, layout, 0, []byte("m"))
	if !errors.Is(err, failure) || !reflect.DeepEqual(path, Path{}) || !reflect.DeepEqual(device.reads, []int64{0, 1, 4}) || device.writes != 0 {
		t.Fatalf("partial path escaped refusal: %+v err=%v reads=%v writes=%d", path, err, device.reads, device.writes)
	}
}

func TestCapturePathMatchesLookupRefusalOrder(t *testing.T) {
	for _, block := range []int64{0, 1, 4, 5} {
		t.Run(fmt.Sprintf("read block %d", block), func(t *testing.T) {
			device, layout := installTree(t, nil)
			failure := errors.New("injected path block refusal")
			device.failBlock = block
			device.fail = failure
			_, _, lookupErr := Lookup(device, layout, 0, []byte("m"))
			lookupReads := append([]int64(nil), device.reads...)
			device.reads = nil
			path, captureErr := CapturePath(device, layout, 0, []byte("m"))
			if captureErr != lookupErr || !errors.Is(captureErr, failure) || !reflect.DeepEqual(path, Path{}) || !reflect.DeepEqual(device.reads, lookupReads) {
				t.Fatalf("capture result=%+v err=%v reads=%v; Lookup err=%v reads=%v", path, captureErr, device.reads, lookupErr, lookupReads)
			}
		})
	}
}

func TestRootLeafEmptyKeyAndEmptyValue(t *testing.T) {
	layout := layoutFor(2, 56, 0, 2, 1)
	device := newMemory(2, 56)
	page, err := storagebplusleafpage.Encode(56, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte{}, Value: []byte{}}}})
	if err != nil {
		t.Fatal(err)
	}
	installPage(t, device, layout, 1, page)
	device.reads = nil
	device.writes = 0
	value, present, err := Lookup(device, layout, 1, nil)
	if err != nil || !present || value != nil {
		t.Fatalf("empty root hit: %#v %v %v", value, present, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{1}) || device.writes != 0 {
		t.Fatalf("effects reads=%v writes=%d", device.reads, device.writes)
	}
	device.reads = nil
	path, err := CapturePath(device, layout, 1, nil)
	if err != nil || path.Ancestors != nil || path.LeafID != 1 || !bytes.Equal(path.Leaf, page) {
		t.Fatalf("root-leaf capture=%+v err=%v", path, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{1}) || device.writes != 0 {
		t.Fatalf("root-leaf capture effects reads=%v writes=%d", device.reads, device.writes)
	}
}

func TestLookupReadsOnlyChosenPathAndNoSibling(t *testing.T) {
	device, layout := installTree(t, nil)
	if _, present, err := Lookup(device, layout, 0, []byte("m")); err != nil || !present {
		t.Fatalf("lookup: %v %v", present, err)
	}
	if !reflect.DeepEqual(device.reads, []int64{0, 1, 4, 5}) {
		t.Fatalf("read effects %v", device.reads)
	}
	if device.writes != 0 {
		t.Fatalf("lookup wrote %d blocks", device.writes)
	}
}

func TestCycleStopsBeforeRepeatedRead(t *testing.T) {
	layout := layoutFor(4, 128, 0, 4, 1)
	device := newMemory(4, 128)
	page, err := storagebplusinternalpage.Encode(128, storagebplusinternalpage.Internal{LeftPage: 0})
	if err != nil {
		t.Fatal(err)
	}
	installPage(t, device, layout, 0, page)
	device.reads = nil
	device.writes = 0
	value, present, err := Lookup(device, layout, 0, nil)
	if value != nil || present || !errors.Is(err, ErrPageCycle) || !reflect.DeepEqual(device.reads, []int64{0}) {
		t.Fatalf("cycle did not stop before repeat read: %x %v %v reads=%v", value, present, err, device.reads)
	}
	device.reads = nil
	path, err := CapturePath(device, layout, 0, nil)
	if !reflect.DeepEqual(path, Path{}) || !errors.Is(err, ErrPageCycle) || !reflect.DeepEqual(device.reads, []int64{0}) {
		t.Fatalf("captured cycle refusal: %+v %v reads=%v", path, err, device.reads)
	}
}

func TestDepthBoundaryAndNoReadPastLimit(t *testing.T) {
	for _, count := range []int64{MaxTraversalPages, MaxTraversalPages + 1} {
		layout := layoutFor(count, 128, 0, count, 1)
		device := newMemory(count, 128)
		for id := int64(0); id < count; id++ {
			var page []byte
			var err error
			if id == count-1 {
				page, err = storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
			} else {
				page, err = storagebplusinternalpage.Encode(128, storagebplusinternalpage.Internal{LeftPage: id + 1})
			}
			if err != nil {
				t.Fatal(err)
			}
			installPage(t, device, layout, id, page)
		}
		device.reads = nil
		device.writes = 0
		value, present, err := Lookup(device, layout, 0, nil)
		if count == MaxTraversalPages {
			if err != nil || present || value != nil || len(device.reads) != int(MaxTraversalPages) {
				t.Fatalf("depth boundary failed: value=%x present=%v err=%v reads=%d", value, present, err, len(device.reads))
			}
			device.reads = nil
			path, captureErr := CapturePath(device, layout, 0, nil)
			if captureErr != nil || len(path.Ancestors) != int(MaxTraversalPages-1) || path.LeafID != MaxTraversalPages-1 || len(device.reads) != int(MaxTraversalPages) {
				t.Fatalf("captured depth boundary failed: path=%+v err=%v reads=%d", path, captureErr, len(device.reads))
			}
		} else {
			if !errors.Is(err, ErrTraversalDepth) || value != nil || present || len(device.reads) != int(MaxTraversalPages) {
				t.Fatalf("depth did not stop before further read: %v reads=%d", err, len(device.reads))
			}
			device.reads = nil
			path, captureErr := CapturePath(device, layout, 0, nil)
			if !errors.Is(captureErr, ErrTraversalDepth) || !reflect.DeepEqual(path, Path{}) || len(device.reads) != int(MaxTraversalPages) {
				t.Fatalf("captured depth refusal=%+v err=%v reads=%d", path, captureErr, len(device.reads))
			}
		}
	}
}

func TestDepthPrecedesNextCycleAndOutOfRangeChild(t *testing.T) {
	for _, target := range []int64{0, MaxTraversalPages} {
		layout := layoutFor(MaxTraversalPages, 128, 0, MaxTraversalPages, 1)
		device := newMemory(MaxTraversalPages, 128)
		for pageID := int64(0); pageID < MaxTraversalPages; pageID++ {
			child := pageID + 1
			if pageID == MaxTraversalPages-1 {
				child = target
			}
			page, err := storagebplusinternalpage.Encode(128, storagebplusinternalpage.Internal{LeftPage: child})
			if err != nil {
				t.Fatal(err)
			}
			installPage(t, device, layout, pageID, page)
		}
		device.reads = nil
		value, present, err := Lookup(device, layout, 0, nil)
		if value != nil || present || !errors.Is(err, ErrTraversalDepth) || len(device.reads) != MaxTraversalPages {
			t.Fatalf("depth precedence for child %d: value=%x present=%v err=%v reads=%d", target, value, present, err, len(device.reads))
		}
		device.reads = nil
		path, captureErr := CapturePath(device, layout, 0, nil)
		if !errors.Is(captureErr, ErrTraversalDepth) || !reflect.DeepEqual(path, Path{}) || len(device.reads) != MaxTraversalPages {
			t.Fatalf("capture depth precedence for child %d: path=%+v err=%v reads=%d", target, path, captureErr, len(device.reads))
		}
	}
}

func TestPageBoundsAndReadFaultPrecedeFurtherTraversal(t *testing.T) {
	layout := layoutFor(4, 128, 0, 4, 1)
	device := newMemory(4, 128)
	page, err := storagebplusinternalpage.Encode(128, storagebplusinternalpage.Internal{LeftPage: 8})
	if err != nil {
		t.Fatal(err)
	}
	installPage(t, device, layout, 0, page)
	device.reads = nil
	if value, present, err := Lookup(device, layout, 0, nil); value != nil || present || !errors.Is(err, storagepagelayout.ErrInvalidPage) || !reflect.DeepEqual(device.reads, []int64{0}) {
		t.Fatalf("invalid child effect: %x %v %v reads=%v", value, present, err, device.reads)
	}
	device.reads = nil
	if path, err := CapturePath(device, layout, 0, nil); !reflect.DeepEqual(path, Path{}) || !errors.Is(err, storagepagelayout.ErrInvalidPage) || !reflect.DeepEqual(device.reads, []int64{0}) {
		t.Fatalf("invalid captured child: %+v %v reads=%v", path, err, device.reads)
	}
	fault := errors.New("injected child block read")
	layout = layoutFor(9, 64, 1, 4, 2)
	device = newMemory(9, 64)
	page, err = storagebplusinternalpage.Encode(128, storagebplusinternalpage.Internal{LeftPage: 1})
	if err != nil {
		t.Fatal(err)
	}
	installPage(t, device, layout, 0, page)
	device.reads = nil
	device.failBlock = 3
	device.fail = fault
	if value, present, err := Lookup(device, layout, 0, nil); value != nil || present || !errors.Is(err, fault) || !reflect.DeepEqual(device.reads, []int64{1, 2, 3}) {
		t.Fatalf("read fault precedence/effects: %x %v %v reads=%v", value, present, err, device.reads)
	}
}

func TestOpenErrorsPreserved(t *testing.T) {
	layout := layoutFor(4, 128, 0, 4, 1)
	if value, present, err := Lookup(nil, layout, 0, nil); value != nil || present || !errors.Is(err, storagepageio.ErrInvalidDevice) {
		t.Fatalf("nil device: %x %v %v", value, present, err)
	}
	device := newMemory(5, 128)
	if value, present, err := Lookup(device, layout, 0, nil); value != nil || present || !errors.Is(err, storagepageio.ErrGeometryMismatch) {
		t.Fatalf("geometry mismatch: %x %v %v", value, present, err)
	}
}

func TestNodeKindRefusal(t *testing.T) {
	layout := layoutFor(2, 64, 0, 2, 1)
	cases := []struct {
		name  string
		slots []storageslottedpage.Slot
	}{
		{"empty", nil},
		{"removed", []storageslottedpage.Slot{{Live: false}}},
		{"short", []storageslottedpage.Slot{{Live: true, Data: []byte{1, 2, 3}}}},
		{"unknown", []storageslottedpage.Slot{{Live: true, Data: []byte("NOPE")}}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			device := newMemory(2, 64)
			page, err := storageslottedpage.Encode(64, tc.slots)
			if err != nil {
				t.Fatal(err)
			}
			installPage(t, device, layout, 0, page)
			device.reads = nil
			if value, present, err := Lookup(device, layout, 0, nil); value != nil || present || !errors.Is(err, ErrNodeKind) {
				t.Fatalf("node kind: %x %v %v", value, present, err)
			}
		})
	}
}

func TestLowerAndTypedSearchErrorsArePreserved(t *testing.T) {
	layout := layoutFor(2, 128, 0, 2, 1)
	device := newMemory(2, 128)
	installPage(t, device, layout, 0, make([]byte, 128))
	if value, present, err := Lookup(device, layout, 0, nil); value != nil || present || !errors.Is(err, storageslottedpage.ErrPageMagic) {
		t.Fatalf("slotted error lost: %x %v %v", value, present, err)
	}

	leafHeader := make([]byte, 16)
	copy(leafHeader, "DBBL")
	leafHeader[4] = 1
	b, _ := storagekeyvaluerecord.Encode([]byte("b"), []byte("first"))
	a, _ := storagekeyvaluerecord.Encode([]byte("a"), []byte("later"))
	badLeaf, err := storageslottedpage.Encode(128, []storageslottedpage.Slot{{Live: true, Data: leafHeader}, {Live: true, Data: b}, {Live: true, Data: a}})
	if err != nil {
		t.Fatal(err)
	}
	installPage(t, device, layout, 0, badLeaf)
	if value, present, err := Lookup(device, layout, 0, []byte("b")); value != nil || present || !errors.Is(err, storagebplusleafpage.ErrKeyOrder) {
		t.Fatalf("leaf search error lost: %x %v %v", value, present, err)
	}

	internalHeader := make([]byte, 16)
	copy(internalHeader, "DBBI")
	internalHeader[4] = 1
	internalHeader[8] = 1
	right, _ := storagekeyvaluerecord.Encode([]byte("a"), childWireBytes(2))
	right2, _ := storagekeyvaluerecord.Encode([]byte("a"), childWireBytes(3))
	badInternal, err := storageslottedpage.Encode(128, []storageslottedpage.Slot{{Live: true, Data: internalHeader}, {Live: true, Data: right}, {Live: true, Data: right2}})
	if err != nil {
		t.Fatal(err)
	}
	installPage(t, device, layout, 0, badInternal)
	if value, present, err := Lookup(device, layout, 0, []byte("a")); value != nil || present || !errors.Is(err, storagebplusinternalpage.ErrKeyOrder) {
		t.Fatalf("internal search error lost: %x %v %v", value, present, err)
	}
	device.reads = nil
	if path, err := CapturePath(device, layout, 0, []byte("a")); !reflect.DeepEqual(path, Path{}) || !errors.Is(err, storagebplusinternalpage.ErrKeyOrder) || !reflect.DeepEqual(device.reads, []int64{0}) {
		t.Fatalf("captured malformed internal result=%+v err=%v reads=%v", path, err, device.reads)
	}
}

func childWireBytes(page int64) []byte {
	out := make([]byte, 8)
	binary.LittleEndian.PutUint64(out, uint64(page)+1)
	return out
}

type hddBlocks struct {
	device        *hddsimulator.Device
	geometry      blockdevicecontract.Geometry
	reads, writes int
}

func (d *hddBlocks) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *hddBlocks) ReadBlock(block int64) ([]byte, error) {
	d.reads++
	result, err := d.device.ReadSector(int(block))
	return result.Data, err
}
func (d *hddBlocks) WriteBlock(block int64, data []byte) error {
	d.writes++
	_, err := d.device.WriteSector(int(block), data)
	return err
}
func (d *hddBlocks) Flush() error { return nil }

func TestActualHDDBackingDevice(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 32, BytesPerBlock: 8}
	layout := layoutFor(32, 8, 0, 4, 7)
	device := &hddBlocks{device: hddsimulator.New(), geometry: geometry}
	page, err := storagebplusleafpage.Encode(56, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte{}, Value: []byte{}}}})
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 7; i++ {
		if err := device.WriteBlock(int64(i), page[i*8:(i+1)*8]); err != nil {
			t.Fatal(err)
		}
	}
	device.writes = 0
	before, err := device.device.Snapshot()
	if err != nil {
		t.Fatal(err)
	}
	value, present, err := Lookup(device, layout, 0, nil)
	after, _ := device.device.Snapshot()
	if err != nil || !present || value != nil {
		t.Fatalf("HDD lookup: %x %v %v", value, present, err)
	}
	if device.reads != 7 || device.writes != 0 || after.Tick <= before.Tick {
		t.Fatalf("HDD effects reads=%d writes=%d ticks=%d->%d", device.reads, device.writes, before.Tick, after.Tick)
	}
}

func TestSeededLinearTreeOracle(t *testing.T) {
	rng := rand.New(rand.NewSource(1311))
	for run := 0; run < 1500; run++ {
		middle := byte(32 + rng.Intn(192))
		sep := []byte{middle}
		leftKey := []byte{middle - 1}
		rightKey := []byte{middle}
		layout := layoutFor(8, 128, 0, 4, 1)
		device := newMemory(8, 128)
		root, err := storagebplusinternalpage.Encode(128, storagebplusinternalpage.Internal{LeftPage: 1, Separators: []storagebplusinternalpage.Separator{{Key: sep, RightPage: 2}}})
		if err != nil {
			t.Fatal(err)
		}
		left, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: leftKey, Value: []byte{1}}}})
		if err != nil {
			t.Fatal(err)
		}
		right, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: rightKey, Value: []byte{2}}}})
		if err != nil {
			t.Fatal(err)
		}
		installPage(t, device, layout, 0, root)
		installPage(t, device, layout, 1, left)
		installPage(t, device, layout, 2, right)
		device.reads = nil
		device.writes = 0
		query := []byte{byte(rng.Intn(256))}
		value, present, err := Lookup(device, layout, 0, query)
		if err != nil {
			t.Fatal(err)
		}
		var want []byte
		wantPresent := false
		if bytes.Compare(query, sep) < 0 {
			if bytes.Equal(query, leftKey) {
				want = []byte{1}
				wantPresent = true
			}
		} else if bytes.Equal(query, rightKey) {
			want = []byte{2}
			wantPresent = true
		}
		if present != wantPresent || !bytes.Equal(value, want) {
			t.Fatalf("seeded lookup run=%d key=%x got=%x/%v want=%x/%v", run, query, value, present, want, wantPresent)
		}
		device.reads = nil
		path, err := CapturePath(device, layout, 0, query)
		wantOrdinal, wantLeaf := 0, int64(1)
		if bytes.Compare(query, sep) >= 0 {
			wantOrdinal, wantLeaf = 1, 2
		}
		if err != nil || len(path.Ancestors) != 1 || path.Ancestors[0].ChildOrdinal != wantOrdinal || path.LeafID != wantLeaf {
			t.Fatalf("seeded path run=%d path=%+v err=%v", run, path, err)
		}
	}
}

func FuzzLookupMatchesSmallReference(f *testing.F) {
	f.Add([]byte("m"), []byte("m"))
	f.Add([]byte("a"), []byte("z"))
	f.Add([]byte{}, []byte{})
	f.Fuzz(func(t *testing.T, separator, query []byte) {
		if len(separator) > 32 || len(query) > 32 {
			t.Skip()
		}
		separator = append([]byte(nil), separator...)
		query = append([]byte(nil), query...)
		root, err := storagebplusinternalpage.Encode(256, storagebplusinternalpage.Internal{LeftPage: 1, Separators: []storagebplusinternalpage.Separator{{Key: separator, RightPage: 2}}})
		if err != nil {
			t.Fatal(err)
		}
		left, err := storagebplusleafpage.Encode(256, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("left"), Value: []byte("L")}}})
		if err != nil {
			t.Fatal(err)
		}
		right, err := storagebplusleafpage.Encode(256, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: separator, Value: []byte("R")}}})
		if err != nil {
			t.Fatal(err)
		}
		layout := layoutFor(4, 256, 0, 4, 1)
		device := newMemory(4, 256)
		installPage(t, device, layout, 0, root)
		installPage(t, device, layout, 1, left)
		installPage(t, device, layout, 2, right)
		device.reads = nil
		device.writes = 0
		value, present, err := Lookup(device, layout, 0, query)
		if err != nil {
			t.Fatal(err)
		}
		var want []byte
		wantPresent := false
		if bytes.Compare(query, separator) < 0 {
			if bytes.Equal(query, []byte("left")) {
				want = []byte("L")
				wantPresent = true
			}
		} else if bytes.Equal(query, separator) {
			want = []byte("R")
			wantPresent = true
		}
		if present != wantPresent || !bytes.Equal(value, want) {
			t.Fatal("lookup differs from independent tree model")
		}
		path, err := CapturePath(device, layout, 0, query)
		wantOrdinal, wantLeaf := 0, int64(1)
		if bytes.Compare(query, separator) >= 0 {
			wantOrdinal, wantLeaf = 1, 2
		}
		if err != nil || len(path.Ancestors) != 1 || path.Ancestors[0].ChildOrdinal != wantOrdinal || path.Ancestors[0].PageID != 0 || path.LeafID != wantLeaf {
			t.Fatal("captured path differs from independent tree model")
		}
	})
}

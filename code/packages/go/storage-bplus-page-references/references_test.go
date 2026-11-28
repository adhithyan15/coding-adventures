package storagebpluspagereferences

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddsparseblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device"
	storagebplusimagevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusleafretirementtransaction "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-retirement-transaction"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
)

const (
	testWidth       int64 = 64
	testBlockWidth  int64 = 32
	testBlockCount  int64 = 80
	testFirstBlock  int64 = 5
	testPageCount   int64 = 8
	testBlocksPage  int64 = 2
	actualDataWidth int64 = 128
)

type tracedDevice struct {
	geometry blockdevicecontract.Geometry
	blocks   map[int64][]byte
	reads    []int64
	writes   []int64
	flushes  int
	failAt   int64
	failure  error
	shortAt  int64
	short    bool
}

func (device *tracedDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }

func (device *tracedDevice) ReadBlock(id int64) ([]byte, error) {
	device.reads = append(device.reads, id)
	if device.failure != nil && id == device.failAt {
		return nil, device.failure
	}
	if device.short && id == device.shortAt {
		return []byte{0}, nil
	}
	block, exists := device.blocks[id]
	if !exists {
		return make([]byte, int(device.geometry.BytesPerBlock)), nil
	}
	return append([]byte(nil), block...), nil
}

func (device *tracedDevice) WriteBlock(id int64, data []byte) error {
	device.writes = append(device.writes, id)
	device.blocks[id] = append([]byte(nil), data...)
	return nil
}

func (device *tracedDevice) Flush() error { device.flushes++; return nil }

func testLayout() storagepagelayout.Layout {
	return storagepagelayout.Layout{
		Geometry:      blockdevicecontract.Geometry{BlockCount: testBlockCount, BytesPerBlock: testBlockWidth},
		FirstBlock:    testFirstBlock,
		PageCount:     testPageCount,
		BlocksPerPage: testBlocksPage,
	}
}

func newTraced() *tracedDevice {
	return &tracedDevice{
		geometry: testLayout().Geometry,
		blocks:   make(map[int64][]byte),
		failAt:   -1,
		shortAt:  -1,
	}
}

func putPage(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout, id int64, image []byte) {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := pager.WritePage(id, image); err != nil {
		t.Fatalf("write page %d: %v", id, err)
	}
}

func expectedBlocks(layout storagepagelayout.Layout, pages ...int64) []int64 {
	var blocks []int64
	for _, page := range pages {
		first := layout.FirstBlock + page*layout.BlocksPerPage
		for index := int64(0); index < layout.BlocksPerPage; index++ {
			blocks = append(blocks, first+index)
		}
	}
	return blocks
}

func seedTwoLeafTree(t *testing.T, device *tracedDevice, layout storagepagelayout.Layout, catalogID, rootID int64) {
	t.Helper()
	catalog, err := storagebplusrootpage.Encode(testWidth, rootID)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusinternalpage.Encode(testWidth, storagebplusinternalpage.Internal{
		LeftPage:   2,
		Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 3}},
	})
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusleafpage.Encode(testWidth, storagebplusleafpage.Leaf{
		NextPage: 3,
		Entries:  []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("left")}},
	})
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Encode(testWidth, storagebplusleafpage.Leaf{
		NextPage: storagebplusleafpage.NoNextPage,
		Entries:  []storagebplusleafpage.Entry{{Key: []byte("z"), Value: []byte("right")}},
	})
	if err != nil {
		t.Fatal(err)
	}
	putPage(t, device, layout, catalogID, catalog)
	putPage(t, device, layout, 1, root)
	putPage(t, device, layout, 2, left)
	putPage(t, device, layout, 3, right)
	putPage(t, device, layout, 4, bytes.Repeat([]byte{0xff}, int(testWidth)))
	device.reads, device.writes = nil, nil
	device.flushes = 0
}

func TestInspectProtectsOnlyCatalogAndEveryReachableTreePage(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	seedTwoLeafTree(t, device, layout, 0, 1)
	wantRead := expectedBlocks(layout, 0, 1, 2, 3)
	for _, test := range []struct {
		candidate int64
		protected bool
	}{
		{candidate: 0, protected: true},
		{candidate: 1, protected: true},
		{candidate: 2, protected: true},
		{candidate: 3, protected: true},
		{candidate: 4, protected: false},
		{candidate: 7, protected: false},
	} {
		t.Run(fmt.Sprintf("candidate-%d", test.candidate), func(t *testing.T) {
			device.reads, device.writes = nil, nil
			device.flushes = 0
			got, err := Inspect(device, layout, 0, test.candidate)
			if err != nil || got != (Report{CatalogPresent: true, Protected: test.protected}) {
				t.Fatalf("Inspect=(%+v,%v), protected=%v", got, err, test.protected)
			}
			if !reflect.DeepEqual(device.reads, wantRead) {
				t.Fatalf("read trace=%v want catalog then complete DFS %v", device.reads, wantRead)
			}
			if len(device.writes) != 0 || device.flushes != 0 {
				t.Fatalf("read-only inspection wrote=%v flushes=%d", device.writes, device.flushes)
			}
		})
	}
}

func TestInspectProtectsCatalogWhenVacant(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	putPage(t, device, layout, 0, make([]byte, int(testWidth)))
	device.reads, device.writes = nil, nil
	for _, candidate := range []struct {
		id        int64
		protected bool
	}{{0, true}, {1, false}} {
		got, err := Inspect(device, layout, 0, candidate.id)
		want := Report{CatalogPresent: false, Protected: candidate.protected}
		if err != nil || got != want {
			t.Fatalf("candidate=%d Inspect=(%+v,%v), want %+v", candidate.id, got, err, want)
		}
		if !reflect.DeepEqual(device.reads, expectedBlocks(layout, 0)) {
			t.Fatalf("vacant catalog read trace=%v", device.reads)
		}
		device.reads = nil
	}
}

func TestInspectPreservesCatalogDecodeError(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	malformed := make([]byte, int(testWidth))
	malformed[0] = 'X'
	putPage(t, device, layout, 0, malformed)
	device.reads = nil
	got, err := Inspect(device, layout, 0, 0)
	if got != (Report{}) || !errors.Is(err, storagerecordframe.ErrMagic) {
		t.Fatalf("catalog decode=(%+v,%v), want exact ErrMagic", got, err)
	}
	if want := expectedBlocks(layout, 0); !reflect.DeepEqual(device.reads, want) {
		t.Fatalf("catalog decode read trace=%v want=%v", device.reads, want)
	}
}

func TestInspectSupportsRelativePageZeroAsTreeRoot(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	catalog, err := storagebplusrootpage.Encode(testWidth, 0)
	if err != nil {
		t.Fatal(err)
	}
	leaf, err := storagebplusleafpage.Encode(testWidth, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	putPage(t, device, layout, 1, catalog)
	putPage(t, device, layout, 0, leaf)
	device.reads, device.writes = nil, nil
	for _, candidate := range []int64{0, 1} {
		got, err := Inspect(device, layout, 1, candidate)
		if err != nil || got != (Report{CatalogPresent: true, Protected: true}) {
			t.Fatalf("candidate=%d Inspect=(%+v,%v)", candidate, got, err)
		}
		if want := expectedBlocks(layout, 1, 0); !reflect.DeepEqual(device.reads, want) {
			t.Fatalf("read trace=%v want=%v", device.reads, want)
		}
		device.reads = nil
	}
}

func TestInspectCompletesTreeValidationAfterCandidateMatch(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	seedTwoLeafTree(t, device, layout, 0, 1)
	broken, err := storagebplusleafpage.Encode(testWidth, storagebplusleafpage.Leaf{NextPage: 4})
	if err != nil {
		t.Fatal(err)
	}
	putPage(t, device, layout, 3, broken) // A reachable right leaf must terminate the ordered chain.
	for _, candidate := range []int64{0, 2} {
		t.Run(fmt.Sprintf("candidate-%d", candidate), func(t *testing.T) {
			device.reads, device.writes = nil, nil
			got, err := Inspect(device, layout, 0, candidate)
			if !errors.Is(err, storagebplusimagevalidation.ErrTreeLeafLink) || got != (Report{}) {
				t.Fatalf("matching early page hid later error: report=%+v err=%v, want ErrTreeLeafLink", got, err)
			}
			if want := expectedBlocks(layout, 0, 1, 2, 3); !reflect.DeepEqual(device.reads, want) {
				t.Fatalf("read trace=%v want complete validation %v", device.reads, want)
			}
		})
	}
}

func TestInspectRejectsCatalogRootAlias(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	catalog, err := storagebplusrootpage.Encode(testWidth, 0)
	if err != nil {
		t.Fatal(err)
	}
	putPage(t, device, layout, 0, catalog)
	device.reads = nil
	got, err := Inspect(device, layout, 0, 0)
	if got != (Report{}) || !errors.Is(err, storagebplusimagevalidation.ErrTreeAlias) {
		t.Fatalf("catalog alias=(%+v,%v)", got, err)
	}
	if want := expectedBlocks(layout, 0); !reflect.DeepEqual(device.reads, want) {
		t.Fatalf("catalog alias read trace=%v want=%v", device.reads, want)
	}
}

func TestInspectPropagatesLateUnreachableChildError(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	catalog, err := storagebplusrootpage.Encode(testWidth, 1)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusinternalpage.Encode(testWidth, storagebplusinternalpage.Internal{
		LeftPage:   2,
		Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 8}},
	})
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusleafpage.Encode(testWidth, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	putPage(t, device, layout, 0, catalog)
	putPage(t, device, layout, 1, root)
	putPage(t, device, layout, 2, left)
	device.reads = nil
	got, err := Inspect(device, layout, 0, 2)
	if got != (Report{}) || !errors.Is(err, storagepagelayout.ErrInvalidPage) {
		t.Fatalf("later invalid child=(%+v,%v)", got, err)
	}
	if want := expectedBlocks(layout, 0, 1, 2); !reflect.DeepEqual(device.reads, want) {
		t.Fatalf("late-child trace=%v want=%v", device.reads, want)
	}
}

func TestInspectChecksPagerThenCandidateThenCatalog(t *testing.T) {
	valid := testLayout()
	invalid := valid
	invalid.PageCount = 0
	if got, err := Inspect(nil, invalid, 99, -1); got != (Report{}) || !errors.Is(err, storagepagelayout.ErrInvalidLayout) {
		t.Fatalf("layout precedence=(%+v,%v)", got, err)
	}
	if got, err := Inspect(nil, valid, 0, -1); got != (Report{}) || !errors.Is(err, storagepageio.ErrInvalidDevice) {
		t.Fatalf("pager precedence=(%+v,%v)", got, err)
	}
	device := newTraced()
	device.geometry.BytesPerBlock++
	if got, err := Inspect(device, valid, 99, -1); got != (Report{}) || !errors.Is(err, storagepageio.ErrGeometryMismatch) {
		t.Fatalf("device geometry precedence=(%+v,%v)", got, err)
	}
	device = newTraced()
	for _, bad := range []int64{-1, 8, int64(^uint64(0) >> 1)} {
		device.reads = nil
		if got, err := Inspect(device, valid, 99, bad); got != (Report{}) || !errors.Is(err, storagepagelayout.ErrInvalidPage) {
			t.Fatalf("candidate %d precedence=(%+v,%v)", bad, got, err)
		}
		if len(device.reads) != 0 {
			t.Fatalf("invalid candidate read before refusal: %v", device.reads)
		}
	}
	device.reads = nil
	if got, err := Inspect(device, valid, 99, 0); got != (Report{}) || !errors.Is(err, storagepagelayout.ErrInvalidPage) {
		t.Fatalf("catalog bounds=(%+v,%v)", got, err)
	}
	if len(device.reads) != 0 {
		t.Fatalf("invalid catalog unexpectedly read blocks %v", device.reads)
	}
}

func TestInspectPreservesLowerReadFailuresAndReturnsZero(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	seedTwoLeafTree(t, device, layout, 0, 1)
	ordered := expectedBlocks(layout, 0, 1, 2, 3)
	for index, block := range ordered {
		t.Run(fmt.Sprintf("lower-error-%02d", index), func(t *testing.T) {
			failure := errors.New("lower block read identity")
			device.reads, device.writes = nil, nil
			device.failure, device.failAt = failure, block
			got, err := Inspect(device, layout, 0, 2)
			device.failure, device.failAt = nil, -1
			if got != (Report{}) || err != failure {
				t.Fatalf("lower error=(%+v,%v), want exact identity", got, err)
			}
			if !reflect.DeepEqual(device.reads, ordered[:index+1]) {
				t.Fatalf("reads=%v want exact prefix=%v", device.reads, ordered[:index+1])
			}
		})
		t.Run(fmt.Sprintf("short-block-%02d", index), func(t *testing.T) {
			device.reads, device.writes = nil, nil
			device.short, device.shortAt = true, block
			got, err := Inspect(device, layout, 0, 2)
			device.short, device.shortAt = false, -1
			if got != (Report{}) || !errors.Is(err, storagepageio.ErrBlockWidthMismatch) {
				t.Fatalf("short block=(%+v,%v)", got, err)
			}
			if !reflect.DeepEqual(device.reads, ordered[:index+1]) {
				t.Fatalf("short reads=%v want=%v", device.reads, ordered[:index+1])
			}
		})
	}
}

func TestRetiredPageLosesProtectionOnlyAfterDurableRestart(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 16, Surfaces: 2, SectorsPerTrack: 16}
	device, err := hddsparseblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	blockGeometry, err := geometry.BlockGeometry()
	if err != nil {
		t.Fatal(err)
	}
	log := storagepagelayout.Layout{Geometry: blockGeometry, FirstBlock: 11, PageCount: 8, BlocksPerPage: 22}
	data := storagepagelayout.Layout{Geometry: blockGeometry, FirstBlock: 190, PageCount: 8, BlocksPerPage: 16}
	checkpoint := storagepagelayout.Layout{Geometry: blockGeometry, FirstBlock: 330, PageCount: 2, BlocksPerPage: 5}
	seedRetirementTree(t, device, data, checkpoint)
	before, err := Inspect(device, data, 0, 4)
	if err != nil || before != (Report{CatalogPresent: true, Protected: true}) {
		t.Fatalf("before retirement=(%+v,%v)", before, err)
	}
	oldPage := readPage(t, device, data, 4)
	retired, err := storagebplusleafretirementtransaction.Retire(device, log, data, checkpoint, 1, 501, 0, []byte("u"))
	if err != nil || !retired.Retired || retired.RetiredPage != 4 {
		t.Fatalf("Retire=(%+v,%v)", retired, err)
	}
	restarted, err := device.Restart()
	if err != nil {
		t.Fatal(err)
	}
	after, err := Inspect(restarted, data, 0, 4)
	if err != nil || after != (Report{CatalogPresent: true, Protected: false}) {
		t.Fatalf("after durable restart=(%+v,%v)", after, err)
	}
	if got := readPage(t, restarted, data, 4); !bytes.Equal(got, oldPage) {
		t.Fatalf("retired raw page was modified: before=%x after=%x", oldPage, got)
	}
	if got, err := Inspect(restarted, data, 0, 3); err != nil || got != (Report{CatalogPresent: true, Protected: true}) {
		t.Fatalf("predecessor remains protected=(%+v,%v)", got, err)
	}
	if got, err := Inspect(restarted, data, 0, 0); err != nil || got != (Report{CatalogPresent: true, Protected: true}) {
		t.Fatalf("catalog remains protected=(%+v,%v)", got, err)
	}
}

func FuzzInspectMatchesCompleteReferenceModel(f *testing.F) {
	for candidate := byte(0); candidate < 8; candidate++ {
		f.Add(candidate)
	}
	f.Fuzz(func(t *testing.T, candidate byte) {
		layout := testLayout()
		device := newTraced()
		seedTwoLeafTree(t, device, layout, 0, 1)
		id := int64(candidate % 8)
		wantProtected := id <= 3
		got, err := Inspect(device, layout, 0, id)
		want := Report{CatalogPresent: true, Protected: wantProtected}
		if err != nil || got != want {
			t.Fatalf("candidate=%d Inspect=(%+v,%v) want=%+v", id, got, err, want)
		}
		if wantReads := expectedBlocks(layout, 0, 1, 2, 3); !reflect.DeepEqual(device.reads, wantReads) {
			t.Fatalf("candidate=%d read trace=%v want=%v", id, device.reads, wantReads)
		}
		wantTrace := append([]int64(nil), device.reads...)
		device.reads = nil
		pager, openErr := storagepageio.Open(device, layout)
		if openErr != nil {
			t.Fatal(openErr)
		}
		var callbackReads []int64
		from, fromErr := InspectFrom(func(pageID int64) ([]byte, error) {
			callbackReads = append(callbackReads, pageID)
			return pager.ReadPage(pageID)
		}, layout, 0, id)
		if fromErr != nil || from != got || !reflect.DeepEqual(callbackReads, []int64{0, 1, 2, 3}) {
			t.Fatalf("candidate=%d InspectFrom=(%+v,%v) callback trace=%v", id, from, fromErr, callbackReads)
		}
		if wantReads := expectedBlocks(layout, 0, 1, 2, 3); !reflect.DeepEqual(device.reads, wantReads) || !reflect.DeepEqual(wantTrace, wantReads) {
			t.Fatalf("candidate=%d callback block trace=%v want=%v prior=%v", id, device.reads, wantReads, wantTrace)
		}
		if len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("candidate=%d mutated device: writes=%v flushes=%d", id, device.writes, device.flushes)
		}
	})
}

func seedRetirementTree(t *testing.T, device blockdevicecontract.Device, data, checkpoint storagepagelayout.Layout) {
	t.Helper()
	catalog, err := storagebplusrootpage.Encode(actualDataWidth, 1)
	if err != nil {
		t.Fatal(err)
	}
	parent, err := storagebplusinternalpage.Encode(actualDataWidth, storagebplusinternalpage.Internal{
		LeftPage: 2,
		Separators: []storagebplusinternalpage.Separator{
			{Key: []byte("m"), RightPage: 3},
			{Key: []byte("t"), RightPage: 4},
			{Key: []byte("z"), RightPage: 5},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	leaf := func(next int64, key, value string) []byte {
		t.Helper()
		entries := []storagebplusleafpage.Entry(nil)
		if key != "" {
			entries = []storagebplusleafpage.Entry{{Key: []byte(key), Value: []byte(value)}}
		}
		image, encodeErr := storagebplusleafpage.Encode(actualDataWidth, storagebplusleafpage.Leaf{NextPage: next, Entries: entries})
		if encodeErr != nil {
			t.Fatal(encodeErr)
		}
		return image
	}
	pages := map[int64][]byte{
		0: catalog,
		1: parent,
		2: leaf(3, "b", "leftmost"),
		3: leaf(4, "n", "middle"),
		4: leaf(5, "", ""),
		5: leaf(storagebplusleafpage.NoNextPage, "zz", "right"),
	}
	pager, err := storagepageio.Open(device, data)
	if err != nil {
		t.Fatal(err)
	}
	for id, image := range pages {
		if _, err := pager.WritePage(id, image); err != nil {
			t.Fatalf("seed data page %d: %v", id, err)
		}
	}
	ready, err := storagewalcheckpointslot.Stage(storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1})
	if err != nil {
		t.Fatal(err)
	}
	ready[storagewalcheckpointslot.GuardOffset] = 0
	checkpointPager, err := storagepageio.Open(device, checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := checkpointPager.WritePage(0, ready); err != nil {
		t.Fatal(err)
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
}

func readPage(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout, id int64) []byte {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	image, err := pager.ReadPage(id)
	if err != nil {
		t.Fatal(err)
	}
	return image
}

func TestInspectFromUsesCompleteCallerViewEvenAfterCandidate(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	seedTwoLeafTree(t, device, layout, 0, 1)
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	var pages []int64
	read := func(id int64) ([]byte, error) {
		pages = append(pages, id)
		return pager.ReadPage(id)
	}
	got, err := InspectFrom(read, layout, 0, 1)
	if err != nil || got != (Report{CatalogPresent: true, Protected: true}) || !reflect.DeepEqual(pages, []int64{0, 1, 2, 3}) {
		t.Fatalf("InspectFrom=(%+v,%v), reads=%v", got, err, pages)
	}
}

func TestInspectFromCandidateRangePrecedesNilReader(t *testing.T) {
	layout := testLayout()
	invalidLayout := layout
	invalidLayout.PageCount = 0
	if got, err := InspectFrom(nil, invalidLayout, 0, 1); err != storagepagelayout.ErrInvalidLayout || got != (Report{}) {
		t.Fatalf("invalid layout over nil reader=(%+v,%v)", got, err)
	}
	if got, err := InspectFrom(nil, layout, 0, -1); err != storagepagelayout.ErrInvalidPage || got != (Report{}) {
		t.Fatalf("invalid candidate over nil reader=(%+v,%v)", got, err)
	}
	if got, err := InspectFrom(nil, layout, 0, 1); err != storagebplusimagevalidation.ErrTreeReader || got != (Report{}) {
		t.Fatalf("nil reader=(%+v,%v)", got, err)
	}
}

func TestInspectFromDoesNotHideCorruptionAfterCandidate(t *testing.T) {
	layout := testLayout()
	device := newTraced()
	seedTwoLeafTree(t, device, layout, 0, 1)
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	broken := make([]byte, testWidth)
	broken[0] = 0xff
	if _, err := pager.WritePage(3, broken); err != nil {
		t.Fatal(err)
	}
	reads := make([]int64, 0, 5)
	got, err := InspectFrom(func(id int64) ([]byte, error) {
		reads = append(reads, id)
		return pager.ReadPage(id)
	}, layout, 0, 2)
	if err == nil || got != (Report{}) || !reflect.DeepEqual(reads, []int64{0, 1, 2, 3}) {
		t.Fatalf("candidate short-circuited complete validation: (%+v,%v) reads=%v", got, err, reads)
	}
}

func TestInspectFromForwardsFirstReaderFailure(t *testing.T) {
	layout := testLayout()
	failure := errors.New("injected callback failure")
	reads := 0
	got, err := InspectFrom(func(int64) ([]byte, error) { reads++; return nil, failure }, layout, 0, 1)
	if err != failure || got != (Report{}) || reads != 1 {
		t.Fatalf("reader failure=(%+v,%v), reads=%d", got, err, reads)
	}
}

func wideTestLayout() storagepagelayout.Layout {
	return storagepagelayout.Layout{
		Geometry:      blockdevicecontract.Geometry{BlockCount: 80, BytesPerBlock: 32},
		FirstBlock:    5,
		PageCount:     8,
		BlocksPerPage: 4,
	}
}

func seedWideRootLeafTree(t *testing.T, device *tracedDevice, layout storagepagelayout.Layout) map[int64][]byte {
	t.Helper()
	catalog, err := storagebplusrootpage.Encode(actualDataWidth, 1)
	if err != nil {
		t.Fatal(err)
	}
	leaf, err := storagebplusleafpage.Encode(actualDataWidth, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	putPage(t, device, layout, 0, catalog)
	putPage(t, device, layout, 1, leaf)
	device.reads, device.writes = nil, nil
	device.flushes = 0
	return map[int64][]byte{0: catalog, 1: leaf}
}

func TestInspectFromMatchesDeviceAtAdmittedLayoutWidth(t *testing.T) {
	layout := wideTestLayout()
	device := &tracedDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failAt: -1, shortAt: -1}
	pages := seedWideRootLeafTree(t, device, layout)
	deviceResult, deviceErr := Inspect(device, layout, 0, 7)
	var callbackReads []int64
	callbackResult, callbackErr := InspectFrom(func(id int64) ([]byte, error) {
		callbackReads = append(callbackReads, id)
		return pages[id], nil
	}, layout, 0, 7)
	if deviceErr != nil || callbackErr != nil || deviceResult != callbackResult || deviceResult != (Report{CatalogPresent: true, Protected: false}) {
		t.Fatalf("device=(%+v,%v), callback=(%+v,%v)", deviceResult, deviceErr, callbackResult, callbackErr)
	}
	if !reflect.DeepEqual(callbackReads, []int64{0, 1}) || !reflect.DeepEqual(device.reads, expectedBlocks(layout, 0, 1)) {
		t.Fatalf("callback trace=%v device trace=%v", callbackReads, device.reads)
	}
}

func TestInspectFromAdmitsCatalogAddressAndWidthBeforeTreeWalk(t *testing.T) {
	layout := wideTestLayout()
	var reads []int64
	if report, err := InspectFrom(func(id int64) ([]byte, error) {
		reads = append(reads, id)
		return make([]byte, int(actualDataWidth)), nil
	}, layout, layout.PageCount, 1); err != storagepagelayout.ErrInvalidPage || report != (Report{}) || len(reads) != 0 {
		t.Fatalf("out-of-layout catalog=(%+v,%v), reads=%v", report, err, reads)
	}
	layout.PageCount = 8
	wrongWidthCatalog, err := storagebplusrootpage.Encode(testWidth, 1)
	if err != nil {
		t.Fatal(err)
	}
	wrongWidthLeaf, err := storagebplusleafpage.Encode(testWidth, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	wrongWidthPages := map[int64][]byte{0: wrongWidthCatalog, 1: wrongWidthLeaf}
	reads = nil
	if report, err := InspectFrom(func(id int64) ([]byte, error) {
		reads = append(reads, id)
		return wrongWidthPages[id], nil
	}, layout, 0, 7); err != ErrCatalogWidth || report != (Report{}) || !reflect.DeepEqual(reads, []int64{0}) {
		t.Fatalf("smaller catalog=(%+v,%v), reads=%v", report, err, reads)
	}
}

func TestInspectFromRejectsEveryOutOfLayoutReachableAddressBeforeForwarding(t *testing.T) {
	layout := testLayout()
	validLeaf, err := storagebplusleafpage.Encode(testWidth, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		name      string
		rootID    int64
		root      []byte
		leftID    int64
		left      []byte
		candidate int64
		wantReads []int64
	}{
		{name: "root", rootID: 8, candidate: 4, wantReads: []int64{0}},
		{name: "internal-right-leaf-after-candidate", rootID: 1, leftID: 2, left: validLeaf, candidate: 2, wantReads: []int64{0, 1, 2}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			catalog, encodeErr := storagebplusrootpage.Encode(testWidth, tc.rootID)
			if encodeErr != nil {
				t.Fatal(encodeErr)
			}
			pages := map[int64][]byte{0: catalog}
			if tc.name == "internal-right-leaf-after-candidate" {
				tc.root, encodeErr = storagebplusinternalpage.Encode(testWidth, storagebplusinternalpage.Internal{
					LeftPage: tc.leftID, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 8}},
				})
				if encodeErr != nil {
					t.Fatal(encodeErr)
				}
				pages[1], pages[2] = tc.root, tc.left
			}
			var reads []int64
			report, inspectErr := InspectFrom(func(id int64) ([]byte, error) {
				reads = append(reads, id)
				image, ok := pages[id]
				if !ok {
					t.Fatalf("out-of-layout callback forwarded page %d", id)
				}
				return image, nil
			}, layout, 0, tc.candidate)
			if inspectErr != storagepagelayout.ErrInvalidPage || report != (Report{}) || !reflect.DeepEqual(reads, tc.wantReads) {
				t.Fatalf("InspectFrom=(%+v,%v), reads=%v want %v", report, inspectErr, reads, tc.wantReads)
			}
		})
	}
}

package storagebplusemptyrightleafcapture

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusdevicevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-device-validation"
	storagebplusemptyrightleafplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-empty-right-leaf-plan"
	storagebplusimagevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

const (
	pageWidth     int64 = 128
	blockWidth    int64 = 8
	blocksPerPage int64 = pageWidth / blockWidth
	firstBlock    int64 = 10
)

var errInjectedRead = errors.New("injected block read refusal")

type observedDevice struct {
	inner    blockdevicecontract.Device
	reads    []int64
	readHits map[int64]int
	failAt   int
	failID   int64
	writes   int
	flushes  int
}

func (device *observedDevice) Geometry() blockdevicecontract.Geometry { return device.inner.Geometry() }
func (device *observedDevice) ReadBlock(id int64) ([]byte, error) {
	device.reads = append(device.reads, id)
	device.readHits[id]++
	if id == device.failID && device.readHits[id] == device.failAt {
		return nil, errInjectedRead
	}
	return device.inner.ReadBlock(id)
}
func (device *observedDevice) WriteBlock(id int64, data []byte) error {
	device.writes++
	return device.inner.WriteBlock(id, data)
}
func (device *observedDevice) Flush() error {
	device.flushes++
	return device.inner.Flush()
}

type fixture struct {
	device *memoryblockdevice.Memory
	layout storagepagelayout.Layout
	pages  map[int64][]byte
}

func makeFixture(t *testing.T) fixture {
	t.Helper()
	geometry := blockdevicecontract.Geometry{BlockCount: 512, BytesPerBlock: blockWidth}
	device, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	layout := storagepagelayout.Layout{
		Geometry: geometry, FirstBlock: firstBlock, PageCount: 8, BlocksPerPage: blocksPerPage,
	}
	parent, err := storagebplusinternalpage.Encode(pageWidth, storagebplusinternalpage.Internal{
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
	catalog, err := storagebplusrootpage.Encode(pageWidth, 1)
	if err != nil {
		t.Fatal(err)
	}
	leaf := func(next int64, entries ...storagebplusleafpage.Entry) []byte {
		t.Helper()
		image, err := storagebplusleafpage.Encode(pageWidth, storagebplusleafpage.Leaf{NextPage: next, Entries: entries})
		if err != nil {
			t.Fatal(err)
		}
		return image
	}
	pages := map[int64][]byte{
		0: catalog,
		1: parent,
		2: leaf(3, storagebplusleafpage.Entry{Key: []byte("b"), Value: []byte("leftmost")}),
		3: leaf(4, storagebplusleafpage.Entry{Key: []byte("n"), Value: []byte("left")}),
		4: leaf(5),
		5: leaf(storagebplusleafpage.NoNextPage, storagebplusleafpage.Entry{Key: []byte("zz"), Value: []byte("right")}),
	}
	for id, image := range pages {
		writePage(t, device, layout, id, image)
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	return fixture{device: device, layout: layout, pages: pages}
}

func writePage(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout, page int64, image []byte) {
	t.Helper()
	span, err := layout.Span(page)
	if err != nil {
		t.Fatal(err)
	}
	for offset := int64(0); offset < span.BlockCount; offset++ {
		start := int(offset * blockWidth)
		if err := device.WriteBlock(span.FirstBlock+offset, image[start:start+int(blockWidth)]); err != nil {
			t.Fatal(err)
		}
	}
}

func traced(inner blockdevicecontract.Device) *observedDevice {
	return &observedDevice{
		inner: inner, readHits: make(map[int64]int), failID: -1,
	}
}

func blockTrace(pages ...int64) []int64 {
	var result []int64
	for _, page := range pages {
		for offset := int64(0); offset < blocksPerPage; offset++ {
			result = append(result, firstBlock+page*blocksPerPage+offset)
		}
	}
	return result
}

func assertReadOnly(t *testing.T, observed *observedDevice) {
	t.Helper()
	if observed.writes != 0 || observed.flushes != 0 {
		t.Fatalf("Plan performed writes=%d flushes=%d", observed.writes, observed.flushes)
	}
}

func TestPlanCapturesPrecedingSiblingAfterWholeTreeValidation(t *testing.T) {
	f := makeFixture(t)
	// Restart proves the operation consumes a durable device image, not a caller-held page map.
	durable, err := f.device.Restart()
	if err != nil {
		t.Fatal(err)
	}
	device := traced(durable)
	key := []byte("u")
	keyBefore := append([]byte(nil), key...)
	got, err := Plan(device, f.layout, 0, key)
	if err != nil {
		t.Fatalf("Plan refused valid selected right leaf: %v", err)
	}
	want, err := storagebplusemptyrightleafplan.Remove(1, 3, 4, 2, f.pages[1], f.pages[3], f.pages[4])
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("plan=%+v want=%+v", got, want)
	}
	wantTrace := blockTrace(0, 1, 2, 3, 4, 5, 0, 1, 4, 3)
	if !reflect.DeepEqual(device.reads, wantTrace) {
		t.Fatalf("reads=%v want=%v", device.reads, wantTrace)
	}
	if !bytes.Equal(key, keyBefore) {
		t.Fatal("Plan changed the search key")
	}
	assertReadOnly(t, device)
	got.Images[0].Image[0] ^= 0xff
	got.Images[1].Image[0] ^= 0xff
	device2 := traced(durable)
	again, err := Plan(device2, f.layout, 0, keyBefore)
	if err != nil || !reflect.DeepEqual(again, want) {
		t.Fatalf("detached plan changed durable source: %+v/%v", again, err)
	}
}

func TestRootLeafAndLeftmostLeafUseTypedRefusals(t *testing.T) {
	t.Run("root leaf", func(t *testing.T) {
		f := makeFixture(t)
		rootLeaf, err := storagebplusleafpage.Encode(pageWidth, storagebplusleafpage.Leaf{
			NextPage: storagebplusleafpage.NoNextPage,
			Entries:  []storagebplusleafpage.Entry{{Key: []byte("k"), Value: []byte("value")}},
		})
		if err != nil {
			t.Fatal(err)
		}
		catalog, err := storagebplusrootpage.Encode(pageWidth, 2)
		if err != nil {
			t.Fatal(err)
		}
		writePage(t, f.device, f.layout, 0, catalog)
		writePage(t, f.device, f.layout, 2, rootLeaf)
		if err := f.device.Flush(); err != nil {
			t.Fatal(err)
		}
		device := traced(f.device)
		got, err := Plan(device, f.layout, 0, []byte("k"))
		if err != ErrRootLeaf || !reflect.DeepEqual(got, storagebplusemptyrightleafplan.Result{}) {
			t.Fatalf("root leaf=(%+v,%v)", got, err)
		}
		if !reflect.DeepEqual(device.reads, blockTrace(0, 2, 0, 2)) {
			t.Fatalf("root leaf reads=%v", device.reads)
		}
		assertReadOnly(t, device)
	})
	t.Run("leftmost child", func(t *testing.T) {
		f := makeFixture(t)
		device := traced(f.device)
		got, err := Plan(device, f.layout, 0, []byte("a"))
		if err != storagebplusemptyrightleafplan.ErrRightOrdinal || !reflect.DeepEqual(got, storagebplusemptyrightleafplan.Result{}) {
			t.Fatalf("leftmost=(%+v,%v)", got, err)
		}
		if !reflect.DeepEqual(device.reads, blockTrace(0, 1, 2, 3, 4, 5, 0, 1, 2)) {
			t.Fatalf("leftmost reads=%v", device.reads)
		}
		assertReadOnly(t, device)
	})
}

func TestWholeTreeCorruptionWinsBeforeSelectedCapture(t *testing.T) {
	f := makeFixture(t)
	corrupt := make([]byte, pageWidth)
	writePage(t, f.device, f.layout, 5, corrupt)
	if err := f.device.Flush(); err != nil {
		t.Fatal(err)
	}
	device := traced(f.device)
	got, err := Plan(device, f.layout, 0, []byte("u"))
	if err != storageslottedpage.ErrPageMagic || !reflect.DeepEqual(got, storagebplusemptyrightleafplan.Result{}) {
		t.Fatalf("corruption=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(device.reads, blockTrace(0, 1, 2, 3, 4, 5)) {
		t.Fatalf("corruption reads=%v", device.reads)
	}
	assertReadOnly(t, device)
}

func TestLaterPrecedingSiblingReadRefusalIsPreserved(t *testing.T) {
	f := makeFixture(t)
	device := traced(f.device)
	device.failID = firstBlock + 3*blocksPerPage
	device.failAt = 2 // Validation read it once; the later sibling capture reads it again.
	got, err := Plan(device, f.layout, 0, []byte("u"))
	if err != errInjectedRead || !reflect.DeepEqual(got, storagebplusemptyrightleafplan.Result{}) {
		t.Fatalf("sibling refusal=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(device.reads, append(blockTrace(0, 1, 2, 3, 4, 5, 0, 1, 4), firstBlock+3*blocksPerPage)) {
		t.Fatalf("sibling refusal reads=%v", device.reads)
	}
	assertReadOnly(t, device)
}

func TestNonemptySelectedLeafPreservesPureRefusal(t *testing.T) {
	f := makeFixture(t)
	nonempty, err := storagebplusleafpage.Encode(pageWidth, storagebplusleafpage.Leaf{
		NextPage: 5, Entries: []storagebplusleafpage.Entry{{Key: []byte("u"), Value: []byte("not empty")}},
	})
	if err != nil {
		t.Fatal(err)
	}
	writePage(t, f.device, f.layout, 4, nonempty)
	if err := f.device.Flush(); err != nil {
		t.Fatal(err)
	}
	device := traced(f.device)
	got, err := Plan(device, f.layout, 0, []byte("u"))
	if err != storagebplusemptyrightleafplan.ErrRightNotEmpty || !reflect.DeepEqual(got, storagebplusemptyrightleafplan.Result{}) {
		t.Fatalf("nonempty right=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(device.reads, blockTrace(0, 1, 2, 3, 4, 5, 0, 1, 4, 3)) {
		t.Fatalf("nonempty reads=%v", device.reads)
	}
	assertReadOnly(t, device)
}

func TestPlanRejectsVacantCatalogAfterWholeTreeCheck(t *testing.T) {
	f := makeFixture(t)
	vacant := make([]byte, pageWidth)
	writePage(t, f.device, f.layout, 0, vacant)
	if err := f.device.Flush(); err != nil {
		t.Fatal(err)
	}
	device := traced(f.device)
	got, err := Plan(device, f.layout, 0, []byte("u"))
	if err != storagebpluscataloglookup.ErrVacantCatalog || !reflect.DeepEqual(got, storagebplusemptyrightleafplan.Result{}) {
		t.Fatalf("vacant catalog=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(device.reads, blockTrace(0, 0)) {
		t.Fatalf("vacant reads=%v", device.reads)
	}
	assertReadOnly(t, device)
}

func TestAllTreeReadErrorsPreserveZeroAndReadOnlyBehavior(t *testing.T) {
	f := makeFixture(t)
	device := traced(f.device)
	device.failID = firstBlock + 5*blocksPerPage
	device.failAt = 1
	got, err := Plan(device, f.layout, 0, []byte("u"))
	if err != errInjectedRead || !reflect.DeepEqual(got, storagebplusemptyrightleafplan.Result{}) {
		t.Fatalf("whole tree read error=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(device.reads, append(blockTrace(0, 1, 2, 3, 4), firstBlock+5*blocksPerPage)) {
		t.Fatalf("whole tree failure reads=%v", device.reads)
	}
	assertReadOnly(t, device)
}

func TestFixtureTreeIsAcceptedByIndependentImageValidator(t *testing.T) {
	f := makeFixture(t)
	report, err := storagebplusdevicevalidation.Validate(f.device, f.layout, 0)
	if err != nil || report.Pages != 5 || report.Leaves != 4 {
		t.Fatalf("fixture report=%+v err=%v", report, err)
	}
	imagePages := make(map[int64][]byte, len(f.pages)-1)
	for id, image := range f.pages {
		if id != 0 {
			imagePages[id] = image
		}
	}
	report, err = storagebplusimagevalidation.Validate(0, f.pages[0], imagePages)
	if err != nil || report.Pages != 5 {
		t.Fatalf("captured fixture report=%+v err=%v", report, err)
	}
}

func FuzzPlanAgainstIndependentPurePlan(f *testing.F) {
	for _, key := range [][]byte{[]byte("u"), []byte("v"), []byte("w"), []byte("x"), []byte("y")} {
		f.Add(key)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 8 {
			t.Skip()
		}
		key := []byte("u")
		if len(input) > 0 {
			key[0] += input[0] % 5
		}
		fxt := makeFixture(t)
		device := traced(fxt.device)
		got, err := Plan(device, fxt.layout, 0, key)
		if err != nil {
			t.Fatalf("Plan refused valid selected right leaf: %v", err)
		}
		want, err := storagebplusemptyrightleafplan.Remove(1, 3, 4, 2, fxt.pages[1], fxt.pages[3], fxt.pages[4])
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(got, want) {
			t.Fatalf("key=%q got=%+v want=%+v", key, got, want)
		}
		assertReadOnly(t, device)
	})
}

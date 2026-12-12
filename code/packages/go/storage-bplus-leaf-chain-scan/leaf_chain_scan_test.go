package storagebplusleafchainscan

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math/rand"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddsimulator "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-simulator"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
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

func newMemory(blocks, width int64) *memoryDevice {
	return &memoryDevice{geometry: blockdevicecontract.Geometry{BlockCount: blocks, BytesPerBlock: width}, blocks: map[int64][]byte{}, failBlock: -1}
}
func (d *memoryDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *memoryDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if block == d.failBlock {
		return nil, d.fail
	}
	if data, ok := d.blocks[block]; ok {
		return append([]byte(nil), data...), nil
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
func (d *memoryDevice) Flush() error { return nil }

func scanLayout(blocks, width, first, pages, blocksPerPage int64) storagepagelayout.Layout {
	return storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: blocks, BytesPerBlock: width}, FirstBlock: first, PageCount: pages, BlocksPerPage: blocksPerPage}
}
func putPage(t *testing.T, d *memoryDevice, l storagepagelayout.Layout, id int64, page []byte) {
	t.Helper()
	span, err := l.Span(id)
	if err != nil {
		t.Fatal(err)
	}
	for i := int64(0); i < span.BlockCount; i++ {
		start := int(i * l.Geometry.BytesPerBlock)
		end := start + int(l.Geometry.BytesPerBlock)
		if err := d.WriteBlock(span.FirstBlock+i, page[start:end]); err != nil {
			t.Fatal(err)
		}
	}
}

func leafPage(t *testing.T, width int, next int64, entries ...storagebplusleafpage.Entry) []byte {
	t.Helper()
	page, err := storagebplusleafpage.Encode(int64(width), storagebplusleafpage.Leaf{NextPage: next, Entries: entries})
	if err != nil {
		t.Fatal(err)
	}
	return page
}
func entry(key, value string) storagebplusleafpage.Entry {
	return storagebplusleafpage.Entry{Key: []byte(key), Value: []byte(value)}
}
func assertEntries(t *testing.T, got, want []storagebplusleafpage.Entry) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("entry count %d want %d", len(got), len(want))
	}
	for i := range got {
		if !bytes.Equal(got[i].Key, want[i].Key) || !bytes.Equal(got[i].Value, want[i].Value) {
			t.Fatalf("entry %d got=%#v want=%#v", i, got[i], want[i])
		}
	}
}

func TestScanLinearChainAcrossEmptyLeaves(t *testing.T) {
	l := scanLayout(16, 64, 0, 8, 2)
	d := newMemory(16, 64)
	putPage(t, d, l, 0, leafPage(t, 128, 1, entry("a", "A"), entry("b", "B")))
	putPage(t, d, l, 1, leafPage(t, 128, 2))
	putPage(t, d, l, 2, leafPage(t, 128, storagebplusleafpage.NoNextPage, entry("c", "C"), entry("d", "D")))
	d.reads = nil
	d.writes = 0
	got, err := Scan(d, l, 0, 3)
	if err != nil {
		t.Fatal(err)
	}
	assertEntries(t, got, []storagebplusleafpage.Entry{entry("a", "A"), entry("b", "B"), entry("c", "C")})
	if !reflect.DeepEqual(d.reads, []int64{0, 1, 2, 3, 4, 5}) || d.writes != 0 {
		t.Fatalf("effects reads=%v writes=%d", d.reads, d.writes)
	}
}

func TestScanStopsAtLimitBeforeFollowingNext(t *testing.T) {
	l := scanLayout(12, 128, 0, 6, 2)
	d := newMemory(12, 128)
	putPage(t, d, l, 0, leafPage(t, 256, 1, entry("a", "A"), entry("b", "B")))
	putPage(t, d, l, 1, leafPage(t, 256, storagebplusleafpage.NoNextPage, entry("c", "C")))
	d.reads = nil
	got, err := Scan(d, l, 0, 2)
	if err != nil {
		t.Fatal(err)
	}
	assertEntries(t, got, []storagebplusleafpage.Entry{entry("a", "A"), entry("b", "B")})
	if !reflect.DeepEqual(d.reads, []int64{0, 1}) {
		t.Fatalf("limit did not stop in current page: %v", d.reads)
	}
}

func TestChainOrderAcrossEmptyLeaves(t *testing.T) {
	for _, last := range []string{"a", "0"} {
		t.Run(last, func(t *testing.T) {
			l := scanLayout(6, 128, 0, 3, 1)
			d := newMemory(6, 128)
			putPage(t, d, l, 0, leafPage(t, 128, 1, entry("a", "first")))
			putPage(t, d, l, 1, leafPage(t, 128, 2))
			putPage(t, d, l, 2, leafPage(t, 128, storagebplusleafpage.NoNextPage, entry(last, "last")))
			d.reads = nil
			got, err := Scan(d, l, 0, 8)
			if got != nil || !errors.Is(err, ErrLeafChainOrder) || !reflect.DeepEqual(d.reads, []int64{0, 1, 2}) {
				t.Fatalf("boundary not rejected atomically: %#v %v reads=%v", got, err, d.reads)
			}
		})
	}
}

func TestCycleRefusalBeforeRepeatedRead(t *testing.T) {
	l := scanLayout(4, 128, 0, 4, 1)
	d := newMemory(4, 128)
	putPage(t, d, l, 0, leafPage(t, 128, 1, entry("a", "A")))
	putPage(t, d, l, 1, leafPage(t, 128, 0, entry("b", "B")))
	d.reads = nil
	got, err := Scan(d, l, 0, 8)
	if got != nil || !errors.Is(err, ErrLeafCycle) || !reflect.DeepEqual(d.reads, []int64{0, 1}) {
		t.Fatalf("cycle not stopped before repeat read: %#v %v reads=%v", got, err, d.reads)
	}
}

func TestDepthAndTerminalBoundary(t *testing.T) {
	for _, terminal := range []bool{true, false} {
		pages := int64(MaxScanLeaves + 1)
		l := scanLayout(pages, 128, 0, pages, 1)
		d := newMemory(pages, 128)
		for id := int64(0); id < MaxScanLeaves; id++ {
			next := id + 1
			if terminal && id == MaxScanLeaves-1 {
				next = storagebplusleafpage.NoNextPage
			}
			putPage(t, d, l, id, leafPage(t, 128, next))
		}
		d.reads = nil
		got, err := Scan(d, l, 0, 1)
		if terminal {
			if err != nil || got != nil || len(d.reads) != MaxScanLeaves {
				t.Fatalf("terminal at depth failed: %#v %v reads=%d", got, err, len(d.reads))
			}
		} else {
			if got != nil || !errors.Is(err, ErrScanDepth) || len(d.reads) != MaxScanLeaves {
				t.Fatalf("depth did not stop after 64 reads: %#v %v reads=%d", got, err, len(d.reads))
			}
		}
	}
}

func TestLimitBoundsAndMaximumEntries(t *testing.T) {
	badLayout := storagepagelayout.Layout{}
	if got, err := Scan(nil, badLayout, 0, 0); got != nil || !errors.Is(err, ErrScanLimit) {
		t.Fatalf("limit-before-open precedence: %#v %v", got, err)
	}
	if got, err := Scan(nil, badLayout, 0, MaxScanEntries+1); got != nil || !errors.Is(err, ErrScanLimit) {
		t.Fatalf("upper limit: %#v %v", got, err)
	}
	const count = MaxScanEntries
	entries := make([]storagebplusleafpage.Entry, count)
	for i := range entries {
		key := []byte{byte(i >> 16), byte(i >> 8), byte(i)}
		entries[i] = storagebplusleafpage.Entry{Key: key}
	}
	page, err := storagebplusleafpage.Encode(storagepagelayout.MaxPageBytes, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: entries})
	if err != nil {
		t.Fatal(err)
	}
	l := scanLayout(1, storagepagelayout.MaxPageBytes, 0, 1, 1)
	d := newMemory(1, storagepagelayout.MaxPageBytes)
	putPage(t, d, l, 0, page)
	d.reads = nil
	got, err := Scan(d, l, 0, MaxScanEntries)
	if err != nil || len(got) != MaxScanEntries || len(d.reads) != 1 {
		t.Fatalf("maximum entry scan: count=%d err=%v reads=%v", len(got), err, d.reads)
	}
}

func TestMalformedLaterPageAndReadFailureReturnNoPartialEntries(t *testing.T) {
	l := scanLayout(8, 64, 1, 3, 2)
	d := newMemory(8, 64)
	putPage(t, d, l, 0, leafPage(t, 128, 1, entry("a", "A")))
	putPage(t, d, l, 1, make([]byte, 128))
	d.reads = nil
	if got, err := Scan(d, l, 0, 8); got != nil || !errors.Is(err, storageslottedpage.ErrPageMagic) {
		t.Fatalf("later malformed page: %#v %v", got, err)
	}
	fault := errors.New("injected block read failure")
	d.reads = nil
	d.failBlock = 3
	d.fail = fault
	if got, err := Scan(d, l, 0, 8); got != nil || !errors.Is(err, fault) || !reflect.DeepEqual(d.reads, []int64{1, 2, 3}) {
		t.Fatalf("later read failure: %#v %v reads=%v", got, err, d.reads)
	}
}

func TestPagerAndLeafErrorsPreserved(t *testing.T) {
	l := scanLayout(2, 128, 0, 2, 1)
	d := newMemory(2, 128)
	if got, err := Scan(nil, l, 0, 1); got != nil || !errors.Is(err, storagepageio.ErrInvalidDevice) {
		t.Fatalf("pager open error: %#v %v", got, err)
	}
	if got, err := Scan(d, l, -1, 1); got != nil || !errors.Is(err, storagepagelayout.ErrInvalidPage) {
		t.Fatalf("first page error: %#v %v", got, err)
	}
	badLeaf, err := storageslottedpage.Encode(128, []storageslottedpage.Slot{{Live: true, Data: []byte("DBBL")}})
	if err != nil {
		t.Fatal(err)
	}
	putPage(t, d, l, 0, badLeaf)
	if got, err := Scan(d, l, 0, 1); got != nil || !errors.Is(err, storagebplusleafpage.ErrLeafHeader) {
		t.Fatalf("leaf error: %#v %v", got, err)
	}
}

func TestReturnedEntriesDetachedAndMemoryWritesAbsent(t *testing.T) {
	l := scanLayout(2, 128, 0, 2, 1)
	d := newMemory(2, 128)
	putPage(t, d, l, 0, leafPage(t, 128, storagebplusleafpage.NoNextPage, entry("key", "value")))
	d.reads = nil
	d.writes = 0
	first, err := Scan(d, l, 0, 2)
	if err != nil {
		t.Fatal(err)
	}
	first[0].Key[0] = 'X'
	first[0].Value[0] = 'Y'
	again, err := Scan(d, l, 0, 2)
	if err != nil {
		t.Fatal(err)
	}
	assertEntries(t, again, []storagebplusleafpage.Entry{entry("key", "value")})
	if d.writes != 0 {
		t.Fatalf("scan wrote %d blocks", d.writes)
	}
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

func TestActualHDDBacking(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 32, BytesPerBlock: 8}
	l := scanLayout(32, 8, 0, 4, 7)
	d := &hddBlocks{device: hddsimulator.New(), geometry: geometry}
	page := leafPage(t, 56, storagebplusleafpage.NoNextPage, storagebplusleafpage.Entry{Key: nil, Value: nil})
	for i := 0; i < 7; i++ {
		if err := d.WriteBlock(int64(i), page[i*8:(i+1)*8]); err != nil {
			t.Fatal(err)
		}
	}
	d.writes = 0
	got, err := Scan(d, l, 0, 4)
	if err != nil || len(got) != 1 || got[0].Key != nil || got[0].Value != nil || d.reads != 7 || d.writes != 0 {
		t.Fatalf("HDD scan: %#v %v reads=%d writes=%d", got, err, d.reads, d.writes)
	}
}

func TestSeededLinkedChainModel(t *testing.T) {
	rng := rand.New(rand.NewSource(1321))
	for run := 0; run < 1000; run++ {
		pageCount := 1 + rng.Intn(5)
		l := scanLayout(int64(pageCount), 512, 0, int64(pageCount), 1)
		d := newMemory(int64(pageCount), 512)
		var model []storagebplusleafpage.Entry
		for p := 0; p < pageCount; p++ {
			n := rng.Intn(4)
			entries := make([]storagebplusleafpage.Entry, n)
			for j := 0; j < n; j++ {
				key := []byte{byte(p), byte(j)}
				value := []byte{byte(rng.Intn(256))}
				entries[j] = storagebplusleafpage.Entry{Key: key, Value: value}
				model = append(model, entries[j])
			}
			next := storagebplusleafpage.NoNextPage
			if p+1 < pageCount {
				next = int64(p + 1)
			}
			putPage(t, d, l, int64(p), leafPage(t, 512, next, entries...))
		}
		d.reads = nil
		limit := 1 + rng.Intn(12)
		got, err := Scan(d, l, 0, limit)
		if err != nil {
			t.Fatal(err)
		}
		want := model
		if len(want) > limit {
			want = want[:limit]
		}
		assertEntries(t, got, want)
	}
}

func FuzzLeafChainMatchesLinearModel(f *testing.F) {
	f.Add([]byte{1, 2, 3, 4, 5, 6}, uint8(4))
	f.Add([]byte{}, uint8(1))
	f.Add(bytes.Repeat([]byte{0xff}, 64), uint8(8))
	f.Fuzz(func(t *testing.T, input []byte, rawLimit uint8) {
		if len(input) > 512 {
			t.Skip()
		}
		pageCount := 1
		if len(input) > 0 {
			pageCount = 1 + int(input[0]%4)
		}
		l := scanLayout(int64(pageCount), 512, 0, int64(pageCount), 1)
		d := newMemory(int64(pageCount), 512)
		var model []storagebplusleafpage.Entry
		for p := 0; p < pageCount; p++ {
			n := 0
			if p*2 < len(input) {
				n = int(input[p*2] % 4)
			}
			entries := make([]storagebplusleafpage.Entry, n)
			for j := 0; j < n; j++ {
				pos := (p*2 + j*2) % len(input)
				key := []byte{byte(p), byte(j), input[pos]}
				value := []byte{}
				if pos+1 < len(input) {
					value = []byte{input[pos+1]}
				}
				entries[j] = storagebplusleafpage.Entry{Key: key, Value: value}
				model = append(model, entries[j])
			}
			next := storagebplusleafpage.NoNextPage
			if p+1 < pageCount {
				next = int64(p + 1)
			}
			putPage(t, d, l, int64(p), leafPage(t, 512, next, entries...))
		}
		limit := 1 + int(rawLimit)%8
		got, err := Scan(d, l, 0, limit)
		if err != nil {
			t.Fatal(err)
		}
		want := model
		if len(want) > limit {
			want = want[:limit]
		}
		assertEntries(t, got, want)
	})
}

func threeByteKey(value uint32) []byte {
	out := make([]byte, 3)
	out[0] = byte(value >> 16)
	out[1] = byte(value >> 8)
	out[2] = byte(value)
	return out
}
func childWireForTest(page int64) []byte {
	out := make([]byte, 8)
	binary.LittleEndian.PutUint64(out, uint64(page)+1)
	return out
}

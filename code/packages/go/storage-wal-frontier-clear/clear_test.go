package storagewalfrontierclear

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewaldatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout"
	storagewalfrontierprefix "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix"
)

var errWrite = errors.New("scripted write refusal")
var errFlush = errors.New("scripted barrier refusal")

type testDevice struct {
	geometry blockdevicecontract.Geometry
	blocks   map[int64][]byte
	reads    []int64
	writes   []int64
	failAt   int64
	flushErr error
	flushes  int
}

func (device *testDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }
func (device *testDevice) ReadBlock(block int64) ([]byte, error) {
	device.reads = append(device.reads, block)
	return bytes.Clone(device.blocks[block]), nil
}
func (device *testDevice) WriteBlock(block int64, data []byte) error {
	if int64(len(device.writes)) == device.failAt {
		return errWrite
	}
	device.writes = append(device.writes, block)
	device.blocks[block] = bytes.Clone(data)
	return nil
}
func (device *testDevice) Flush() error {
	device.flushes++
	return device.flushErr
}

func layouts() (storagepagelayout.Layout, storagepagelayout.Layout) {
	geometry := blockdevicecontract.Geometry{BlockCount: 64, BytesPerBlock: 8}
	log := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 4, BlocksPerPage: 8}
	data := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 32, PageCount: 1, BlocksPerPage: 1}
	return log, data
}

func newDevice() *testDevice {
	log, _ := layouts()
	device := &testDevice{geometry: log.Geometry, blocks: make(map[int64][]byte), failAt: -1}
	for block := int64(0); block < log.Geometry.BlockCount; block++ {
		value := make([]byte, log.Geometry.BytesPerBlock)
		for index := range value {
			value[index] = byte((int(block)*17+index*31)%251 + 1)
		}
		device.blocks[block] = value
	}
	return device
}

func image(device *testDevice, count int64) [][]byte {
	result := make([][]byte, count)
	for block := int64(0); block < count; block++ {
		result[block] = bytes.Clone(device.blocks[block])
	}
	return result
}

func TestClearSuffixWritesExactUnprotectedRange(t *testing.T) {
	log, data := layouts()
	for _, rank := range []uint64{0, 2, 3, 4} {
		device := newDevice()
		before := image(device, log.Geometry.BlockCount)
		got, err := ClearSuffix(device, log, data, rank)
		first := int64(rank)
		blocks := (log.PageCount - first) * log.BlocksPerPage
		want := Receipt{FirstPage: first, BlocksWritten: blocks, Acknowledged: true}
		if first == log.PageCount {
			want.BlocksWritten = 0
		}
		if err != nil || got != want {
			t.Fatalf("rank %d receipt=(%+v,%v) want=%+v", rank, got, err, want)
		}
		if len(device.reads) != 0 || device.flushes != btoi(blocks > 0) {
			t.Fatalf("rank %d reads=%v flushes=%d", rank, device.reads, device.flushes)
		}
		var wantWrites []int64
		for block := first * log.BlocksPerPage; block < log.PageCount*log.BlocksPerPage; block++ {
			wantWrites = append(wantWrites, block)
		}
		if !reflect.DeepEqual(device.writes, wantWrites) {
			t.Fatalf("rank %d writes=%v want=%v", rank, device.writes, wantWrites)
		}
		for block := int64(0); block < log.Geometry.BlockCount; block++ {
			if block >= first*log.BlocksPerPage && block < log.PageCount*log.BlocksPerPage {
				if !bytes.Equal(device.blocks[block], make([]byte, log.Geometry.BytesPerBlock)) {
					t.Fatalf("rank %d suffix block %d not zero", rank, block)
				}
			} else if !bytes.Equal(device.blocks[block], before[block]) {
				t.Fatalf("rank %d protected block %d changed", rank, block)
			}
		}
	}
}

func TestClearSuffixIsIdempotentAfterRetry(t *testing.T) {
	log, data := layouts()
	device := newDevice()
	first, err := ClearSuffix(device, log, data, 3)
	if err != nil || first != (Receipt{FirstPage: 3, BlocksWritten: 8, Acknowledged: true}) {
		t.Fatalf("first clear=(%+v,%v)", first, err)
	}
	firstWrites := append([]int64(nil), device.writes...)
	second, err := ClearSuffix(device, log, data, 3)
	if err != nil || second != first || !reflect.DeepEqual(device.writes[len(firstWrites):], firstWrites) || device.flushes != 2 {
		t.Fatalf("retry=(%+v,%v), writes=%v flushes=%d", second, err, device.writes, device.flushes)
	}
}

func TestClearSuffixStopsAtEveryLowerWriteRefusal(t *testing.T) {
	log, data := layouts()
	firstPage := int64(2)
	suffixBlocks := (log.PageCount - firstPage) * log.BlocksPerPage
	for failed := int64(0); failed < suffixBlocks; failed++ {
		device := newDevice()
		device.failAt = failed
		got, err := ClearSuffix(device, log, data, uint64(firstPage))
		want := Receipt{FirstPage: firstPage, BlocksWritten: failed}
		if got != want || err != errWrite || int64(len(device.writes)) != failed || device.flushes != 0 || len(device.reads) != 0 {
			t.Fatalf("write refusal %d receipt=(%+v,%v) writes=%v flush=%d", failed, got, err, device.writes, device.flushes)
		}
		for index, block := range device.writes {
			if block != firstPage*log.BlocksPerPage+int64(index) {
				t.Fatalf("write order=%v", device.writes)
			}
		}
	}
}

func TestClearSuffixPreservesPrefixAndReportsFlushFailure(t *testing.T) {
	log, data := layouts()
	device := newDevice()
	protected := image(device, 16)
	device.flushErr = errFlush
	got, err := ClearSuffix(device, log, data, 2)
	want := Receipt{FirstPage: 2, BlocksWritten: 16}
	if got != want || err != errFlush || device.flushes != 1 || len(device.reads) != 0 {
		t.Fatalf("flush refusal=(%+v,%v), writes=%d flush=%d reads=%v", got, err, len(device.writes), device.flushes, device.reads)
	}
	for block := int64(0); block < 16; block++ {
		if !bytes.Equal(device.blocks[block], protected[block]) {
			t.Fatalf("protected block %d changed", block)
		}
	}
}

func TestClearSuffixPreflightOrderAndRanks(t *testing.T) {
	log, data := layouts()
	badLog := log
	badLog.PageCount = 2
	device := newDevice()
	if got, err := ClearSuffix(device, badLog, data, 1); got != (Receipt{}) || err != storagewaldatalayout.ErrLogTooSmall || len(device.writes) != 0 {
		t.Fatalf("layout before rank=(%+v,%v)", got, err)
	}
	for _, rank := range []uint64{1, 5, ^uint64(0)} {
		device = newDevice()
		if got, err := ClearSuffix(device, log, data, rank); got != (Receipt{}) || err != storagewalfrontierprefix.ErrFrontierRank || len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("invalid rank %d=(%+v,%v)", rank, got, err)
		}
	}
	device = newDevice()
	device.geometry.BlockCount++
	if got, err := ClearSuffix(device, log, data, 2); got != (Receipt{}) || err != storagepageio.ErrGeometryMismatch || len(device.writes) != 0 {
		t.Fatalf("geometry mismatch=(%+v,%v)", got, err)
	}
	if got, err := ClearSuffix(nil, log, data, 2); got != (Receipt{}) || err != storagepageio.ErrInvalidDevice {
		t.Fatalf("nil device=(%+v,%v)", got, err)
	}
}

func FuzzClearSuffixReceipts(f *testing.F) {
	f.Add(uint64(0), uint8(0), false)
	f.Add(uint64(2), uint8(0), false)
	f.Add(uint64(2), uint8(3), false)
	f.Add(uint64(4), uint8(0), true)
	f.Add(uint64(1), uint8(0), false)
	f.Fuzz(func(t *testing.T, rawRank uint64, failure uint8, failFlush bool) {
		log, data := layouts()
		choices := []uint64{0, 1, 2, 3, 4, 5, ^uint64(0)}
		rank := choices[int(rawRank%uint64(len(choices)))]
		device := newDevice()
		first := int64(rank)
		if rank == 1 || rank > uint64(log.PageCount) {
			got, err := ClearSuffix(device, log, data, rank)
			if got != (Receipt{}) || err != storagewalfrontierprefix.ErrFrontierRank || len(device.writes) != 0 || device.flushes != 0 {
				t.Fatalf("invalid rank %d got=(%+v,%v)", rank, got, err)
			}
			return
		}
		if first == log.PageCount {
			got, err := ClearSuffix(device, log, data, rank)
			if got != (Receipt{FirstPage: first, Acknowledged: true}) || err != nil || device.flushes != 0 || len(device.writes) != 0 {
				t.Fatalf("empty suffix=(%+v,%v)", got, err)
			}
			return
		}
		count := (log.PageCount - first) * log.BlocksPerPage
		failureIndex := int64(failure) % (count + 1)
		device.failAt = -1
		if failureIndex < count && failure%2 == 0 {
			device.failAt = failureIndex
		}
		if failFlush {
			device.flushErr = errFlush
		}
		got, err := ClearSuffix(device, log, data, rank)
		if device.failAt >= 0 {
			want := Receipt{FirstPage: first, BlocksWritten: failureIndex}
			if got != want || err != errWrite || device.flushes != 0 {
				t.Fatalf("write model got=(%+v,%v) want=%+v", got, err, want)
			}
			return
		}
		if failFlush {
			want := Receipt{FirstPage: first, BlocksWritten: count}
			if got != want || err != errFlush || device.flushes != 1 {
				t.Fatalf("flush model got=(%+v,%v) want=%+v", got, err, want)
			}
			return
		}
		want := Receipt{FirstPage: first, BlocksWritten: count, Acknowledged: true}
		if got != want || err != nil || device.flushes != 1 {
			t.Fatalf("complete model got=(%+v,%v) want=%+v", got, err, want)
		}
	})
}

func btoi(value bool) int {
	if value {
		return 1
	}
	return 0
}

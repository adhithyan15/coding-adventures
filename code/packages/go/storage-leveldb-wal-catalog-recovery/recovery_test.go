package storageleveldbwalcatalogrecovery

import (
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"slices"
	"sync"
	"testing"
	"testing/fstest"
	"time"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
)

type walFileInfo struct {
	name string
	size int64
}

func (info walFileInfo) Name() string       { return info.name }
func (info walFileInfo) Size() int64        { return info.size }
func (info walFileInfo) Mode() fs.FileMode  { return 0o600 }
func (info walFileInfo) ModTime() time.Time { return time.Time{} }
func (info walFileInfo) IsDir() bool        { return false }
func (info walFileInfo) Sys() any           { return nil }

type walFile struct {
	owner    *walDirectory
	name     string
	data     []byte
	statErr  error
	readErr  error
	closeErr error
	onStat   func()
}

func (file *walFile) Read([]byte) (int, error) { return 0, io.EOF }
func (file *walFile) Stat() (fs.FileInfo, error) {
	file.owner.record("stat:" + file.name)
	if file.onStat != nil {
		file.onStat()
	}
	if file.statErr != nil {
		return nil, file.statErr
	}
	return walFileInfo{name: file.name, size: int64(len(file.data))}, nil
}
func (file *walFile) ReadAt(destination []byte, offset int64) (int, error) {
	file.owner.record("read:" + file.name)
	if file.readErr != nil {
		return 0, file.readErr
	}
	if offset < 0 {
		return 0, errors.New("negative test offset")
	}
	if offset >= int64(len(file.data)) {
		return 0, io.EOF
	}
	n := copy(destination, file.data[offset:])
	if n != len(destination) {
		return n, io.EOF
	}
	return n, nil
}
func (file *walFile) Close() error {
	file.owner.recordClose(file.name)
	return file.closeErr
}

type walDirectory struct {
	mu        sync.Mutex
	files     map[string]*walFile
	openErrs  map[string]error
	events    []string
	active    int
	maxActive int
}

func newWALDirectory(files map[string]*walFile) *walDirectory {
	directory := &walDirectory{files: files, openErrs: make(map[string]error)}
	for _, file := range files {
		file.owner = directory
	}
	return directory
}

func (directory *walDirectory) Open(name string) (fs.File, error) {
	directory.mu.Lock()
	defer directory.mu.Unlock()
	directory.events = append(directory.events, "open:"+name)
	if err := directory.openErrs[name]; err != nil {
		return nil, err
	}
	file, ok := directory.files[name]
	if !ok {
		return nil, fs.ErrNotExist
	}
	directory.active++
	if directory.active > directory.maxActive {
		directory.maxActive = directory.active
	}
	return file, nil
}

func (directory *walDirectory) record(event string) {
	directory.mu.Lock()
	directory.events = append(directory.events, event)
	directory.mu.Unlock()
}

func (directory *walDirectory) recordClose(name string) {
	directory.mu.Lock()
	directory.events = append(directory.events, "close:"+name)
	directory.active--
	directory.mu.Unlock()
}

func (directory *walDirectory) trace() ([]string, int, int) {
	directory.mu.Lock()
	defer directory.mu.Unlock()
	return slices.Clone(directory.events), directory.maxActive, directory.active
}

func batch(sequence uint64, key, value []byte) []byte {
	wire := make([]byte, 12)
	binary.LittleEndian.PutUint64(wire[:8], sequence)
	binary.LittleEndian.PutUint32(wire[8:], 1)
	wire = append(wire, 1) // WriteBatch value operation.
	wire = appendVarint(wire, uint64(len(key)))
	wire = append(wire, key...)
	wire = appendVarint(wire, uint64(len(value)))
	return append(wire, value...)
}

func emptyBatch(sequence uint64) []byte {
	wire := make([]byte, 12)
	binary.LittleEndian.PutUint64(wire[:8], sequence)
	return wire
}

func appendVarint(wire []byte, value uint64) []byte {
	for value >= 0x80 {
		wire = append(wire, byte(value)|0x80)
		value >>= 7
	}
	return append(wire, byte(value))
}

func fullFrame(t *testing.T, payload []byte) []byte {
	return fullFrameAt(t, 0, payload)
}

func fullFrameAt(t *testing.T, offset int64, payload []byte) []byte {
	t.Helper()
	frame, err := storageleveldblogfragment.Encode(offset, storageleveldblogfragment.Full, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func testBudget(fileBytes, totalBytes, operations, entries uint64) Budget {
	return Budget{
		MaxSelectedFiles: ^uint64(0),
		MaxFileBytes:     fileBytes, MaxTotalBytes: totalBytes,
		MaxOperationsPerFile: operations, MaxRetainedEntries: entries,
	}
}

func limits() storageleveldbwalfilerecovery.Limits {
	return storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 1 << 20, MaxOperations: 64, MaxFieldBytes: 1 << 20}
}

func isZeroRecovered(recovered Recovered) bool {
	return recovered.Runs == nil && recovered.LastSequence == 0 && !recovered.HasSequence
}

func TestRecoverOrderedCatalogClosesEachLogBeforeNextOpen(t *testing.T) {
	firstName := "001001.log"
	emptyName := "1002.log"
	lastName := "0001003.log"
	first := &walFile{name: firstName, data: fullFrame(t, batch(0, []byte("same-key"), []byte("old")))}
	empty := &walFile{name: emptyName}
	last := &walFile{name: lastName, data: fullFrame(t, batch(5, []byte("same-key"), []byte("new")))}
	directory := newWALDirectory(map[string]*walFile{firstName: first, emptyName: empty, lastName: last})
	logs := []storageleveldbwalcatalog.Log{
		{Number: 1001, Name: firstName},
		{Number: 1002, Name: emptyName},
		{Number: 1003, Name: lastName},
	}
	original := slices.Clone(logs)
	got, err := Recover(directory, logs, limits())
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(logs, original) {
		t.Fatalf("Recover mutated selected catalog: %#v", logs)
	}
	if len(got.Runs) != 3 || !got.HasSequence || got.LastSequence != 5 {
		t.Fatalf("catalog result = %#v", got)
	}
	if !slices.Equal([]storageleveldbwalcatalog.Log{got.Runs[0].Log, got.Runs[1].Log, got.Runs[2].Log}, logs) {
		t.Fatalf("run identities = %#v", got.Runs)
	}
	if !got.Runs[0].File.HasSequence || got.Runs[0].File.LastSequence != 0 || got.Runs[0].File.Run.Len() != 1 {
		t.Fatalf("sequence-zero run = %#v", got.Runs[0].File)
	}
	if got.Runs[1].File.HasSequence || got.Runs[1].File.LastSequence != 0 || got.Runs[1].File.Run.Len() != 0 {
		t.Fatalf("empty middle run = %#v", got.Runs[1].File)
	}
	if !got.Runs[2].File.HasSequence || got.Runs[2].File.LastSequence != 5 || got.Runs[2].File.Run.Len() != 1 {
		t.Fatalf("later run = %#v", got.Runs[2].File)
	}

	firstEntry, ok := got.Runs[0].File.Run.EntryAt(0)
	if !ok || string(firstEntry.Value) != "old" || binary.LittleEndian.Uint64(firstEntry.InternalKey[len(firstEntry.InternalKey)-8:]) != 1 {
		t.Fatalf("sequence-zero frozen entry = %#v", firstEntry)
	}
	lastEntry, ok := got.Runs[2].File.Run.EntryAt(0)
	if !ok || string(lastEntry.Value) != "new" || binary.LittleEndian.Uint64(lastEntry.InternalKey[len(lastEntry.InternalKey)-8:]) != 5<<8|1 {
		t.Fatalf("later frozen entry = %#v", lastEntry)
	}

	trace, maxActive, active := directory.trace()
	if maxActive != 1 || active != 0 {
		t.Fatalf("descriptor ownership max/active = %d/%d", maxActive, active)
	}
	if !orderedFileEvents(trace, logs) {
		t.Fatalf("file operation order = %#v", trace)
	}
	logs[0].Name = "changed.log"
	if got.Runs[0].Log.Name != firstName {
		t.Fatal("returned run identity aliases caller log slice")
	}
}

func orderedFileEvents(events []string, logs []storageleveldbwalcatalog.Log) bool {
	position := 0
	for _, log := range logs {
		for _, event := range []string{"open:" + log.Name, "stat:" + log.Name} {
			if position >= len(events) || events[position] != event {
				return false
			}
			position++
		}
		if log.Name != "1002.log" {
			if position >= len(events) || events[position] != "read:"+log.Name {
				return false
			}
			position++
		}
		if position >= len(events) || events[position] != "close:"+log.Name {
			return false
		}
		position++
	}
	return position == len(events)
}

func TestRecoverNilEmptyAndInputOrderPreflight(t *testing.T) {
	directory := newWALDirectory(nil)
	if got, err := Recover(nil, []storageleveldbwalcatalog.Log{{Number: 2}}, limits()); err != ErrNilDirectory || !isZeroRecovered(got) {
		t.Fatalf("nil directory precedence = %#v, %v", got, err)
	}
	if got, err := RecoverWithBudget(nil, []storageleveldbwalcatalog.Log{{Number: 2}}, limits(), Budget{}); err != ErrNilDirectory || !isZeroRecovered(got) {
		t.Fatalf("bounded nil directory precedence = %#v, %v", got, err)
	}
	for _, logs := range [][]storageleveldbwalcatalog.Log{
		{{Number: 0, Name: "0.log"}},
		{{Number: 2, Name: "2.log"}, {Number: 2, Name: "2.log"}},
		{{Number: 3, Name: "3.log"}, {Number: 2, Name: "2.log"}},
	} {
		if got, err := Recover(directory, logs, limits()); err != ErrLogOrder || !isZeroRecovered(got) {
			t.Fatalf("bad log order = %#v, %v; input %#v", got, err, logs)
		}
		if got, err := RecoverWithBudget(directory, logs, limits(), testBudget(0, 0, 0, 0)); err != ErrLogOrder || !isZeroRecovered(got) {
			t.Fatalf("bounded bad log order = %#v, %v; input %#v", got, err, logs)
		}
	}
	if got, err := Recover(directory, nil, limits()); err != nil || !isZeroRecovered(got) {
		t.Fatalf("empty selected catalog = %#v, %v", got, err)
	}
	if got, err := RecoverWithBudget(directory, nil, limits(), Budget{}); err != nil || !isZeroRecovered(got) {
		t.Fatalf("bounded empty selected catalog = %#v, %v", got, err)
	}
	if events, _, _ := directory.trace(); len(events) != 0 {
		t.Fatalf("preflight/empty catalog touched directory: %#v", events)
	}
}

func TestRecoverWithBudgetZeroAdmitsEmptyFileAndEmptyBatch(t *testing.T) {
	name := "1.log"
	emptyFile := &walFile{name: name}
	directory := newWALDirectory(map[string]*walFile{name: emptyFile})
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: name}}
	got, err := RecoverWithBudget(directory, logs, limits(), testBudget(0, 0, 0, 0))
	if err != nil || len(got.Runs) != 1 || got.Runs[0].File.Run.Len() != 0 || got.HasSequence {
		t.Fatalf("zero-budget empty file=(%+v,%v)", got, err)
	}
	if events, _, active := directory.trace(); active != 0 || !slices.Equal(events, []string{"open:1.log", "stat:1.log", "close:1.log"}) {
		t.Fatalf("empty-file events=%v active=%d", events, active)
	}

	name = "2.log"
	emptyBatchFile := &walFile{name: name, data: fullFrame(t, emptyBatch(0))}
	directory = newWALDirectory(map[string]*walFile{name: emptyBatchFile})
	got, err = RecoverWithBudget(directory, []storageleveldbwalcatalog.Log{{Number: 2, Name: name}}, limits(), testBudget(uint64(len(emptyBatchFile.data)), uint64(len(emptyBatchFile.data)), 0, 0))
	if err != nil || len(got.Runs) != 1 || got.Runs[0].File.Run.Len() != 0 || got.Runs[0].File.HasSequence {
		t.Fatalf("zero-entry empty batch=(%+v,%v)", got, err)
	}
}

func TestRecoverWithBudgetSelectedFileCountPreflight(t *testing.T) {
	const count = 32
	files := make(map[string]*walFile, count)
	logs := make([]storageleveldbwalcatalog.Log, count)
	for index := range count {
		name := fmt.Sprintf("%d.log", index+1)
		files[name] = &walFile{name: name}
		logs[index] = storageleveldbwalcatalog.Log{Number: uint64(index + 1), Name: name}
	}
	zeroBudget := Budget{MaxSelectedFiles: 0}
	directory := newWALDirectory(files)
	if got, err := RecoverWithBudget(directory, nil, limits(), zeroBudget); err != nil || !isZeroRecovered(got) {
		t.Fatalf("zero-file zero-budget=(%+v,%v)", got, err)
	}
	if got, err := RecoverWithBudget(directory, logs[:1], limits(), zeroBudget); err != ErrSelectedFileLimit || !isZeroRecovered(got) {
		t.Fatalf("strict zero selected-file cap=(%+v,%v), want standalone count refusal", got, err)
	}
	if events, _, _ := directory.trace(); len(events) != 0 {
		t.Fatalf("zero/exceeded count preflight touched directory: %v", events)
	}

	exactBudget := Budget{MaxSelectedFiles: count}
	got, err := RecoverWithBudget(directory, logs, limits(), exactBudget)
	if err != nil || len(got.Runs) != count {
		t.Fatalf("exact empty-log count=(runs=%d, err=%v), want %d runs", len(got.Runs), err, count)
	}
	if events, maxActive, active := directory.trace(); active != 0 || maxActive != 1 || len(events) != count*3 {
		t.Fatalf("exact count events=%d max/active=%d/%d", len(events), maxActive, active)
	}

	directory = newWALDirectory(files)
	belowBudget := Budget{MaxSelectedFiles: count - 1}
	if got, err := RecoverWithBudget(directory, logs, limits(), belowBudget); err != ErrSelectedFileLimit || !isZeroRecovered(got) {
		t.Fatalf("exceeded count=(%+v,%v), want standalone refusal", got, err)
	}
	if events, _, _ := directory.trace(); len(events) != 0 {
		t.Fatalf("exceeded count opened zero-byte logs: %v", events)
	}

	unsorted := []storageleveldbwalcatalog.Log{{Number: 2, Name: "2.log"}, {Number: 1, Name: "1.log"}}
	if got, err := RecoverWithBudget(directory, unsorted, limits(), Budget{MaxSelectedFiles: 1}); err != ErrSelectedFileLimit || !isZeroRecovered(got) {
		t.Fatalf("count/order precedence=(%+v,%v), want count limit first", got, err)
	}
	if got, err := RecoverWithBudget(directory, unsorted, limits(), Budget{MaxSelectedFiles: 2}); err != ErrLogOrder || !isZeroRecovered(got) {
		t.Fatalf("under-cap order refusal=(%+v,%v), want ErrLogOrder", got, err)
	}
	if events, _, _ := directory.trace(); len(events) != 0 {
		t.Fatalf("count/order preflight opened files: %v", events)
	}
}

func TestRecoverWithBudgetAndUsageReportsExactCapturedTotals(t *testing.T) {
	firstName, emptyName := "001.log", "2.log"
	firstData := fullFrame(t, batch(1, []byte("key"), []byte("value")))
	files := map[string]*walFile{
		firstName: {name: firstName, data: firstData},
		emptyName: {name: emptyName},
	}
	directory := newWALDirectory(files)
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: firstName}, {Number: 2, Name: emptyName}}
	budget := testBudget(uint64(len(firstData)), uint64(len(firstData)), 1, 1)
	budget.MaxSelectedFiles = 2
	got, usage, err := RecoverWithBudgetAndUsage(directory, logs, limits(), budget)
	wantUsage := Usage{SelectedFiles: 2, DescriptorBytes: uint64(len(firstData)), RetainedEntries: 1}
	if err != nil || usage != wantUsage || len(got.Runs) != 2 || got.Runs[0].File.Run.Len() != 1 || got.Runs[1].File.Run.Len() != 0 {
		t.Fatalf("bounded usage result=(%+v,%+v,%v), want usage %+v", got, usage, err, wantUsage)
	}
	events, maxActive, active := directory.trace()
	wantEvents := []string{
		"open:" + firstName, "stat:" + firstName, "read:" + firstName, "close:" + firstName,
		"open:" + emptyName, "stat:" + emptyName, "close:" + emptyName,
	}
	if !slices.Equal(events, wantEvents) || maxActive != 1 || active != 0 {
		t.Fatalf("usage re-opened/restatted files or changed order: events=%v max/active=%d/%d", events, maxActive, active)
	}

	empty, emptyUsage, err := RecoverWithBudgetAndUsage(newWALDirectory(nil), nil, limits(), Budget{})
	if err != nil || !isZeroRecovered(empty) || emptyUsage != (Usage{}) {
		t.Fatalf("empty bounded usage=(%+v,%+v,%v)", empty, emptyUsage, err)
	}
}

func TestRecoverWithBudgetAndUsageReturnsZeroOnRefusalAfterPrefix(t *testing.T) {
	firstName, secondName := "1.log", "2.log"
	firstData := fullFrame(t, batch(1, []byte("key"), []byte("value")))
	failure := errors.New("second log open refused")
	first := &walFile{name: firstName, data: firstData}
	directory := newWALDirectory(map[string]*walFile{firstName: first})
	directory.openErrs[secondName] = failure
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: firstName}, {Number: 2, Name: secondName}}
	budget := testBudget(uint64(len(firstData)), uint64(len(firstData))*2-1, 4, 4)
	budget.MaxSelectedFiles = 2
	got, usage, err := RecoverWithBudgetAndUsage(directory, logs, limits(), budget)
	var fileFailure *FileError
	if !errors.As(err, &fileFailure) || fileFailure.Log != logs[1] || fileFailure.Stage != StageOpen || fileFailure.Err != failure ||
		!isZeroRecovered(got) || usage != (Usage{}) {
		t.Fatalf("second-file open refusal=(%+v,%+v,%v), want zero result and usage", got, usage, err)
	}
	events, _, active := directory.trace()
	if active != 0 || !slices.Equal(events, []string{"open:1.log", "stat:1.log", "read:1.log", "close:1.log", "open:2.log"}) {
		t.Fatalf("failure effects=%v active=%d", events, active)
	}

	second := &walFile{name: secondName, data: firstData}
	directory = newWALDirectory(map[string]*walFile{firstName: {name: firstName, data: firstData}, secondName: second})
	got, usage, err = RecoverWithBudgetAndUsage(directory, logs, limits(), budget)
	assertFileFailure(t, got, err, logs[1], StageBudget, ErrTotalByteLimit)
	if usage != (Usage{}) {
		t.Fatalf("total-byte refusal exposed partial usage: %+v", usage)
	}
}

func TestRecoverWithBudgetFileAndTotalBytesRefuseBeforeReplay(t *testing.T) {
	name := "1.log"
	data := fullFrame(t, batch(1, []byte("key"), []byte("value")))
	file := &walFile{name: name, data: data, closeErr: errors.New("secondary close failure")}
	directory := newWALDirectory(map[string]*walFile{name: file})
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: name}}
	got, err := RecoverWithBudget(directory, logs, limits(), testBudget(uint64(len(data)-1), uint64(len(data)), 8, 8))
	assertFileFailure(t, got, err, logs[0], StageBudget, ErrFileByteLimit)
	events, _, active := directory.trace()
	if active != 0 || !slices.Equal(events, []string{"open:1.log", "stat:1.log", "close:1.log"}) {
		t.Fatalf("per-file refusal events=%v active=%d; want no reads and exactly one close", events, active)
	}

	firstName, secondName := "1.log", "2.log"
	firstData := fullFrame(t, batch(1, []byte("first"), []byte("value")))
	secondData := fullFrame(t, batch(2, []byte("second"), []byte("value")))
	first := &walFile{name: firstName, data: firstData}
	second := &walFile{name: secondName, data: secondData}
	directory = newWALDirectory(map[string]*walFile{firstName: first, secondName: second})
	logs = []storageleveldbwalcatalog.Log{{Number: 1, Name: firstName}, {Number: 2, Name: secondName}}
	got, err = RecoverWithBudget(directory, logs, limits(), testBudget(1<<20, uint64(len(firstData)+len(secondData)-1), 8, 8))
	assertFileFailure(t, got, err, logs[1], StageBudget, ErrTotalByteLimit)
	events, maxActive, active := directory.trace()
	want := []string{
		"open:1.log", "stat:1.log", "read:1.log", "close:1.log",
		"open:2.log", "stat:2.log", "close:2.log",
	}
	if maxActive != 1 || active != 0 || !slices.Equal(events, want) {
		t.Fatalf("aggregate-byte refusal events=%v max/active=%d/%d; want %v", events, maxActive, active, want)
	}
}

func TestRecoverWithBudgetCountsActualRetainedEntriesAcrossRuns(t *testing.T) {
	firstName, secondName := "1.log", "2.log"
	firstData := fullFrame(t, batch(4, []byte("first"), []byte("value")))
	secondData := fullFrame(t, batch(5, []byte("second-a"), []byte("a")))
	secondData = append(secondData, fullFrameAt(t, int64(len(secondData)), batch(6, []byte("second-b"), []byte("b")))...)
	first := &walFile{name: firstName, data: firstData}
	second := &walFile{name: secondName, data: secondData}
	thirdName := "3.log"
	third := &walFile{name: thirdName, data: fullFrame(t, batch(7, []byte("third"), []byte("value")))}
	directory := newWALDirectory(map[string]*walFile{firstName: first, secondName: second, thirdName: third})
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: firstName}, {Number: 2, Name: secondName}, {Number: 3, Name: thirdName}}
	budget := testBudget(1<<20, 1<<20, 2, 2)
	budget.MaxRetainedEntries = 2
	got, err := RecoverWithBudget(directory, logs, limits(), budget)
	assertFileFailure(t, got, err, logs[1], StageBudget, ErrRetainedEntryLimit)
	events, _, active := directory.trace()
	wantEvents := []string{
		"open:1.log", "stat:1.log", "read:1.log", "close:1.log",
		"open:2.log", "stat:2.log", "read:2.log", "close:2.log",
	}
	if active != 0 || !slices.Equal(events, wantEvents) {
		t.Fatalf("entry refusal events=%v active=%d; want %v", events, active, wantEvents)
	}
}

func TestRecoverWithBudgetCloseErrorPrecedesAggregateEntryRefusal(t *testing.T) {
	name := "1.log"
	data := fullFrame(t, batch(1, []byte("one"), []byte("1")))
	data = append(data, fullFrameAt(t, int64(len(data)), batch(2, []byte("two"), []byte("2")))...)
	closeFailure := errors.New("close takes precedence over aggregate admission")
	file := &walFile{name: name, data: data, closeErr: closeFailure}
	directory := newWALDirectory(map[string]*walFile{name: file})
	log := storageleveldbwalcatalog.Log{Number: 1, Name: name}
	got, err := RecoverWithBudget(directory, []storageleveldbwalcatalog.Log{log}, limits(), testBudget(uint64(len(data)), uint64(len(data)), 2, 1))
	assertFileFailure(t, got, err, log, StageClose, closeFailure)
	if events, _, active := directory.trace(); active != 0 || !slices.Equal(events, []string{"open:1.log", "stat:1.log", "read:1.log", "close:1.log"}) {
		t.Fatalf("close/entry precedence events=%v active=%d", events, active)
	}
}

func TestRecoverWithBudgetUsesPerFileOperationGuardAndValidatesBeforeIt(t *testing.T) {
	name := "1.log"
	data := fullFrame(t, batch(1, []byte("one"), []byte("1")))
	data = append(data, fullFrameAt(t, int64(len(data)), batch(2, []byte("two"), []byte("2")))...)
	directory := newWALDirectory(map[string]*walFile{name: {name: name, data: data}})
	log := storageleveldbwalcatalog.Log{Number: 1, Name: name}
	got, err := RecoverWithBudget(directory, []storageleveldbwalcatalog.Log{log}, limits(), testBudget(uint64(len(data)), uint64(len(data)), 1, 2))
	assertFileFailure(t, got, err, log, StageReplay, storageleveldbwalfilerecovery.ErrEntryLimit)
	if events, _, active := directory.trace(); active != 0 || !slices.Equal(events, []string{"open:1.log", "stat:1.log", "read:1.log", "close:1.log"}) {
		t.Fatalf("operation refusal events=%v active=%d", events, active)
	}

	invalid := batch(3, []byte("bad"), []byte("value"))
	invalid[12] = 0x7f
	invalidData := fullFrame(t, invalid)
	directory = newWALDirectory(map[string]*walFile{name: {name: name, data: invalidData}})
	got, err = RecoverWithBudget(directory, []storageleveldbwalcatalog.Log{log}, limits(), testBudget(uint64(len(invalidData)), uint64(len(invalidData)), 0, 0))
	assertFileFailure(t, got, err, log, StageReplay, storageleveldbwritebatch.ErrUnknownKind)
}

func TestRecoverWithBudgetUsesRunLengthForRepeatedInternalKeys(t *testing.T) {
	name := "1.log"
	first := fullFrame(t, batch(5, []byte("same"), []byte("value")))
	data := append(first, fullFrameAt(t, int64(len(first)), batch(5, []byte("same"), []byte("value")))...)
	directory := newWALDirectory(map[string]*walFile{name: {name: name, data: data}})
	got, err := RecoverWithBudget(directory, []storageleveldbwalcatalog.Log{{Number: 1, Name: name}}, limits(), testBudget(uint64(len(data)), uint64(len(data)), 2, 1))
	if err != nil || len(got.Runs) != 1 || got.Runs[0].File.Run.Len() != 1 {
		t.Fatalf("repeated-key actual retained-entry count=(%+v,%v)", got, err)
	}
}

func TestRecoverWithBudgetPreservesValidationOpenAndStatPrecedence(t *testing.T) {
	openFailure := errors.New("raw open precedes byte limit")
	directory := newWALDirectory(nil)
	directory.openErrs["1.log"] = openFailure
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "1.log"}}
	got, err := RecoverWithBudget(directory, logs, limits(), testBudget(0, 0, 0, 0))
	assertFileFailure(t, got, err, logs[0], StageOpen, openFailure)
	if events, _, _ := directory.trace(); !slices.Equal(events, []string{"open:1.log"}) {
		t.Fatalf("Open refusal events=%v", events)
	}

	statFailure := errors.New("raw Stat precedes byte limit")
	statFile := &walFile{name: "1.log", data: []byte{1}, statErr: statFailure, closeErr: errors.New("secondary Stat cleanup")}
	directory = newWALDirectory(map[string]*walFile{"1.log": statFile})
	got, err = RecoverWithBudget(directory, logs, limits(), testBudget(0, 0, 0, 0))
	assertFileFailure(t, got, err, logs[0], StageOpen, statFailure)
	if events, _, active := directory.trace(); active != 0 || !slices.Equal(events, []string{"open:1.log", "stat:1.log", "close:1.log"}) {
		t.Fatalf("Stat refusal events=%v active=%d", events, active)
	}
}

func TestRecoverWithBudgetPreservesReadAndClosePrecedence(t *testing.T) {
	name := "1.log"
	readFailure := errors.New("raw WAL read error")
	closeFailure := errors.New("secondary WAL close error")
	data := fullFrame(t, batch(1, []byte("key"), []byte("value")))
	file := &walFile{name: name, data: data, readErr: readFailure, closeErr: closeFailure}
	directory := newWALDirectory(map[string]*walFile{name: file})
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: name}}
	got, err := RecoverWithBudget(directory, logs, limits(), testBudget(uint64(len(data)), uint64(len(data)), 4, 4))
	assertFileFailure(t, got, err, logs[0], StageReplay, readFailure)
	if events, _, active := directory.trace(); active != 0 || !slices.Equal(events, []string{"open:1.log", "stat:1.log", "read:1.log", "close:1.log"}) {
		t.Fatalf("read refusal events=%v active=%d", events, active)
	}
}

func TestRecoverWithBudgetUsesTheOpenedFileAfterNameReplacement(t *testing.T) {
	name := "0001.log"
	original := &walFile{name: name, data: fullFrame(t, batch(1, []byte("key"), []byte("opened identity")))}
	replacement := &walFile{name: name, data: fullFrame(t, batch(1, []byte("key"), []byte("replacement path")))}
	directory := newWALDirectory(map[string]*walFile{name: original})
	replacement.owner = directory
	original.onStat = func() { directory.files[name] = replacement }
	got, err := RecoverWithBudget(directory, []storageleveldbwalcatalog.Log{{Number: 1, Name: name}}, limits(), testBudget(1<<20, 1<<20, 2, 1))
	if err != nil || len(got.Runs) != 1 {
		t.Fatalf("replacement recovery=(%+v,%v)", got, err)
	}
	entry, ok := got.Runs[0].File.Run.EntryAt(0)
	if !ok || string(entry.Value) != "opened identity" {
		t.Fatalf("replay reopened replaced name: entry=%+v ok=%t", entry, ok)
	}
	if events, _, active := directory.trace(); active != 0 || !slices.Equal(events, []string{"open:" + name, "stat:" + name, "read:" + name, "close:" + name}) {
		t.Fatalf("replacement events=%v active=%d", events, active)
	}
}

func TestRecoverStagesStopAndDiscardEarlierRuns(t *testing.T) {
	openFailure := errors.New("missing selected WAL")
	directory := newWALDirectory(nil)
	directory.openErrs["1.log"] = openFailure
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "1.log"}, {Number: 2, Name: "2.log"}}
	result, err := Recover(directory, logs, limits())
	assertFileFailure(t, result, err, logs[0], StageOpen, openFailure)
	if events, _, _ := directory.trace(); !slices.Equal(events, []string{"open:1.log"}) {
		t.Fatalf("open refusal continued: %#v", events)
	}

	validName := "1.log"
	badName := "2.log"
	good := &walFile{name: validName, data: fullFrame(t, batch(1, []byte("prefix"), []byte("private")))}
	badData := fullFrame(t, batch(2, []byte("bad"), []byte("crc")))
	badData[0] ^= 0x80
	bad := &walFile{name: badName, data: badData, closeErr: errors.New("also close failure")}
	directory = newWALDirectory(map[string]*walFile{validName: good, badName: bad})
	logs = []storageleveldbwalcatalog.Log{{Number: 1, Name: validName}, {Number: 2, Name: badName}, {Number: 3, Name: "3.log"}}
	result, err = Recover(directory, logs, limits())
	var failure *FileError
	if !errors.As(err, &failure) || failure.Log != logs[1] || failure.Stage != StageReplay || failure.Err == nil || !isZeroRecovered(result) {
		t.Fatalf("replay/close precedence = %#v, %#v", result, err)
	}
	if !errors.Is(err, storageleveldbwalfilerecovery.ErrLogCorruption) {
		t.Fatalf("replay error not unwrapped: %v", err)
	}
	trace, maxOpen, active := directory.trace()
	if maxOpen != 1 || active != 0 {
		t.Fatalf("open owner count = %d/%d", maxOpen, active)
	}
	if !slices.Equal(trace, []string{"open:1.log", "stat:1.log", "read:1.log", "close:1.log", "open:2.log", "stat:2.log", "read:2.log", "close:2.log"}) {
		t.Fatalf("replay refusal effects = %#v", trace)
	}
}

func TestRecoverOpenAndCloseTypedFailures(t *testing.T) {
	openFailure := errors.New("open adapter error")
	directory := newWALDirectory(nil)
	directory.openErrs["0010.log"] = openFailure
	logs := []storageleveldbwalcatalog.Log{{Number: 10, Name: "0010.log"}}
	result, err := Recover(directory, logs, limits())
	assertFileFailure(t, result, err, logs[0], StageOpen, openFailure)

	closeFailure := errors.New("close adapter error")
	file := &walFile{name: "1.log", closeErr: closeFailure}
	directory = newWALDirectory(map[string]*walFile{"1.log": file})
	logs = []storageleveldbwalcatalog.Log{{Number: 1, Name: "1.log"}}
	result, err = Recover(directory, logs, limits())
	assertFileFailure(t, result, err, logs[0], StageClose, closeFailure)
	if _, _, closed := directory.trace(); closed != 0 {
		t.Fatal("close failure left a file owned")
	}
}

func TestConcurrentRecoveriesKeepIndependentResults(t *testing.T) {
	name := "000001.log"
	file := &walFile{name: name, data: fullFrame(t, batch(0, []byte("shared"), []byte("value")))}
	directory := newWALDirectory(map[string]*walFile{name: file})
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: name}}
	const workers = 32
	var group sync.WaitGroup
	errorsFound := make(chan error, workers)
	for range workers {
		group.Add(1)
		go func() {
			defer group.Done()
			got, err := Recover(directory, logs, limits())
			if err != nil {
				errorsFound <- err
				return
			}
			if len(got.Runs) != 1 || !got.HasSequence || got.LastSequence != 0 || got.Runs[0].File.Run.Len() != 1 {
				errorsFound <- fmt.Errorf("unexpected concurrent result: %#v", got)
			}
		}()
	}
	group.Wait()
	close(errorsFound)
	for err := range errorsFound {
		t.Error(err)
	}
	_, _, active := directory.trace()
	if active != 0 {
		t.Fatalf("concurrent recoveries left %d active files", active)
	}
}

func assertFileFailure(t *testing.T, result Recovered, err error, log storageleveldbwalcatalog.Log, stage Stage, cause error) {
	t.Helper()
	var failure *FileError
	if !errors.As(err, &failure) || failure.Log != log || failure.Stage != stage || failure.Err != cause {
		t.Fatalf("FileError = %#v, %v; want log %#v stage %d cause %v", result, err, log, stage, cause)
	}
	if !errors.Is(err, cause) || !isZeroRecovered(result) {
		t.Fatalf("failure did not unwrap or published result: %#v, %v", result, err)
	}
}

func FuzzCatalogLogOrder(f *testing.F) {
	f.Add([]byte{1, 2, 3})
	f.Add([]byte{3, 2, 1})
	f.Add([]byte{0, 1})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 64 {
			t.Skip()
		}
		logs := make([]storageleveldbwalcatalog.Log, len(raw))
		valid := true
		for index, number := range raw {
			logs[index] = storageleveldbwalcatalog.Log{Number: uint64(number), Name: fmt.Sprintf("%d.log", number)}
			if number == 0 || (index > 0 && number <= raw[index-1]) {
				valid = false
			}
		}
		directory := newWALDirectory(nil)
		got, err := Recover(directory, logs, limits())
		if !valid {
			if err != ErrLogOrder || !isZeroRecovered(got) {
				t.Fatalf("invalid order = %#v, %v", got, err)
			}
			if events, _, _ := directory.trace(); len(events) != 0 {
				t.Fatalf("invalid order reached I/O: %#v", events)
			}
			return
		}
		if len(logs) == 0 {
			if err != nil || !isZeroRecovered(got) {
				t.Fatalf("empty logs = %#v, %v", got, err)
			}
			return
		}
		var failure *FileError
		if !errors.As(err, &failure) || failure.Stage != StageOpen || !isZeroRecovered(got) {
			t.Fatalf("ordered missing log = %#v, %v", got, err)
		}
	})
}

func FuzzCatalogRecoveryBudgets(f *testing.F) {
	f.Add([]byte{}, uint8(0), uint8(0), uint8(0), uint8(0))
	f.Add(fullFrameForSeed(batch(0, []byte("key"), []byte("value"))), uint8(255), uint8(255), uint8(1), uint8(1))
	f.Add([]byte{0xff}, uint8(1), uint8(1), uint8(1), uint8(1))
	f.Fuzz(func(t *testing.T, data []byte, fileCap, totalCap, operationCap, entryCap uint8) {
		if len(data) > storageleveldblogfragment.BlockBytes {
			t.Skip()
		}
		name := "1.log"
		file := &walFile{name: name, data: append([]byte(nil), data...)}
		directory := newWALDirectory(map[string]*walFile{name: file})
		got, err := RecoverWithBudget(
			directory,
			[]storageleveldbwalcatalog.Log{{Number: 1, Name: name}},
			limits(),
			testBudget(uint64(fileCap), uint64(totalCap), uint64(operationCap), uint64(entryCap)),
		)
		if err != nil {
			if !isZeroRecovered(got) {
				t.Fatalf("budget refusal published prefix: %+v, %v", got, err)
			}
		} else {
			if len(got.Runs) != 1 || uint64(got.Runs[0].File.Run.Len()) > uint64(entryCap) {
				t.Fatalf("successful result exceeds retained-entry cap: %+v", got)
			}
			if uint64(len(data)) > uint64(fileCap) || uint64(len(data)) > uint64(totalCap) {
				t.Fatalf("successful result exceeds descriptor-byte cap: size=%d caps=%d/%d", len(data), fileCap, totalCap)
			}
		}
		if events, maxActive, active := directory.trace(); active != 0 || maxActive > 1 {
			t.Fatalf("budget fuzz leaked/overlapped files: events=%v max/active=%d/%d", events, maxActive, active)
		}
	})
}

func FuzzCatalogFileCountBudget(f *testing.F) {
	f.Add(uint8(0), uint8(0))
	f.Add(uint8(1), uint8(0))
	f.Add(uint8(3), uint8(3))
	f.Add(uint8(64), uint8(63))
	f.Fuzz(func(t *testing.T, rawCount, rawCap uint8) {
		count := int(rawCount % 65)
		cap := uint64(rawCap % 65)
		files := make(map[string]*walFile, count)
		logs := make([]storageleveldbwalcatalog.Log, count)
		for index := range count {
			name := fmt.Sprintf("%d.log", index+1)
			files[name] = &walFile{name: name}
			logs[index] = storageleveldbwalcatalog.Log{Number: uint64(index + 1), Name: name}
		}
		directory := newWALDirectory(files)
		got, err := RecoverWithBudget(directory, logs, limits(), Budget{MaxSelectedFiles: cap})
		if uint64(count) > cap {
			if err != ErrSelectedFileLimit || !isZeroRecovered(got) {
				t.Fatalf("count %d over cap %d = (%+v, %v)", count, cap, got, err)
			}
			if events, _, _ := directory.trace(); len(events) != 0 {
				t.Fatalf("count refusal reached files: %v", events)
			}
			return
		}
		if err != nil || len(got.Runs) != count {
			t.Fatalf("count %d within cap %d = runs %d, err %v", count, cap, len(got.Runs), err)
		}
		for _, run := range got.Runs {
			if run.File.Run.Len() != 0 || run.File.HasSequence {
				t.Fatalf("empty WAL produced data: %+v", run)
			}
		}
		if events, maxActive, active := directory.trace(); active != 0 || maxActive > 1 || len(events) != count*3 {
			t.Fatalf("within-cap effects=%v max/active=%d/%d", events, maxActive, active)
		}
	})
}

func FuzzCatalogBudgetUsage(f *testing.F) {
	f.Add(fullFrameForSeed(batch(4, []byte("key"), []byte("value"))), uint8(255), uint8(255), uint8(1), uint8(1))
	f.Add([]byte{}, uint8(0), uint8(0), uint8(0), uint8(0))
	f.Add([]byte{0xff}, uint8(1), uint8(1), uint8(1), uint8(1))
	f.Fuzz(func(t *testing.T, data []byte, fileCap, totalCap, operationCap, entryCap uint8) {
		if len(data) > storageleveldblogfragment.BlockBytes {
			t.Skip()
		}
		name := "1.log"
		directory := newWALDirectory(map[string]*walFile{name: {name: name, data: append([]byte(nil), data...)}})
		got, usage, err := RecoverWithBudgetAndUsage(
			directory,
			[]storageleveldbwalcatalog.Log{{Number: 1, Name: name}},
			limits(),
			testBudget(uint64(fileCap), uint64(totalCap), uint64(operationCap), uint64(entryCap)),
		)
		if err != nil {
			if !isZeroRecovered(got) || usage != (Usage{}) {
				t.Fatalf("refusal published recovered data or usage: (%+v,%+v,%v)", got, usage, err)
			}
		} else {
			if len(got.Runs) != 1 || usage.SelectedFiles != 1 || usage.DescriptorBytes != uint64(len(data)) ||
				usage.RetainedEntries != uint64(got.Runs[0].File.Run.Len()) || usage.RetainedEntries > uint64(entryCap) {
				t.Fatalf("success usage mismatch: result=%+v usage=%+v", got, usage)
			}
			if uint64(len(data)) > uint64(fileCap) || uint64(len(data)) > uint64(totalCap) {
				t.Fatalf("success exceeds byte budgets: size=%d caps=%d/%d", len(data), fileCap, totalCap)
			}
		}
	})
}

func fullFrameForSeed(payload []byte) []byte {
	frame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, payload)
	if err != nil {
		panic(err)
	}
	return frame
}

func TestNilMapFilesystemIsConfiguredEmptyDirectory(t *testing.T) {
	var directory fstest.MapFS
	got, err := Recover(directory, nil, limits())
	if err != nil || !isZeroRecovered(got) {
		t.Fatalf("empty MapFS recovery = %#v, %v", got, err)
	}
}

var _ fs.FS = (*walDirectory)(nil)
var _ fs.File = (*walFile)(nil)
var _ io.ReaderAt = (*walFile)(nil)

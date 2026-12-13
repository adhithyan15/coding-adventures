// Package storagelsmorderedrun encodes and replays bounded, strictly ordered
// streams of canonical LSM internal-key entries.
package storagelsmorderedrun

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"math"
	"reflect"

	storagecrc32c "github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c"
	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

const (
	headerSize       = 16
	frameHeaderSize  = 12
	frameTrailerSize = 4
	footerSize       = 24
	minimumRunSize   = headerSize + footerSize
)

var (
	headerMagic = [8]byte{'L', 'S', 'M', 'R', 'U', 'N', '0', '1'}
	footerMagic = [8]byte{'L', 'S', 'M', 'E', 'N', 'D', '0', '1'}
)

var (
	// ErrInvalidLimits reports a profile that cannot be represented by this format.
	ErrInvalidLimits = errors.New("LSM ordered run: invalid limits")
	// ErrNilWriter reports a nil or typed-nil output writer.
	ErrNilWriter = errors.New("LSM ordered run: writer is nil")
	// ErrUninitializedWriter reports a zero-value writer not made by NewWriter.
	ErrUninitializedWriter = errors.New("LSM ordered run: writer is uninitialized")
	// ErrNilReader reports a nil or typed-nil random-access input.
	ErrNilReader = errors.New("LSM ordered run: reader is nil")
	// ErrUninitializedReader reports a zero-value reader not made by Open.
	ErrUninitializedReader = errors.New("LSM ordered run: reader is uninitialized")
	// ErrNegativeExtent reports a negative ReaderAt extent.
	ErrNegativeExtent = errors.New("LSM ordered run: negative extent")
	// ErrTruncated reports incomplete bytes inside the declared run extent.
	ErrTruncated = errors.New("LSM ordered run: truncated run")
	// ErrInvalidHeader reports a bad format magic, flags, or header checksum.
	ErrInvalidHeader = errors.New("LSM ordered run: invalid header")
	// ErrInvalidFooter reports a bad footer magic or footer checksum.
	ErrInvalidFooter = errors.New("LSM ordered run: invalid footer")
	// ErrInvalidWriteCount reports an io.Writer count outside the supplied slice
	// when the writer returned no lower error.
	ErrInvalidWriteCount = errors.New("LSM ordered run: invalid write count")
	// ErrRunTooLarge reports a complete or partial run exceeding MaxRunBytes.
	ErrRunTooLarge = errors.New("LSM ordered run: run byte limit exceeded")
	// ErrEntryLimit reports more entries than MaxEntries.
	ErrEntryLimit = errors.New("LSM ordered run: entry limit exceeded")
	// ErrKeyTooLarge reports a key exceeding MaxKeyBytes.
	ErrKeyTooLarge = errors.New("LSM ordered run: key byte limit exceeded")
	// ErrValueTooLarge reports a value exceeding MaxValueBytes.
	ErrValueTooLarge = errors.New("LSM ordered run: value byte limit exceeded")
	// ErrUnorderedKey reports an entry not strictly after its predecessor.
	ErrUnorderedKey = errors.New("LSM ordered run: internal keys are not strictly increasing")
	// ErrRecordChecksum reports a record whose CRC32C does not match.
	ErrRecordChecksum = errors.New("LSM ordered run: record checksum mismatch")
	// ErrAggregateChecksum reports a run-level CRC32C mismatch at terminal EOF.
	ErrAggregateChecksum = errors.New("LSM ordered run: aggregate checksum mismatch")
	// ErrUnexpectedPayload reports bytes not accounted for by the footer count.
	ErrUnexpectedPayload = errors.New("LSM ordered run: footer count does not cover the payload")
	// ErrWriterFinished reports an append attempted after successful Finish.
	ErrWriterFinished = errors.New("LSM ordered run: writer is already finished")
)

// Limits bound total encoded bytes, entry count, and each field. A zero value
// for MaxValueBytes admits only empty values; zero MaxEntries or MaxKeyBytes
// permits an empty run but prevents any entry with a key; a key cap below the
// canonical eight-byte tag width also admits no valid entry. MaxRunBytes must
// fit a signed ReaderAt extent and hold the fixed header and footer.
type Limits struct {
	MaxRunBytes   uint64
	MaxEntries    uint64
	MaxKeyBytes   uint32
	MaxValueBytes uint64
}

// Receipt describes a fully finished or fully replayed run. Reader receipts
// are available only after Next returns verified EOF.
type Receipt struct {
	EntryCount uint64
	FileBytes  uint64
	Checksum   uint32
}

// Writer writes one run to a caller-owned sink. It is single-owner and must
// not be copied after NewWriter returns.
type Writer struct {
	destination io.Writer
	limits      Limits
	offset      uint64
	count       uint64
	aggregate   uint32
	lastKey     []byte
	terminal    error
	finished    bool
	initialized bool
	receipt     Receipt
}

// NewWriter validates limits before writing the fixed header. A nonnil error
// returned by the first sink write is preserved exactly; any partial header
// remains the caller's responsibility and no Writer is returned. This codec
// never closes the supplied sink.
func NewWriter(destination io.Writer, limits Limits) (*Writer, error) {
	if absentInterface(destination) {
		return nil, ErrNilWriter
	}
	if err := validateLimits(limits); err != nil {
		return nil, err
	}
	header := makeHeader()
	if err := writeExact(destination, header[:]); err != nil {
		return nil, err
	}
	return &Writer{
		destination: destination,
		limits:      limits,
		offset:      headerSize,
		aggregate:   storagecrc32c.Checksum(header[:]),
		initialized: true,
	}, nil
}

// Append validates and writes one entry. Entry bytes are borrowed only until
// this call returns. Any refusal becomes sticky, leaves no verified receipt,
// and makes later Append or Finish calls sink-inert. The caller still owns the
// sink and any partial bytes written before an error.
func (writer *Writer) Append(entry memtable.Entry) error {
	if writer == nil {
		return ErrNilWriter
	}
	if !writer.initialized {
		return ErrUninitializedWriter
	}
	if writer.terminal != nil {
		return writer.terminal
	}
	if writer.finished {
		return ErrWriterFinished
	}
	if len(entry.InternalKey) > int(writer.limits.MaxKeyBytes) {
		return writer.fail(ErrKeyTooLarge)
	}
	if uint64(len(entry.Value)) > writer.limits.MaxValueBytes {
		return writer.fail(ErrValueTooLarge)
	}
	if writer.lastKey == nil {
		if _, err := internalkey.Compare(entry.InternalKey, entry.InternalKey); err != nil {
			return writer.fail(err)
		}
	} else {
		order, err := internalkey.Compare(writer.lastKey, entry.InternalKey)
		if err != nil {
			return writer.fail(err)
		}
		if order >= 0 {
			return writer.fail(ErrUnorderedKey)
		}
	}
	if writer.count >= writer.limits.MaxEntries {
		return writer.fail(ErrEntryLimit)
	}
	frameBytes, ok := frameExtent(uint64(len(entry.InternalKey)), uint64(len(entry.Value)))
	if !ok || frameBytes > maxIntAsUint64() {
		return writer.fail(ErrRunTooLarge)
	}
	if writer.offset > writer.limits.MaxRunBytes-footerSize || frameBytes > writer.limits.MaxRunBytes-footerSize-writer.offset {
		return writer.fail(ErrRunTooLarge)
	}
	frame := make([]byte, int(frameBytes))
	binary.LittleEndian.PutUint32(frame[:4], uint32(len(entry.InternalKey)))
	binary.LittleEndian.PutUint64(frame[4:12], uint64(len(entry.Value)))
	position := frameHeaderSize
	position += copy(frame[position:], entry.InternalKey)
	position += copy(frame[position:], entry.Value)
	binary.LittleEndian.PutUint32(frame[position:], storagecrc32c.Checksum(frame[:position]))
	if err := writeExact(writer.destination, frame); err != nil {
		return writer.fail(err)
	}
	writer.aggregate = storagecrc32c.Update(writer.aggregate, frame)
	writer.offset += frameBytes
	writer.count++
	writer.lastKey = bytes.Clone(entry.InternalKey)
	return nil
}

// Finish writes the fixed footer and returns a complete receipt. Repeated
// calls after success return the same detached value without further writes.
// A lower error is sticky and returns no receipt on this or later calls.
func (writer *Writer) Finish() (Receipt, error) {
	if writer == nil {
		return Receipt{}, ErrNilWriter
	}
	if !writer.initialized {
		return Receipt{}, ErrUninitializedWriter
	}
	if writer.terminal != nil {
		return Receipt{}, writer.terminal
	}
	if writer.finished {
		return writer.receipt, nil
	}
	footer := makeFooter(writer.count, writer.aggregate)
	if err := writeExact(writer.destination, footer[:]); err != nil {
		return Receipt{}, writer.fail(err)
	}
	writer.offset += footerSize
	writer.finished = true
	writer.lastKey = nil
	writer.destination = nil
	writer.receipt = Receipt{EntryCount: writer.count, FileBytes: writer.offset, Checksum: writer.aggregate}
	return writer.receipt, nil
}

func (writer *Writer) fail(err error) error {
	writer.terminal = err
	writer.destination = nil
	writer.lastKey = nil
	return err
}

// Reader replays one stable caller-owned ReaderAt extent. It is single-owner,
// retains one previous key for strict-order validation, and never closes the
// underlying reader.
type Reader struct {
	source        io.ReaderAt
	limits        Limits
	fileBytes     int64
	footerOffset  int64
	offset        int64
	remaining     uint64
	entryCount    uint64
	aggregate     uint32
	wantAggregate uint32
	lastKey       []byte
	terminal      error
	verified      bool
	initialized   bool
	receipt       Receipt
}

// Open checks the stable caller-owned extent, header, and footer without
// scanning records. The underlying bytes and extent must remain unchanged for
// the Reader lifetime.
// Record frames and the aggregate checksum are checked incrementally by Next;
// callers must consume the successful EOF before using the verified receipt.
func Open(source io.ReaderAt, fileSize int64, limits Limits) (*Reader, error) {
	if absentInterface(source) {
		return nil, ErrNilReader
	}
	if err := validateLimits(limits); err != nil {
		return nil, err
	}
	if fileSize < 0 {
		return nil, ErrNegativeExtent
	}
	if fileSize < minimumRunSize {
		return nil, ErrTruncated
	}
	if uint64(fileSize) > limits.MaxRunBytes {
		return nil, ErrRunTooLarge
	}
	var header [headerSize]byte
	if err := readExact(source, header[:], 0); err != nil {
		return nil, err
	}
	if !validHeader(header[:]) {
		return nil, ErrInvalidHeader
	}
	footerOffset := fileSize - footerSize
	var footer [footerSize]byte
	if err := readExact(source, footer[:], footerOffset); err != nil {
		return nil, err
	}
	count, aggregate, err := parseFooter(footer[:])
	if err != nil {
		return nil, err
	}
	if count > limits.MaxEntries {
		return nil, ErrEntryLimit
	}
	payloadBytes := uint64(footerOffset - headerSize)
	minimumFrames, ok := checkedMul(count, frameHeaderSize+8+frameTrailerSize)
	if !ok || minimumFrames > payloadBytes {
		return nil, ErrTruncated
	}
	return &Reader{
		source:        source,
		limits:        limits,
		fileBytes:     fileSize,
		footerOffset:  footerOffset,
		offset:        headerSize,
		remaining:     count,
		wantAggregate: aggregate,
		aggregate:     storagecrc32c.Checksum(header[:]),
		initialized:   true,
	}, nil
}

// Next returns one detached entry. Structural or lower read errors become
// sticky and are returned unchanged thereafter without more ReaderAt calls.
// When the final frame is read, the footer count, exact payload end, and
// aggregate checksum are verified before that final entry is emitted. A
// subsequent call returns verified EOF without another read.
func (reader *Reader) Next() (memtable.Entry, bool, error) {
	if reader == nil {
		return memtable.Entry{}, false, ErrNilReader
	}
	if !reader.initialized {
		return memtable.Entry{}, false, ErrUninitializedReader
	}
	if reader.terminal != nil {
		return memtable.Entry{}, false, reader.terminal
	}
	if reader.verified {
		return memtable.Entry{}, false, nil
	}
	if reader.remaining == 0 {
		if err := reader.verifyEnd(); err != nil {
			return memtable.Entry{}, false, reader.fail(err)
		}
		reader.markVerified()
		return memtable.Entry{}, false, nil
	}
	entry, err := reader.nextRecord()
	if err != nil {
		return memtable.Entry{}, false, reader.fail(err)
	}
	reader.remaining--
	reader.entryCount++
	if reader.remaining == 0 {
		if err := reader.verifyEnd(); err != nil {
			return memtable.Entry{}, false, reader.fail(err)
		}
	}
	return entry, true, nil
}

// Verified returns the complete run receipt only after Next has returned
// successful EOF. Before then it reports false, even after reading the final
// entry's valid bytes.
func (reader *Reader) Verified() (Receipt, bool) {
	if reader == nil || !reader.verified {
		return Receipt{}, false
	}
	return reader.receipt, true
}

func (reader *Reader) nextRecord() (memtable.Entry, error) {
	if reader.offset < headerSize || reader.offset > reader.footerOffset || reader.footerOffset-reader.offset < frameHeaderSize+frameTrailerSize {
		return memtable.Entry{}, ErrTruncated
	}
	var header [frameHeaderSize]byte
	if err := readExact(reader.source, header[:], reader.offset); err != nil {
		return memtable.Entry{}, err
	}
	keyBytes := uint64(binary.LittleEndian.Uint32(header[:4]))
	valueBytes := binary.LittleEndian.Uint64(header[4:12])
	if keyBytes > uint64(reader.limits.MaxKeyBytes) {
		return memtable.Entry{}, ErrKeyTooLarge
	}
	if valueBytes > reader.limits.MaxValueBytes {
		return memtable.Entry{}, ErrValueTooLarge
	}
	if keyBytes > maxIntAsUint64() || valueBytes > maxIntAsUint64() {
		return memtable.Entry{}, ErrRunTooLarge
	}
	frameBytes, ok := frameExtent(keyBytes, valueBytes)
	if !ok || frameBytes > uint64(reader.footerOffset-reader.offset) || frameBytes > maxIntAsUint64() {
		return memtable.Entry{}, ErrTruncated
	}
	key := make([]byte, int(keyBytes))
	value := make([]byte, int(valueBytes))
	position := reader.offset + frameHeaderSize
	if err := readExact(reader.source, key, position); err != nil {
		return memtable.Entry{}, err
	}
	position += int64(keyBytes)
	if err := readExact(reader.source, value, position); err != nil {
		return memtable.Entry{}, err
	}
	position += int64(valueBytes)
	var checksumBytes [frameTrailerSize]byte
	if err := readExact(reader.source, checksumBytes[:], position); err != nil {
		return memtable.Entry{}, err
	}
	checksum := storagecrc32c.Update(0, header[:])
	checksum = storagecrc32c.Update(checksum, key)
	checksum = storagecrc32c.Update(checksum, value)
	if checksum != binary.LittleEndian.Uint32(checksumBytes[:]) {
		return memtable.Entry{}, ErrRecordChecksum
	}
	if reader.lastKey == nil {
		if _, err := internalkey.Compare(key, key); err != nil {
			return memtable.Entry{}, err
		}
	} else {
		order, err := internalkey.Compare(reader.lastKey, key)
		if err != nil {
			return memtable.Entry{}, err
		}
		if order >= 0 {
			return memtable.Entry{}, ErrUnorderedKey
		}
	}
	reader.aggregate = storagecrc32c.Update(reader.aggregate, header[:])
	reader.aggregate = storagecrc32c.Update(reader.aggregate, key)
	reader.aggregate = storagecrc32c.Update(reader.aggregate, value)
	reader.aggregate = storagecrc32c.Update(reader.aggregate, checksumBytes[:])
	reader.offset += int64(frameBytes)
	reader.lastKey = bytes.Clone(key)
	return memtable.Entry{InternalKey: key, Value: value}, nil
}

func (reader *Reader) verifyEnd() error {
	if reader.offset != reader.footerOffset {
		return ErrUnexpectedPayload
	}
	if reader.aggregate != reader.wantAggregate {
		return ErrAggregateChecksum
	}
	return nil
}

func (reader *Reader) markVerified() {
	reader.verified = true
	reader.receipt = Receipt{EntryCount: reader.entryCount, FileBytes: uint64(reader.fileBytes), Checksum: reader.aggregate}
	reader.source = nil
	reader.lastKey = nil
}

func (reader *Reader) fail(err error) error {
	reader.terminal = err
	reader.source = nil
	reader.lastKey = nil
	return err
}

func validateLimits(limits Limits) error {
	if limits.MaxRunBytes < minimumRunSize || limits.MaxRunBytes > math.MaxInt64 || limits.MaxKeyBytes > internalkey.MaxEncodedKeyBytes {
		return ErrInvalidLimits
	}
	return nil
}

func makeHeader() [headerSize]byte {
	var header [headerSize]byte
	copy(header[:8], headerMagic[:])
	binary.LittleEndian.PutUint32(header[8:12], 0)
	binary.LittleEndian.PutUint32(header[12:16], storagecrc32c.Checksum(header[:12]))
	return header
}

func validHeader(header []byte) bool {
	return len(header) == headerSize && bytes.Equal(header[:8], headerMagic[:]) && binary.LittleEndian.Uint32(header[8:12]) == 0 && binary.LittleEndian.Uint32(header[12:16]) == storagecrc32c.Checksum(header[:12])
}

func makeFooter(count uint64, aggregate uint32) [footerSize]byte {
	var footer [footerSize]byte
	copy(footer[:8], footerMagic[:])
	binary.LittleEndian.PutUint64(footer[8:16], count)
	binary.LittleEndian.PutUint32(footer[16:20], aggregate)
	binary.LittleEndian.PutUint32(footer[20:24], storagecrc32c.Checksum(footer[:20]))
	return footer
}

func parseFooter(footer []byte) (uint64, uint32, error) {
	if len(footer) != footerSize || !bytes.Equal(footer[:8], footerMagic[:]) || binary.LittleEndian.Uint32(footer[20:24]) != storagecrc32c.Checksum(footer[:20]) {
		return 0, 0, ErrInvalidFooter
	}
	return binary.LittleEndian.Uint64(footer[8:16]), binary.LittleEndian.Uint32(footer[16:20]), nil
}

func frameExtent(keyBytes, valueBytes uint64) (uint64, bool) {
	total := uint64(frameHeaderSize)
	var ok bool
	if total, ok = checkedAdd(total, keyBytes); !ok {
		return 0, false
	}
	if total, ok = checkedAdd(total, valueBytes); !ok {
		return 0, false
	}
	return checkedAdd(total, frameTrailerSize)
}

func checkedAdd(left, right uint64) (uint64, bool) {
	if right > math.MaxUint64-left {
		return 0, false
	}
	return left + right, true
}

func checkedMul(left, right uint64) (uint64, bool) {
	if left != 0 && right > math.MaxUint64/left {
		return 0, false
	}
	return left * right, true
}

func maxIntAsUint64() uint64 { return uint64(^uint(0) >> 1) }

func writeExact(destination io.Writer, data []byte) error {
	n, err := destination.Write(data)
	if err != nil {
		return err
	}
	if n < 0 || n > len(data) {
		return ErrInvalidWriteCount
	}
	if n != len(data) {
		return io.ErrShortWrite
	}
	return nil
}

func readExact(source io.ReaderAt, destination []byte, offset int64) error {
	err := storageexactreadat.Read(source, destination, offset)
	if errors.Is(err, io.EOF) || errors.Is(err, storageexactreadat.ErrShortRead) {
		return ErrTruncated
	}
	return err
}

func absentInterface(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	switch reflected.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return reflected.IsNil()
	default:
		return false
	}
}

// Package storageleveldblogstreamread replays a strict LevelDB log stream.
package storageleveldblogstreamread

import (
	"errors"
	"io"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldblogblockcursor "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor"
	storageleveldblogreadblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block"
	storageleveldblogreassembly "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly"
)

// ErrIncompleteRecord reports an unfinished FIRST...LAST chain at file EOF.
var ErrIncompleteRecord = errors.New("LevelDB log stream reader: incomplete record at EOF")

// Record is one assembled logical record and the absolute offset of its first
// physical fragment.
type Record struct {
	Offset int64
	Bytes  []byte
}

// Reader lazily reads one physical block at a time from a stable file-size
// view. The caller must serialize calls to Next and must not copy a reader
// after first use.
type Reader struct {
	reader       io.ReaderAt
	fileSize     int64
	assembler    storageleveldblogreassembly.Assembler
	cursor       storageleveldblogblockcursor.Cursor
	cursorActive bool
	nextBlock    int64
	offset       int64
	recordOffset int64
	terminal     error
}

// New validates the reader, observed file size and record limit without
// reading from the file. Physical blocks are opened only as Next needs them.
func New(reader io.ReaderAt, fileSize int64, maxRecordBytes int) (Reader, error) {
	if reader == nil {
		return Reader{}, storageexactreadat.ErrNilReader
	}
	if fileSize < 0 {
		return Reader{}, storageleveldblogreadblock.ErrNegativeFileSize
	}
	assembler, err := storageleveldblogreassembly.New(maxRecordBytes)
	if err != nil {
		return Reader{}, err
	}
	return Reader{reader: reader, fileSize: fileSize, assembler: assembler}, nil
}

// Offset reports the next physical evidence position. On refusal it remains
// at the offending fragment or attempted block, and incomplete EOF reports the
// declared file end.
func (reader *Reader) Offset() int64 {
	if reader == nil {
		return 0
	}
	return reader.offset
}

// Next returns one complete logical record. Errors are sticky and never expose
// pending bytes from an incomplete or refused record.
func (reader *Reader) Next() (Record, bool, error) {
	if reader == nil {
		return Record{}, false, storageexactreadat.ErrNilReader
	}
	if reader.terminal != nil {
		return Record{}, false, reader.terminal
	}
	for {
		if !reader.cursorActive {
			if reader.nextBlock == reader.fileSize {
				reader.offset = reader.fileSize
				if _, pending := reader.assembler.Pending(); pending {
					return Record{}, false, reader.fail(reader.fileSize, ErrIncompleteRecord)
				}
				return Record{}, false, nil
			}
			cursor, err := storageleveldblogreadblock.Open(reader.reader, reader.fileSize, reader.nextBlock)
			if err != nil {
				return Record{}, false, reader.fail(reader.nextBlock, err)
			}
			reader.cursor = cursor
			reader.cursorActive = true
			reader.offset = reader.nextBlock
		}

		item, ok, err := reader.cursor.Next()
		if err != nil {
			return Record{}, false, reader.fail(reader.cursor.Offset(), err)
		}
		if !ok {
			end := reader.cursor.Offset()
			reader.offset = end
			reader.cursor = storageleveldblogblockcursor.Cursor{}
			reader.cursorActive = false
			reader.nextBlock = end
			continue
		}

		_, wasPending := reader.assembler.Pending()
		recordBytes, complete, err := reader.assembler.Accept(item.Fragment)
		if err != nil {
			return Record{}, false, reader.fail(item.Offset, err)
		}
		reader.offset = reader.cursor.Offset()
		if complete {
			recordOffset := item.Offset
			if wasPending {
				recordOffset = reader.recordOffset
			}
			return Record{Offset: recordOffset, Bytes: recordBytes}, true, nil
		}
		if !wasPending {
			reader.recordOffset = item.Offset
		}
	}
}

func (reader *Reader) fail(offset int64, err error) error {
	reader.offset = offset
	reader.terminal = err
	reader.cursor = storageleveldblogblockcursor.Cursor{}
	reader.cursorActive = false
	reader.assembler.Reset()
	reader.recordOffset = 0
	return err
}

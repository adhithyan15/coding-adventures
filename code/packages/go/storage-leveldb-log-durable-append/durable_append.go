// Package storageleveldblogdurableappend composes one exact LevelDB logical
// log-record append with a Sync acknowledgement.
package storageleveldblogdurableappend

import (
	"io"

	storageleveldblogrecordwrite "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write"
)

// SyncWriter is the positional writer used for an append and its durability
// acknowledgement. Append does not retain writer or payload after returning.
type SyncWriter interface {
	io.WriterAt
	Sync() error
}

// Stage reports the furthest append stage known to have been reached.
type Stage uint8

const (
	// StageNoEffects means validation refused before any physical write attempt.
	StageNoEffects Stage = iota
	// StageWriteAttempted means at least one WriterAt call was made, but the
	// complete logical append did not succeed.
	StageWriteAttempted
	// StageSyncUncertain means every physical write completed and Sync was
	// called, but Sync returned an error so durability is not acknowledged.
	StageSyncUncertain
	// StageDurable means all physical writes and Sync completed successfully.
	StageDurable
)

// Receipt is the append progress known when Append returns. End is zero until
// all physical writes complete; after that, it is the known exclusive logical
// end even when a Sync error leaves durability uncertain.
type Receipt struct {
	Stage Stage
	End   int64
}

// Append writes and syncs one complete LevelDB logical log record at offset.
// The caller owns exclusive append-position access and must keep payload stable
// for this synchronous call. Every error is returned unchanged. Invalid input
// causes no writes; a failed write prevents Sync; a successful physical append
// receives exactly one Sync call, including an empty logical record's header.
func Append(writer SyncWriter, offset int64, payload []byte) (Receipt, error) {
	if writer == nil {
		_, err := storageleveldblogrecordwrite.Append(nil, offset, payload)
		return Receipt{Stage: StageNoEffects}, err
	}

	tracked := &attemptWriterAt{writer: writer}
	end, err := storageleveldblogrecordwrite.Append(tracked, offset, payload)
	if err != nil {
		stage := StageNoEffects
		if tracked.attempted {
			stage = StageWriteAttempted
		}
		return Receipt{Stage: stage}, err
	}

	receipt := Receipt{Stage: StageSyncUncertain, End: end}
	if err := writer.Sync(); err != nil {
		return receipt, err
	}
	receipt.Stage = StageDurable
	return receipt, nil
}

type attemptWriterAt struct {
	writer    io.WriterAt
	attempted bool
}

func (writer *attemptWriterAt) WriteAt(payload []byte, offset int64) (int, error) {
	writer.attempted = true
	return writer.writer.WriteAt(payload, offset)
}

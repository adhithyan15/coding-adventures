package storageleveldblogreplayphysicalfault

import (
	"math"
	"testing"

	storageleveldblogblockcursor "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

func TestClassifyValidReplayFaultShapes(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	for _, test := range []struct {
		name     string
		start    int64
		observed int
		offset   int64
		fault    error
		want     Decision
	}{
		{"short-torn-header-eof", 0, 6, 2, storageleveldblogblockcursor.ErrTruncatedHeader, Decision{Action: EndOfFile, DropBytes: 4}},
		{"short-torn-payload-eof", block, 20, block + 7, storageleveldblogfragment.ErrShortInput, Decision{Action: EndOfFile, DropBytes: 13}},
		{"short-boundary-eof", 2 * block, 100, 2*block + 93, storageleveldblogfragment.ErrInvalidBoundary, Decision{Action: EndOfFile, DropBytes: 7}},
		{"full-boundary-bad-length", 3 * block, storageleveldblogfragment.BlockBytes, 4*block - 7, storageleveldblogfragment.ErrInvalidBoundary, Decision{Action: ReportBadLength, DropBytes: 7}},
		{"full-boundary-tail-bad-length", 4 * block, storageleveldblogfragment.BlockBytes, 4*block + storageleveldblogfragment.BlockBytes - 15, storageleveldblogfragment.ErrInvalidBoundary, Decision{Action: ReportBadLength, DropBytes: 15}},
		{"short-checksum", 5 * block, 40, 5*block + 17, storageleveldblogfragment.ErrChecksumMismatch, Decision{Action: ReportChecksum, DropBytes: 23}},
		{"full-checksum", 6 * block, storageleveldblogfragment.BlockBytes, 7*block - 9, storageleveldblogfragment.ErrChecksumMismatch, Decision{Action: ReportChecksum, DropBytes: 9}},
		{"zero-slot-skip", 7 * block, 100, 7*block + 14, storageleveldblogblockcursor.ErrZeroTypeSlot, Decision{Action: SkipBlock, DropBytes: 86}},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Classify(test.start, test.observed, test.offset, test.fault)
			if err != nil || got != test.want {
				t.Fatalf("Classify=(%+v,%v), want %+v", got, err, test.want)
			}
		})
	}
}

func TestClassifyRejectsInvalidObservationsBeforeOffsets(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	for _, test := range []struct {
		name   string
		start  int64
		size   int
		offset int64
		want   error
	}{
		{"negative start", -1, 1, -1, ErrInvalidObservation},
		{"unaligned start", 1, 1, 1, ErrInvalidObservation},
		{"negative count", 0, -1, 0, ErrInvalidObservation},
		{"oversized count", 0, storageleveldblogfragment.BlockBytes + 1, 0, ErrInvalidObservation},
		{"signed end overflow", block * (math.MaxInt64 / block), storageleveldblogfragment.BlockBytes, block * (math.MaxInt64 / block), ErrInvalidObservation},
		{"below observed block", block, 7, block - 1, ErrInvalidOffset},
		{"at observation end", block, 7, block + 7, ErrInvalidOffset},
		{"empty observation", block, 0, block, ErrInvalidOffset},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Classify(test.start, test.size, test.offset, storageleveldblogfragment.ErrChecksumMismatch)
			if got != (Decision{}) || err != test.want {
				t.Fatalf("Classify=(%+v,%v), want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestClassifyRejectsImpossibleOrUnrelatedFaults(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	other := storageleveldblogfragment.ErrInvalidType
	for _, test := range []struct {
		name   string
		start  int64
		size   int
		offset int64
		fault  error
	}{
		{"full torn header", 0, storageleveldblogfragment.BlockBytes, 0, storageleveldblogblockcursor.ErrTruncatedHeader},
		{"short truncated header with full header remaining", 0, 20, 0, storageleveldblogblockcursor.ErrTruncatedHeader},
		{"short input without full header", 0, 6, 0, storageleveldblogfragment.ErrShortInput},
		{"checksum short tail", block, 6, block, storageleveldblogfragment.ErrChecksumMismatch},
		{"boundary short tail", 2 * block, 6, 2 * block, storageleveldblogfragment.ErrInvalidBoundary},
		{"zero slot short tail", 3 * block, 6, 3 * block, storageleveldblogblockcursor.ErrZeroTypeSlot},
		{"strict unknown type", 4 * block, 7, 4 * block, other},
		{"strict nonzero trailer", 5 * block, storageleveldblogfragment.BlockBytes, 6*block - 3, storageleveldblogblockcursor.ErrNonzeroTrailer},
		{"nil fault", 6 * block, 7, 6 * block, nil},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Classify(test.start, test.size, test.offset, test.fault)
			if got != (Decision{}) || err != ErrUnexpectedFault {
				t.Fatalf("Classify=(%+v,%v), want zero/%v", got, err, ErrUnexpectedFault)
			}
		})
	}
}

func TestClassifyShortInputErrorIsFinalEOFOnly(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	if got, err := Classify(0, storageleveldblogfragment.HeaderBytes+1, 0, storageleveldblogfragment.ErrShortInput); err != nil || got != (Decision{Action: EndOfFile, DropBytes: storageleveldblogfragment.HeaderBytes + 1}) {
		t.Fatalf("short final input=(%+v,%v)", got, err)
	}
	if got, err := Classify(0, storageleveldblogfragment.BlockBytes, 0, storageleveldblogfragment.ErrShortInput); got != (Decision{}) || err != ErrUnexpectedFault {
		t.Fatalf("full short input=(%+v,%v)", got, err)
	}
	if got, err := Classify(block, 7, block, storageleveldblogfragment.ErrShortInput); err != nil || got.Action != EndOfFile {
		t.Fatalf("declared payload beyond short input=(%+v,%v)", got, err)
	}
}

func FuzzClassifyPhysicalFault(f *testing.F) {
	f.Add(int64(0), uint16(7), int64(0), uint8(0))
	f.Add(int64(storageleveldblogfragment.BlockBytes), uint16(100), int64(7), uint8(2))
	f.Add(int64(0), uint16(storageleveldblogfragment.BlockBytes), int64(storageleveldblogfragment.BlockBytes-7), uint8(1))
	f.Fuzz(func(t *testing.T, start int64, observed uint16, rawOffset int64, kind uint8) {
		var fault error
		switch kind % 6 {
		case 0:
			fault = storageleveldblogblockcursor.ErrTruncatedHeader
		case 1:
			fault = storageleveldblogfragment.ErrInvalidBoundary
		case 2:
			fault = storageleveldblogfragment.ErrShortInput
		case 3:
			fault = storageleveldblogfragment.ErrChecksumMismatch
		case 4:
			fault = storageleveldblogblockcursor.ErrZeroTypeSlot
		}
		_, _ = Classify(start, int(observed), rawOffset, fault)
	})
}

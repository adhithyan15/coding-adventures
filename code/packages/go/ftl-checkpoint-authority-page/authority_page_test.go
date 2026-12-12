package ftlcheckpointauthoritypage

import (
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"os"
	"testing"

	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

type goldenFile struct {
	Vectors []struct {
		Name          string `json:"name"`
		Bank          uint8  `json:"bank"`
		GenerationHex string `json:"generation_hex"`
		SequenceHex   string `json:"mixed_sequence_hex"`
		LengthHex     string `json:"checkpoint_length_hex"`
		ChecksumHex   string `json:"checkpoint_checksum_hex"`
		FrameHex      string `json:"frame_hex"`
	} `json:"vectors"`
}

func TestEncodeSlotAndInspectEveryAuthorityGolden(t *testing.T) {
	data, err := os.ReadFile("../ftl-checkpoint-bank-authority/testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var fixtures goldenFile
	if err := json.Unmarshal(data, &fixtures); err != nil {
		t.Fatal(err)
	}
	for _, fixture := range fixtures.Vectors {
		t.Run(fixture.Name, func(t *testing.T) {
			frame, err := hex.DecodeString(fixture.FrameHex)
			if err != nil || len(frame) != ftlcheckpointbankauthority.FrameSize {
				t.Fatalf("bad shared authority golden: %v", err)
			}
			var expected ftlcheckpointbankauthority.Record
			expected.Bank = fixture.Bank
			expected.Generation = parseFixedHex(t, fixture.GenerationHex)
			expected.MixedSequence = parseFixedHex(t, fixture.SequenceHex)
			expected.CheckpointLength = uint32(parseFixedHex(t, fixture.LengthHex))
			expected.CheckpointChecksum = uint32(parseFixedHex(t, fixture.ChecksumHex))
			want, err := EncodeSlot(expected)
			if err != nil || string(want[:52]) != string(frame) || want[52] != 0 {
				t.Fatalf("EncodeSlot = %x, %v", want, err)
			}
			page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), want[:]...), Programmed: true}
			got, state, err := Inspect(page)
			if err != nil || got != expected || state != ftlmappingrecordpage.Committed {
				t.Fatalf("Inspect = %#v, %v, %v; want %#v, Committed", got, state, err, expected)
			}
			page.Bytes[0] ^= 0xff
			if got != expected {
				t.Fatal("Inspect retained caller page storage")
			}
		})
	}
}

func TestEveryPrefixAcknowledgementAndRetry(t *testing.T) {
	records := []ftlcheckpointbankauthority.Record{
		{Bank: 0, Generation: 1, CheckpointLength: 16},
		{Bank: 1, Generation: math.MaxUint64, MixedSequence: math.MaxUint64, CheckpointLength: 1220, CheckpointChecksum: math.MaxUint32},
		{Bank: 0, Generation: 0x0102030405060708, MixedSequence: 0xfedcba9876543210, CheckpointLength: 16},
		{Bank: 1, Generation: 0x8000000000000001, MixedSequence: 0x0123456789abcdef, CheckpointLength: 1220, CheckpointChecksum: 0x10203040},
	}
	for vector, record := range records {
		t.Run(fmt.Sprintf("layout-%d", vector), func(t *testing.T) {
			encoded, err := EncodeSlot(record)
			if err != nil {
				t.Fatal(err)
			}
			if encoded[52] != 0 {
				t.Fatal("commit marker is not terminal")
			}
			erased := erasedPage()
			for prefix := 0; prefix < SlotSize; prefix++ {
				outcome, err := Program(erased, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
				if err != nil || outcome.Acknowledged || !outcome.State.Programmed {
					t.Fatalf("prefix %d => %#v, %v", prefix, outcome, err)
				}
				got, state, err := Inspect(outcome.State)
				if err != nil || got != (ftlcheckpointbankauthority.Record{}) || state != ftlmappingrecordpage.Spent {
					t.Fatalf("prefix %d Inspect = %#v, %v, %v; want zero Spent", prefix, got, state, err)
				}
				if outcome.State.Bytes[52] != 0xff {
					t.Fatalf("prefix %d persisted terminal marker early", prefix)
				}
				if retry, retryErr := Program(outcome.State, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}); !errors.Is(retryErr, nandpageprogramcuts.ErrAlreadyProgrammed) || !isZeroOutcome(retry) {
					t.Fatalf("prefix %d retry = %#v, %v", prefix, retry, retryErr)
				}
			}
		})
	}
	record := records[1]
	erased := erasedPage()
	for _, cut := range []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}, {Kind: nandpageprogramcuts.AfterMedia}, {Kind: nandpageprogramcuts.Complete}} {
		outcome, err := Program(erased, record, cut)
		if err != nil {
			t.Fatalf("cut %#v: %v", cut, err)
		}
		if outcome.Acknowledged != (cut.Kind == nandpageprogramcuts.Complete) {
			t.Fatalf("cut %#v ack=%v", cut, outcome.Acknowledged)
		}
		wantState := ftlmappingrecordpage.Erased
		if cut.Kind != nandpageprogramcuts.BeforeAccept {
			wantState = ftlmappingrecordpage.Committed
		}
		got, state, err := Inspect(outcome.State)
		if err != nil || state != wantState {
			t.Fatalf("cut %#v Inspect state=%v err=%v", cut, state, err)
		}
		if cut.Kind == nandpageprogramcuts.BeforeAccept {
			if got != (ftlcheckpointbankauthority.Record{}) || outcome.State.Programmed {
				t.Fatalf("before accept did not preserve erased state: %#v", outcome)
			}
		} else if got != record {
			t.Fatalf("cut %#v Inspect=%#v", cut, got)
		}
		if cut.Kind != nandpageprogramcuts.BeforeAccept {
			if retry, retryErr := Program(outcome.State, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}); !errors.Is(retryErr, nandpageprogramcuts.ErrAlreadyProgrammed) || !isZeroOutcome(retry) {
				t.Fatalf("cut %#v retry = %#v, %v", cut, retry, retryErr)
			}
		}
	}
}

func TestCodecAndNANDRefusalIdentityAndPrecedence(t *testing.T) {
	invalid := ftlcheckpointbankauthority.Record{Bank: 2, Generation: 0, CheckpointLength: 0}
	if slot, err := EncodeSlot(invalid); !errors.Is(err, ftlcheckpointbankauthority.ErrBank) || slot != ([SlotSize]byte{}) {
		t.Fatalf("EncodeSlot codec refusal = %x, %v; want zero slot, bank error", slot, err)
	}
	if outcome, err := Program(nandpageprogramcuts.PageState{Bytes: []byte{1}}, invalid, nandpageprogramcuts.Cut{Kind: 99}); !errors.Is(err, ftlcheckpointbankauthority.ErrBank) || !isZeroOutcome(outcome) {
		t.Fatalf("codec refusal must precede physical and cut errors: %#v %v", outcome, err)
	}
	valid := ftlcheckpointbankauthority.Record{Bank: 0, Generation: 1, CheckpointLength: 16}
	for _, tc := range []struct {
		name string
		page nandpageprogramcuts.PageState
		cut  nandpageprogramcuts.Cut
		want error
	}{
		{"invalid page before invalid cut", nandpageprogramcuts.PageState{Bytes: []byte{1}}, nandpageprogramcuts.Cut{Kind: 99}, nandpageprogramcuts.ErrInvalidPageState},
		{"invalid cut", erasedPage(), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: SlotSize}, nandpageprogramcuts.ErrInvalidCut},
		{"already programmed", nandpageprogramcuts.PageState{Bytes: make([]byte, SlotSize), Programmed: true}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}, nandpageprogramcuts.ErrAlreadyProgrammed},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Program(tc.page, valid, tc.cut)
			if !errors.Is(err, tc.want) || !isZeroOutcome(got) {
				t.Fatalf("Program = %#v, %v; want zero, %v", got, err, tc.want)
			}
		})
	}
}

func TestInspectPhysicalShapeMarkerAndCodecOrder(t *testing.T) {
	if got, state, err := Inspect(erasedPage()); got != (ftlcheckpointbankauthority.Record{}) || state != ftlmappingrecordpage.Erased || err != nil {
		t.Fatalf("erased => %#v, %v, %v", got, state, err)
	}
	page := erasedPage()
	page.Bytes[0] = 0
	if got, state, err := Inspect(page); got != (ftlcheckpointbankauthority.Record{}) || state != 0 || !errors.Is(err, nandpageprogramcuts.ErrInvalidPageState) {
		t.Fatalf("unprogrammed nonerased => %#v, %v, %v", got, state, err)
	}
	page = erasedPage()
	page.Programmed = true
	if got, state, err := Inspect(page); got != (ftlcheckpointbankauthority.Record{}) || state != ftlmappingrecordpage.Spent || err != nil {
		t.Fatalf("spent erased bytes => %#v, %v, %v", got, state, err)
	}
	page.Bytes[52] = 1
	if got, state, err := Inspect(page); got != (ftlcheckpointbankauthority.Record{}) || state != 0 || !errors.Is(err, ftlmappingrecordpage.ErrCommitMarker) {
		t.Fatalf("invalid marker => %#v, %v, %v", got, state, err)
	}
	// An erased terminal marker gates decoding, even if the payload is corrupt.
	page.Bytes[52] = 0xff
	page.Bytes[0] = 0
	if got, state, err := Inspect(page); got != (ftlcheckpointbankauthority.Record{}) || state != ftlmappingrecordpage.Spent || err != nil {
		t.Fatalf("spent corrupt payload must not decode: %#v, %v, %v", got, state, err)
	}
	// A committed marker admits the FTCA decoder and preserves its checksum error.
	page.Bytes[52] = 0
	if got, state, err := Inspect(page); got != (ftlcheckpointbankauthority.Record{}) || state != 0 || !errors.Is(err, ftlcheckpointbankauthority.ErrMagic) {
		t.Fatalf("committed bad FTCA => %#v, %v, %v", got, state, err)
	}
	valid, _ := EncodeSlot(ftlcheckpointbankauthority.Record{Bank: 0, Generation: 1, CheckpointLength: 16})
	for _, tc := range []struct {
		name string
		byte int
		want error
	}{
		{"authority checksum", 48, ftlcheckpointbankauthority.ErrChecksum},
		{"authority reserved", 32, ftlcheckpointbankauthority.ErrReserved},
	} {
		t.Run(tc.name, func(t *testing.T) {
			copyPage := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), valid[:]...), Programmed: true}
			copyPage.Bytes[tc.byte] ^= 1
			got, state, err := Inspect(copyPage)
			if got != (ftlcheckpointbankauthority.Record{}) || state != 0 || !errors.Is(err, tc.want) {
				t.Fatalf("Inspect = %#v, %v, %v; want zero, zero, %v", got, state, err, tc.want)
			}
		})
	}
	if got, state, err := Inspect(nandpageprogramcuts.PageState{Bytes: make([]byte, SlotSize)}); got != (ftlcheckpointbankauthority.Record{}) || state != 0 || !errors.Is(err, nandpageprogramcuts.ErrInvalidPageState) {
		t.Fatalf("bad length => %#v, %v, %v", got, state, err)
	}
}

func TestMarkerGateCleanControl(t *testing.T) {
	record := ftlcheckpointbankauthority.Record{Bank: 1, Generation: 1, CheckpointLength: 16}
	page := erasedPage()
	outcome, err := Program(page, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 52})
	if err != nil {
		t.Fatal(err)
	}
	got, state, err := Inspect(outcome.State)
	if err != nil || got != (ftlcheckpointbankauthority.Record{}) || state != ftlmappingrecordpage.Spent {
		t.Fatalf("payload-without-marker must remain Spent: %#v %v %v", got, state, err)
	}
}

func TestAuthorityDecoderCleanControl(t *testing.T) {
	record := ftlcheckpointbankauthority.Record{Bank: 1, Generation: math.MaxUint64, MixedSequence: 7, CheckpointLength: 1220}
	page, err := Program(erasedPage(), record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	got, state, err := Inspect(page.State)
	if err != nil || got != record || state != ftlmappingrecordpage.Committed {
		t.Fatalf("committed authority must decode: %#v %v %v", got, state, err)
	}
}

func FuzzInspectAuthorityPage(f *testing.F) {
	valid, _ := EncodeSlot(ftlcheckpointbankauthority.Record{Bank: 1, Generation: math.MaxUint64, CheckpointLength: 1220})
	f.Add(valid[:], true)
	f.Add(erasedPage().Bytes, false)
	f.Add([]byte{1, 2, 3}, true)
	f.Fuzz(func(t *testing.T, bytes []byte, programmed bool) {
		got, state, err := Inspect(nandpageprogramcuts.PageState{Bytes: bytes, Programmed: programmed})
		if err != nil {
			if got != (ftlcheckpointbankauthority.Record{}) || state != 0 {
				t.Fatal("refusal returned nonzero result")
			}
			return
		}
		if state == ftlmappingrecordpage.Committed {
			encoded, encodeErr := EncodeSlot(got)
			if encodeErr != nil || string(encoded[:52]) != string(bytes[:52]) || bytes[52] != 0 {
				t.Fatal("committed authority did not round-trip")
			}
		} else if got != (ftlcheckpointbankauthority.Record{}) {
			t.Fatal("noncommitted state returned nonzero record")
		}
	})
}

func parseFixedHex(t *testing.T, value string) uint64 {
	t.Helper()
	if len(value) == 0 || len(value) > 16 {
		t.Fatalf("invalid fixed hex width %q", value)
	}
	var result uint64
	for _, digit := range value {
		result <<= 4
		switch {
		case digit >= '0' && digit <= '9':
			result |= uint64(digit - '0')
		case digit >= 'a' && digit <= 'f':
			result |= uint64(digit-'a') + 10
		default:
			t.Fatalf("invalid hex digit %q", digit)
		}
	}
	return result
}

func erasedPage() nandpageprogramcuts.PageState {
	bytes := make([]byte, SlotSize)
	for i := range bytes {
		bytes[i] = 0xff
	}
	return nandpageprogramcuts.PageState{Bytes: bytes}
}

func isZeroOutcome(outcome nandpageprogramcuts.Outcome) bool {
	return !outcome.Acknowledged && !outcome.State.Programmed && outcome.State.Bytes == nil
}

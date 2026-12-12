package ftlmetadatarecordslot

import (
	"bytes"
	"encoding/hex"
	"errors"
	"math"
	"reflect"
	"testing"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const pageWidth = ftlmappingrecord.FrameSize + 1

func sampleMapping() ftlmappingrecord.Record {
	return ftlmappingrecord.Record{
		Kind: ftlmappingrecord.Publish, Sequence: 9, Logical: 2, Physical: 5,
		CompletedErases: 3,
	}
}

func sampleIntent() ftleraseroleevidence.RetainedIntent {
	return ftleraseroleevidence.RetainedIntent{
		Sequence: 17, Block: 3, CompletedErases: 4,
		Stale: []bool{true, false, true, false, false},
	}
}

func payloadFor(t *testing.T, family Family) [pageWidth]byte {
	t.Helper()
	var payload [pageWidth]byte
	switch family {
	case Mapping:
		frame, err := ftlmappingrecord.Encode(sampleMapping())
		if err != nil {
			t.Fatal(err)
		}
		copy(payload[:], frame[:])
	case EraseIntent:
		encoded, err := EncodeEraseIntentSlot(sampleIntent())
		if err != nil {
			t.Fatal(err)
		}
		copy(payload[:], encoded[:])
	default:
		t.Fatalf("invalid sample family %d", family)
	}
	payload[pageWidth-1] = 0
	return payload
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, pageWidth)}
}

func zeroObservation(value Observation) bool {
	return reflect.DeepEqual(value, Observation{})
}

func zeroRecords(value Observation) bool {
	return value.Mapping == (ftlmappingrecord.Record{}) &&
		zeroIntent(value.EraseIntent)
}

func zeroIntent(value ftleraseroleevidence.RetainedIntent) bool {
	return value.Sequence == 0 && value.Block == 0 &&
		value.CompletedErases == 0 && len(value.Stale) == 0
}

func sameIntent(left, right ftleraseroleevidence.RetainedIntent) bool {
	return left.Sequence == right.Sequence && left.Block == right.Block &&
		left.CompletedErases == right.CompletedErases && reflect.DeepEqual(left.Stale, right.Stale)
}

func TestEncodeEraseIntentSlotMatchesPortableFramesAndCuts(t *testing.T) {
	cases := []struct {
		name   string
		intent ftleraseroleevidence.RetainedIntent
		golden string
	}{
		{
			name:   "nine-page cross-byte mask",
			intent: ftleraseroleevidence.RetainedIntent{Sequence: 0x0102030405060708, Block: 3, CompletedErases: 0x0001020304050607, Stale: []bool{true, false, false, false, false, false, false, true, true}},
			golden: "46544c450101090008070605040302010300000000000000070605040302010081010000000000000000000000000000f9c9db33",
		},
		{
			name:   "maximum 128-page mask",
			intent: ftleraseroleevidence.RetainedIntent{Sequence: math.MaxUint64, Block: 0, CompletedErases: ftleraseintentrecord.MaxCompletedErases, Stale: maskAt128(0, 8, 127)},
			golden: "46544c4501018000ffffffffffffffff0000000000000000ffffffffffff1f0001010000000000000000000000000080dfcc494a",
		},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			frame, err := hex.DecodeString(test.golden)
			if err != nil || len(frame) != ftleraseintentrecord.FrameSize {
				t.Fatalf("invalid pinned frame: %v", err)
			}
			got, err := EncodeEraseIntentSlot(test.intent)
			if err != nil {
				t.Fatalf("EncodeEraseIntentSlot: %v", err)
			}
			var modeledSlot [pageWidth]byte
			copy(modeledSlot[:ftleraseintentrecord.FrameSize], frame)
			modeledSlot[ftleraseintentrecord.FrameSize] = 0
			if !bytes.Equal(got[:ftleraseintentrecord.FrameSize], modeledSlot[:ftleraseintentrecord.FrameSize]) {
				t.Fatalf("encoded frame bytes mismatch: got %x, want %x", got[:ftleraseintentrecord.FrameSize], modeledSlot[:ftleraseintentrecord.FrameSize])
			}
			if got[ftleraseintentrecord.FrameSize] != modeledSlot[ftleraseintentrecord.FrameSize] {
				t.Fatalf("terminal marker = %02x, want %02x", got[ftleraseintentrecord.FrameSize], modeledSlot[ftleraseintentrecord.FrameSize])
			}
			codecFrame, err := ftleraseintentrecord.Encode(test.intent)
			if err != nil || !bytes.Equal(codecFrame[:], frame) {
				t.Fatalf("codec frame=%x/%v, want pinned %x", codecFrame, err, frame)
			}

			beforeBytes := bytes.Repeat([]byte{0xff}, len(got))
			before := nandpageprogramcuts.PageState{Bytes: beforeBytes}
			cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
			for prefix := 0; prefix <= ftleraseintentrecord.FrameSize; prefix++ {
				cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
			}
			cuts = append(cuts,
				nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia},
				nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete},
			)
			if len(cuts) != 56 {
				t.Fatalf("cut count=%d, want 56", len(cuts))
			}
			for _, cut := range cuts {
				outcome, err := nandpageprogramcuts.Apply(pageWidth, before, got[:], cut)
				if err != nil {
					t.Fatalf("Apply(%+v): %v", cut, err)
				}
				observation, err := Inspect(outcome.State)
				if err != nil {
					t.Fatalf("Inspect(%+v): %v", cut, err)
				}
				wantState := ftlmappingrecordpage.Spent
				wantAck := cut.Kind == nandpageprogramcuts.Complete
				if cut.Kind == nandpageprogramcuts.BeforeAccept {
					wantState = ftlmappingrecordpage.Erased
				}
				if cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete {
					wantState = ftlmappingrecordpage.Committed
				}
				if outcome.Acknowledged != wantAck || observation.State != wantState {
					t.Fatalf("cut %+v state/ack=%v/%v, want %v/%v", cut, observation.State, outcome.Acknowledged, wantState, wantAck)
				}
				if cut.Kind == nandpageprogramcuts.AfterPrefix {
					if outcome.State.Bytes[ftleraseintentrecord.FrameSize] != 0xff || observation.Family != NoRecord || !zeroRecords(observation) {
						t.Fatalf("prefix %+v exposed terminal marker or record: page=%x observation=%+v", cut, outcome.State.Bytes, observation)
					}
					if cut.PrefixBytes == ftleraseintentrecord.FrameSize && !bytes.Equal(outcome.State.Bytes[:ftleraseintentrecord.FrameSize], frame) {
						t.Fatalf("full-frame prefix does not contain the exact frame: %x", outcome.State.Bytes)
					}
				}
				if wantState == ftlmappingrecordpage.Committed {
					if observation.Family != EraseIntent || !sameIntent(observation.EraseIntent, test.intent) || observation.Mapping != (ftlmappingrecord.Record{}) {
						t.Fatalf("committed cut %+v dispatched wrong record: %+v", cut, observation)
					}
				}
			}
		})
	}
}

func TestEncodeEraseIntentSlotValidationParityAndOwnership(t *testing.T) {
	tooMany := make([]bool, 129)
	cases := []struct {
		name   string
		intent ftleraseroleevidence.RetainedIntent
		want   error
	}{
		{"sequence before block", ftleraseroleevidence.RetainedIntent{Block: -1, CompletedErases: ftleraseintentrecord.MaxCompletedErases + 1, Stale: tooMany}, ftleraseintentrecord.ErrSequence},
		{"block before generation", ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: -1, CompletedErases: ftleraseintentrecord.MaxCompletedErases + 1, Stale: tooMany}, ftleraseintentrecord.ErrBlock},
		{"minimum signed block", ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: math.MinInt64, Stale: []bool{true}}, ftleraseintentrecord.ErrBlock},
		{"generation before width", ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 0, CompletedErases: ftleraseintentrecord.MaxCompletedErases + 1, Stale: tooMany}, ftleraseintentrecord.ErrGeneration},
		{"page count before empty mask", ftleraseroleevidence.RetainedIntent{Sequence: 1, Stale: tooMany}, ftleraseintentrecord.ErrPageCount},
		{"zero page count", ftleraseroleevidence.RetainedIntent{Sequence: 1}, ftleraseintentrecord.ErrPageCount},
		{"empty stale mask", ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 0, Stale: []bool{false}}, ftleraseintentrecord.ErrNoStalePages},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := EncodeEraseIntentSlot(test.intent)
			if err != test.want || got != ([pageWidth]byte{}) {
				t.Fatalf("EncodeEraseIntentSlot=%x/%v, want zero/exact %v", got, err, test.want)
			}
			codec, codecErr := ftleraseintentrecord.Encode(test.intent)
			if err != codecErr || codec != ([ftleraseintentrecord.FrameSize]byte{}) {
				t.Fatalf("wrapper refusal %v differs from codec %v", err, codecErr)
			}
		})
	}

	for width := 1; width <= ftleraseintentrecord.MaxPageCount; width++ {
		stale := make([]bool, width)
		stale[0] = true
		if width > 7 {
			stale[7] = true
		}
		if width > 8 {
			stale[8] = true
		}
		stale[width-1] = true
		intent := ftleraseroleevidence.RetainedIntent{Sequence: uint64(width), Block: int64(width - 1), CompletedErases: uint64(width - 1), Stale: stale}
		slot, err := EncodeEraseIntentSlot(intent)
		frame, frameErr := ftleraseintentrecord.Encode(intent)
		if err != nil || frameErr != nil || !bytes.Equal(slot[:ftleraseintentrecord.FrameSize], frame[:]) || slot[ftleraseintentrecord.FrameSize] != 0 {
			t.Fatalf("width %d wrapper/model mismatch: %x/%v frame=%x/%v", width, slot, err, frame, frameErr)
		}
	}

	maxBlockIntent := ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: math.MaxInt64, Stale: []bool{true}}
	maxBlockSlot, maxBlockErr := EncodeEraseIntentSlot(maxBlockIntent)
	maxBlockFrame, maxFrameErr := ftleraseintentrecord.Encode(maxBlockIntent)
	if maxBlockErr != nil || maxFrameErr != nil || !bytes.Equal(maxBlockSlot[:ftleraseintentrecord.FrameSize], maxBlockFrame[:]) || maxBlockSlot[ftleraseintentrecord.FrameSize] != 0 {
		t.Fatalf("maximum signed block encode=%x/%v frame=%x/%v", maxBlockSlot, maxBlockErr, maxBlockFrame, maxFrameErr)
	}

	intent := sampleIntent()
	slot, err := EncodeEraseIntentSlot(intent)
	if err != nil {
		t.Fatal(err)
	}
	original := slot
	intent.Stale[0] = !intent.Stale[0]
	if slot != original {
		t.Fatal("returned slot aliases stale-mask input")
	}
	if slot == ([pageWidth]byte{}) {
		t.Fatal("successful slot is zero")
	}
}

func maskAt128(indices ...int) []bool {
	mask := make([]bool, ftleraseintentrecord.MaxPageCount)
	for _, index := range indices {
		mask[index] = true
	}
	return mask
}

func TestProgramCutsBothRecordFamilies(t *testing.T) {
	for _, family := range []Family{Mapping, EraseIntent} {
		payload := payloadFor(t, family)
		cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
		for prefix := 0; prefix <= ftlmappingrecord.FrameSize; prefix++ {
			cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
		}
		cuts = append(cuts,
			nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia},
			nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete},
		)
		for _, cut := range cuts {
			outcome, err := nandpageprogramcuts.Apply(pageWidth, erasedPage(), payload[:], cut)
			if err != nil {
				t.Fatalf("family=%d Apply(%+v): %v", family, cut, err)
			}
			got, err := Inspect(outcome.State)
			if err != nil {
				t.Fatalf("family=%d cut=%+v: dispatch requires committed terminal: %v", family, cut, err)
			}
			wantState := ftlmappingrecordpage.Spent
			if cut.Kind == nandpageprogramcuts.BeforeAccept {
				wantState = ftlmappingrecordpage.Erased
			} else if cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete {
				wantState = ftlmappingrecordpage.Committed
			}
			if got.State != wantState {
				t.Fatalf("family=%d cut=%+v state=%v; want %v", family, cut, got.State, wantState)
			}
			if wantState != ftlmappingrecordpage.Committed {
				if got.Family != NoRecord || !zeroRecords(got) {
					t.Fatalf("family=%d cut=%+v exposed record: %+v", family, cut, got)
				}
				continue
			}
			if got.Family != family {
				t.Fatalf("family=%d cut=%+v dispatched family=%d", family, cut, got.Family)
			}
			if family == Mapping {
				if got.Mapping != sampleMapping() || !zeroIntent(got.EraseIntent) {
					t.Fatalf("mapping result contains wrong/inactive data: %+v", got)
				}
				old, oldState, oldErr := ftlmappingrecordpage.Inspect(outcome.State)
				if oldErr != nil || oldState != got.State || old != got.Mapping {
					t.Fatalf("old mapping inspector=(%+v,%v,%v); mixed=(%+v,nil)", old, oldState, oldErr, got)
				}
			} else if !reflect.DeepEqual(got.EraseIntent, sampleIntent()) || got.Mapping != (ftlmappingrecord.Record{}) {
				t.Fatalf("erase-intent result contains wrong/inactive data: %+v", got)
			}
		}
	}
}

func TestEnvelopePrecedesDispatchAndSpentIsOpaque(t *testing.T) {
	for _, page := range []nandpageprogramcuts.PageState{
		{},
		{Bytes: bytes.Repeat([]byte{0}, pageWidth)},
		{Bytes: bytes.Repeat([]byte{0}, pageWidth-1), Programmed: true},
	} {
		got, err := Inspect(page)
		if !errors.Is(err, nandpageprogramcuts.ErrInvalidPageState) || !zeroObservation(got) {
			t.Fatalf("invalid envelope got=%+v err=%v", got, err)
		}
	}
	badMarker := nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, pageWidth), Programmed: true}
	badMarker.Bytes[pageWidth-1] = 0x7f
	if got, err := Inspect(badMarker); !errors.Is(err, ftlmappingrecordpage.ErrCommitMarker) || !zeroObservation(got) {
		t.Fatalf("bad marker got=%+v err=%v", got, err)
	}

	unknown := nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0}, pageWidth), Programmed: true}
	copy(unknown.Bytes, "NOPE")
	if got, err := Inspect(unknown); err != ErrUnknownFamily || !zeroObservation(got) {
		t.Fatalf("unknown committed magic got=%+v err=%v", got, err)
	}
	unknown.Bytes[pageWidth-1] = 0xff
	if got, err := Inspect(unknown); err != nil || got.State != ftlmappingrecordpage.Spent || got.Family != NoRecord || !zeroRecords(got) {
		t.Fatalf("unknown spent frame was decoded: got=%+v err=%v", got, err)
	}
}

func TestDecoderRefusalsPreserveIdentityAndZeroObservation(t *testing.T) {
	for _, test := range []struct {
		name   string
		family Family
		mutate func(*[pageWidth]byte)
		want   error
	}{
		{"mapping version", Mapping, func(frame *[pageWidth]byte) { frame[4] = 2 }, ftlmappingrecord.ErrVersion},
		{"mapping kind", Mapping, func(frame *[pageWidth]byte) { frame[5] = 0 }, ftlmappingrecord.ErrKind},
		{"mapping checksum", Mapping, func(frame *[pageWidth]byte) { frame[12] ^= 1 }, ftlmappingrecord.ErrChecksum},
		{"erase-intent version", EraseIntent, func(frame *[pageWidth]byte) { frame[4] = 2 }, ftleraseintentrecord.ErrVersion},
		{"erase-intent kind", EraseIntent, func(frame *[pageWidth]byte) { frame[5] = 0 }, ftleraseintentrecord.ErrKind},
		{"erase-intent checksum", EraseIntent, func(frame *[pageWidth]byte) { frame[12] ^= 1 }, ftleraseintentrecord.ErrChecksum},
	} {
		t.Run(test.name, func(t *testing.T) {
			payload := payloadFor(t, test.family)
			test.mutate(&payload)
			page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), payload[:]...), Programmed: true}
			got, err := Inspect(page)
			if err != test.want || !zeroObservation(got) {
				t.Fatalf("decoder refusal got=%+v err=%v; want %v", got, err, test.want)
			}
		})
	}
}

func TestEraseIntentObservationIsDetached(t *testing.T) {
	payload := payloadFor(t, EraseIntent)
	page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), payload[:]...), Programmed: true}
	got, err := Inspect(page)
	if err != nil || got.Family != EraseIntent || !reflect.DeepEqual(got.EraseIntent, sampleIntent()) {
		t.Fatalf("Inspect=%+v/%v", got, err)
	}
	want := append([]bool(nil), got.EraseIntent.Stale...)
	page.Bytes[32] ^= 0xff
	pageMaskByte := page.Bytes[32]
	if !reflect.DeepEqual(got.EraseIntent.Stale, want) {
		t.Fatalf("page mutation reached result: %v", got.EraseIntent.Stale)
	}
	got.EraseIntent.Stale[0] = false
	if page.Bytes[32] != pageMaskByte {
		t.Fatal("observation mutation reached page bytes")
	}
}

func FuzzInspectMetadataSlot(f *testing.F) {
	f.Add(bytes.Repeat([]byte{0xff}, pageWidth), false)
	mapping, _ := ftlmappingrecordpage.EncodeSlot(sampleMapping())
	f.Add(append([]byte(nil), mapping[:]...), true)
	var intent [pageWidth]byte
	frame, _ := ftleraseintentrecord.Encode(sampleIntent())
	copy(intent[:], frame[:])
	intent[pageWidth-1] = 0
	f.Add(intent[:], true)
	f.Add(bytes.Repeat([]byte{0x4e}, pageWidth), true)
	f.Fuzz(func(t *testing.T, raw []byte, programmed bool) {
		observation, err := Inspect(nandpageprogramcuts.PageState{Bytes: raw, Programmed: programmed})
		if err != nil {
			if !zeroObservation(observation) {
				t.Fatalf("refusal exposed observation %+v: %v", observation, err)
			}
			return
		}
		switch observation.State {
		case ftlmappingrecordpage.Erased, ftlmappingrecordpage.Spent:
			if observation.Family != NoRecord || !zeroRecords(observation) {
				t.Fatalf("noncommitted envelope exposed record: %+v", observation)
			}
		case ftlmappingrecordpage.Committed:
			switch observation.Family {
			case Mapping:
				if observation.Mapping == (ftlmappingrecord.Record{}) || !zeroIntent(observation.EraseIntent) {
					t.Fatalf("invalid mapping result: %+v", observation)
				}
			case EraseIntent:
				if observation.EraseIntent.Sequence == 0 || len(observation.EraseIntent.Stale) == 0 || observation.Mapping != (ftlmappingrecord.Record{}) {
					t.Fatalf("invalid erase-intent result: %+v", observation)
				}
			default:
				t.Fatalf("committed page has no selected family: %+v", observation)
			}
		default:
			t.Fatalf("unknown successful envelope state %d", observation.State)
		}
	})
}

func FuzzEncodeEraseIntentSlot(f *testing.F) {
	for _, text := range []string{
		"46544c450101090008070605040302010300000000000000070605040302010081010000000000000000000000000000f9c9db33",
		"46544c4501018000ffffffffffffffff0000000000000000ffffffffffff1f0001010000000000000000000000000080dfcc494a",
	} {
		frame, err := hex.DecodeString(text)
		if err != nil {
			f.Fatal(err)
		}
		intent, err := ftleraseintentrecord.Decode(frame)
		if err != nil {
			f.Fatal(err)
		}
		f.Add(intent.Sequence, intent.Block, intent.CompletedErases, frame[6], frame[32:48])
	}
	f.Add(uint64(0), int64(-1), uint64(ftleraseintentrecord.MaxCompletedErases+1), byte(0), []byte{})
	f.Fuzz(func(t *testing.T, sequence uint64, block int64, generation uint64, widthByte byte, maskBytes []byte) {
		if len(maskBytes) > ftleraseintentrecord.MaxPageCount {
			t.Skip()
		}
		width := int(widthByte % (ftleraseintentrecord.MaxPageCount + 2))
		intent := ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: block, CompletedErases: generation, Stale: make([]bool, width)}
		for index := range intent.Stale {
			if index < len(maskBytes) {
				intent.Stale[index] = maskBytes[index]&1 != 0
			}
		}
		want, wantErr := ftleraseintentrecord.Encode(intent)
		got, gotErr := EncodeEraseIntentSlot(intent)
		if gotErr != wantErr {
			t.Fatalf("wrapper error=%v, codec error=%v", gotErr, wantErr)
		}
		if wantErr != nil {
			if got != ([pageWidth]byte{}) {
				t.Fatalf("refusal exposed payload %x for %v", got, gotErr)
			}
			return
		}
		if !bytes.Equal(got[:ftleraseintentrecord.FrameSize], want[:]) || got[ftleraseintentrecord.FrameSize] != 0 {
			t.Fatalf("wrapper payload=%x, want frame=%x and terminal zero", got, want)
		}
	})
}

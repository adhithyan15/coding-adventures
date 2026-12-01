package ftlcheckpointauthoritypage

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
	"math"
	"testing"

	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestSuccessorSlotEveryPhysicalCutAndRetry(t *testing.T) {
	value := testSuccessor()
	slot, err := EncodeSuccessorSlot(value)
	if err != nil || slot[52] != 0 {
		t.Fatalf("EncodeSuccessorSlot = %x, %v", slot, err)
	}
	for prefix := 0; prefix < SlotSize; prefix++ {
		outcome, err := nandpageprogramcuts.Apply(SlotSize, erasedPage(), slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
		if err != nil || outcome.Acknowledged {
			t.Fatalf("prefix %d => %#v, %v", prefix, outcome, err)
		}
		got, state, err := InspectVersioned(outcome.State)
		if prefix < SlotSize {
			if err != nil || got != (Binding{}) || state != ftlmappingrecordpage.Spent {
				t.Fatalf("prefix %d => %#v, %v, %v; want zero Spent", prefix, got, state, err)
			}
			if outcome.State.Bytes[52] != 0xff {
				t.Fatalf("prefix %d persisted commit marker early", prefix)
			}
		} else if err != nil || state != ftlmappingrecordpage.Committed || got != bindingFor(value) {
			t.Fatalf("complete prefix => %#v, %v, %v; want %#v committed", got, state, err, bindingFor(value))
		}
		if prefix > 0 && prefix < SlotSize {
			if retry, retryErr := nandpageprogramcuts.Apply(SlotSize, outcome.State, slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}); !errors.Is(retryErr, nandpageprogramcuts.ErrAlreadyProgrammed) || !isZeroOutcome(retry) {
				t.Fatalf("prefix %d retry = %#v, %v", prefix, retry, retryErr)
			}
		}
	}
}

func TestVersionedInspectionEveryV1ProgramPrefix(t *testing.T) {
	record := ftlcheckpointbankauthority.Record{Bank: 0, Generation: 4, MixedSequence: 3, CheckpointLength: 16}
	slot, err := EncodeSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	want := Binding{Authority: record}
	for prefix := 0; prefix < SlotSize; prefix++ {
		outcome, err := nandpageprogramcuts.Apply(SlotSize, erasedPage(), slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
		if err != nil {
			t.Fatalf("prefix %d: %v", prefix, err)
		}
		got, state, err := InspectVersioned(outcome.State)
		if prefix < SlotSize {
			if err != nil || state != ftlmappingrecordpage.Spent || got != (Binding{}) {
				t.Fatalf("v1 prefix %d => %#v, %v, %v", prefix, got, state, err)
			}
		} else if err != nil || state != ftlmappingrecordpage.Committed || got != want {
			t.Fatalf("complete v1 prefix => %#v, %v, %v", got, state, err)
		}
	}
}

func TestSuccessorAcknowledgementCuts(t *testing.T) {
	value := testSuccessor()
	slot, err := EncodeSuccessorSlot(value)
	if err != nil {
		t.Fatal(err)
	}
	for _, test := range []struct {
		cut   nandpageprogramcuts.Cut
		ack   bool
		state ftlmappingrecordpage.SlotState
	}{
		{nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept}, false, ftlmappingrecordpage.Erased},
		{nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}, false, ftlmappingrecordpage.Committed},
		{nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}, true, ftlmappingrecordpage.Committed},
	} {
		outcome, err := nandpageprogramcuts.Apply(SlotSize, erasedPage(), slot[:], test.cut)
		if err != nil || outcome.Acknowledged != test.ack {
			t.Fatalf("cut %#v => %#v, %v", test.cut, outcome, err)
		}
		got, state, err := InspectVersioned(outcome.State)
		if err != nil || state != test.state {
			t.Fatalf("cut %#v InspectVersioned = %#v, %v, %v", test.cut, got, state, err)
		}
		if test.state == ftlmappingrecordpage.Committed && got != bindingFor(value) {
			t.Fatalf("cut %#v binding = %#v", test.cut, got)
		}
		if test.state == ftlmappingrecordpage.Erased && got != (Binding{}) {
			t.Fatalf("before-accept binding = %#v", got)
		}
	}
}

func TestInspectVersionedPreservesV1Binding(t *testing.T) {
	record := ftlcheckpointbankauthority.Record{Bank: 1, Generation: 9, MixedSequence: 7, CheckpointLength: 16}
	slot, err := EncodeSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), slot[:]...), Programmed: true}
	got, state, err := InspectVersioned(page)
	want := Binding{Authority: record}
	if err != nil || state != ftlmappingrecordpage.Committed || got != want {
		t.Fatalf("v1 binding = %#v, %v, %v; want %#v", got, state, err, want)
	}
	legacy, legacyState, legacyErr := Inspect(page)
	if legacyErr != nil || legacyState != state || legacy != record {
		t.Fatalf("legacy Inspect changed: %#v, %v, %v", legacy, legacyState, legacyErr)
	}
}

func TestInspectVersionedEnvelopePrecedesVersionAndPayload(t *testing.T) {
	if got, state, err := InspectVersioned(erasedPage()); got != (Binding{}) || state != ftlmappingrecordpage.Erased || err != nil {
		t.Fatalf("erased envelope = %#v, %v, %v", got, state, err)
	}
	badLength := nandpageprogramcuts.PageState{Bytes: make([]byte, SlotSize)}
	if got, state, err := InspectVersioned(badLength); got != (Binding{}) || state != 0 || !errors.Is(err, nandpageprogramcuts.ErrInvalidPageState) {
		t.Fatalf("length refusal = %#v, %v, %v", got, state, err)
	}
	spent := erasedPage()
	spent.Bytes[0] = 0 // corrupt magic while leaving the marker erased
	spent.Programmed = true
	if got, state, err := InspectVersioned(spent); got != (Binding{}) || state != ftlmappingrecordpage.Spent || err != nil {
		t.Fatalf("spent corrupt payload = %#v, %v, %v", got, state, err)
	}
	badMarker := erasedPage()
	badMarker.Programmed = true
	badMarker.Bytes[52] = 1
	if got, state, err := InspectVersioned(badMarker); got != (Binding{}) || state != 0 || !errors.Is(err, ftlmappingrecordpage.ErrCommitMarker) {
		t.Fatalf("bad marker = %#v, %v, %v", got, state, err)
	}
}

func TestInspectVersionedDispatchesAndPreservesCodecErrors(t *testing.T) {
	slot, err := EncodeSuccessorSlot(testSuccessor())
	if err != nil {
		t.Fatal(err)
	}
	for _, test := range []struct {
		name   string
		mutate func(*nandpageprogramcuts.PageState)
		want   error
	}{
		{"unknown version uses v1 version precedence", func(page *nandpageprogramcuts.PageState) { page.Bytes[4] = 3 }, ftlcheckpointbankauthority.ErrVersion},
		{"wrong magic uses v2 decoder", func(page *nandpageprogramcuts.PageState) { page.Bytes[0] ^= 1 }, ftlcheckpointbankauthority.ErrMagic},
		{"predecessor generation zero", func(page *nandpageprogramcuts.PageState) {
			binary.LittleEndian.PutUint64(page.Bytes[32:40], 0)
			recommit(page.Bytes)
		}, ftlcheckpointbankauthority.ErrPredecessorGeneration},
		{"nonadjacent predecessor", func(page *nandpageprogramcuts.PageState) {
			binary.LittleEndian.PutUint64(page.Bytes[32:40], 3)
			recommit(page.Bytes)
		}, ftlcheckpointbankauthority.ErrGenerationAdjacency},
		{"predecessor erase count ceiling", func(page *nandpageprogramcuts.PageState) {
			binary.LittleEndian.PutUint64(page.Bytes[40:48], math.MaxUint64)
			recommit(page.Bytes)
		}, ftlcheckpointbankauthority.ErrPredecessorEraseCount},
		{"checksum after envelope", func(page *nandpageprogramcuts.PageState) { page.Bytes[40] ^= 1 }, ftlcheckpointbankauthority.ErrChecksum},
	} {
		t.Run(test.name, func(t *testing.T) {
			page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), slot[:]...), Programmed: true}
			test.mutate(&page)
			got, state, err := InspectVersioned(page)
			if got != (Binding{}) || state != 0 || !errors.Is(err, test.want) {
				t.Fatalf("InspectVersioned = %#v, %v, %v; want zero, zero, %v", got, state, err, test.want)
			}
		})
	}
	badV1 := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), slot[:]...), Programmed: true}
	badV1.Bytes[4] = 1
	badV1.Bytes[0] ^= 1
	if got, state, err := InspectVersioned(badV1); got != (Binding{}) || state != 0 || !errors.Is(err, ftlcheckpointbankauthority.ErrMagic) {
		t.Fatalf("v1 malformed committed page precedence = %#v, %v, %v", got, state, err)
	}
}

func TestEncodeSuccessorSlotRefusalIdentity(t *testing.T) {
	bad := testSuccessor()
	bad.PredecessorGeneration = 0
	if slot, err := EncodeSuccessorSlot(bad); !errors.Is(err, ftlcheckpointbankauthority.ErrPredecessorGeneration) || slot != ([SlotSize]byte{}) {
		t.Fatalf("successor codec refusal = %x, %v", slot, err)
	}
}

func TestSuccessorSpentPageDoesNotDecodeControl(t *testing.T) {
	slot, err := EncodeSuccessorSlot(testSuccessor())
	if err != nil {
		t.Fatal(err)
	}
	slot[0] ^= 1 // invalid committed payload, but the marker is not programmed.
	page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), slot[:]...), Programmed: true}
	page.Bytes[52] = 0xff
	got, state, err := InspectVersioned(page)
	if err != nil || got != (Binding{}) || state != ftlmappingrecordpage.Spent {
		t.Fatalf("spent successor payload must not be decoded: %#v, %v, %v", got, state, err)
	}
}

func TestSuccessorVersionRoutingControl(t *testing.T) {
	slot, err := EncodeSuccessorSlot(testSuccessor())
	if err != nil {
		t.Fatal(err)
	}
	page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), slot[:]...), Programmed: true}
	got, state, err := InspectVersioned(page)
	if err != nil || state != ftlmappingrecordpage.Committed || got != bindingFor(testSuccessor()) {
		t.Fatalf("successor authority must decode: %#v, %v, %v", got, state, err)
	}
}

func FuzzInspectVersionedAuthorityPage(f *testing.F) {
	v1, _ := EncodeSlot(ftlcheckpointbankauthority.Record{Bank: 1, Generation: 9, CheckpointLength: 16})
	v2, _ := EncodeSuccessorSlot(testSuccessor())
	f.Add(v1[:], true)
	f.Add(v2[:], true)
	f.Add(erasedPage().Bytes, false)
	f.Add([]byte{1, 2, 3}, true)
	f.Fuzz(func(t *testing.T, bytes []byte, programmed bool) {
		got, state, err := InspectVersioned(nandpageprogramcuts.PageState{Bytes: bytes, Programmed: programmed})
		if err != nil {
			if got != (Binding{}) || state != 0 {
				t.Fatal("refusal returned nonzero binding")
			}
			return
		}
		if state != ftlmappingrecordpage.Committed {
			if got != (Binding{}) {
				t.Fatal("noncommitted state returned nonzero binding")
			}
			return
		}
		var encoded [SlotSize]byte
		if got.PredecessorGeneration == 0 {
			encoded, err = EncodeSlot(got.Authority)
		} else {
			encoded, err = EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{
				Authority: got.Authority, PredecessorGeneration: got.PredecessorGeneration,
				PredecessorLeadErases: got.PredecessorLeadErases,
			})
		}
		if err != nil || string(encoded[:]) != string(bytes[:SlotSize]) {
			t.Fatalf("committed binding did not round-trip: %v", err)
		}
	})
}

func testSuccessor() ftlcheckpointbankauthority.Successor {
	return ftlcheckpointbankauthority.Successor{
		Authority:             ftlcheckpointbankauthority.Record{Bank: 1, Generation: 2, MixedSequence: 8, CheckpointLength: 16, CheckpointChecksum: 0x10203040},
		PredecessorGeneration: 1, PredecessorLeadErases: 0,
	}
}

func bindingFor(value ftlcheckpointbankauthority.Successor) Binding {
	return Binding{Authority: value.Authority, PredecessorGeneration: value.PredecessorGeneration, PredecessorLeadErases: value.PredecessorLeadErases}
}

func recommit(frame []byte) {
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], crc32.MakeTable(crc32.Castagnoli)))
}

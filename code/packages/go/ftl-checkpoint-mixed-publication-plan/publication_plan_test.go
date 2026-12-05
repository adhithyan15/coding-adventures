package ftlcheckpointmixedpublicationplan

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointmixedbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-mixed-bank-reader"
	ftlcheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatamixedcheckpoint "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-mixed-checkpoint"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

type goldenDocument struct {
	Version int `json:"version"`
	Frames  []struct {
		Name     string `json:"name"`
		FrameHex string `json:"frame_hex"`
	} `json:"frames"`
}

func TestComposeSuccessorPlansBothCheckpointVersionsInBothBanks(t *testing.T) {
	frames := checkpointFrames(t)
	area := testArea(t, 32)
	for _, name := range []string{"legacy-empty", "legacy-one-owner-max-sequence", "lead-empty-owners-bank-a", "lead-maximum-64-owner-frame"} {
		frame := frames[name]
		checkpoint, err := ftlmetadatamixedcheckpoint.Decode(frame)
		if err != nil {
			t.Fatalf("fixture %s decode: %v", name, err)
		}
		for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
			predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: 8, LeadErases: 17}
			plan, err := ComposeSuccessor(area, bank, 9, frame, 2, predecessor)
			if err != nil {
				t.Fatalf("%s bank %d ComposeSuccessor: %v", name, bank, err)
			}
			wantPlan, err := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, bank, 9, frame, checkpoint.MixedSequence, 2, predecessor)
			if err != nil || !reflect.DeepEqual(plan, wantPlan) {
				t.Fatalf("%s bank %d framed-plan parity: %v", name, bank, err)
			}
			if checkpoint.Version == ftlmetadatamixedcheckpoint.Legacy {
				legacyPlan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(area, bank, 9, checkpoint.Legacy, 2, predecessor)
				if err != nil || !reflect.DeepEqual(plan, legacyPlan) {
					t.Fatalf("%s bank %d legacy parity: %v", name, bank, err)
				}
			}
			binding := inspectAuthority(t, plan)
			if binding.Authority.Bank != uint8(bank) || binding.Authority.Generation != 9 || binding.Authority.MixedSequence != checkpoint.MixedSequence || binding.Authority.CheckpointLength != uint32(len(frame)) || binding.Authority.CheckpointChecksum != binary.LittleEndian.Uint32(frame[len(frame)-4:]) || binding.PredecessorGeneration != predecessor.Generation || binding.PredecessorLeadErases != predecessor.LeadErases {
				t.Fatalf("%s bank %d authority binding mismatch: %#v", name, bank, binding)
			}
			before := clonePlan(plan)
			frame[0] ^= 0xff
			if !reflect.DeepEqual(plan, before) {
				t.Fatalf("%s bank %d plan aliases caller frame", name, bank)
			}
			frame[0] ^= 0xff
		}
	}
}

func TestComposeSuccessorProgramCutsAndReadback(t *testing.T) {
	frames := checkpointFrames(t)
	area := testArea(t, 16)
	for _, name := range []string{"legacy-empty", "lead-empty-owners-bank-a"} {
		for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
			frame := frames[name]
			predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: 8, LeadErases: 4}
			plan, err := ComposeSuccessor(area, bank, 9, frame, 0, predecessor)
			if err != nil {
				t.Fatal(err)
			}
			media := completeFragments(t, plan)
			authorityWrite := plan.Writes[len(plan.Writes)-1]
			for _, cut := range []nandpageprogramcuts.Cut{
				{Kind: nandpageprogramcuts.BeforeAccept},
				{Kind: nandpageprogramcuts.AfterMedia},
				{Kind: nandpageprogramcuts.Complete},
			} {
				outcome, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), authorityWrite.Payload[:], cut)
				if err != nil {
					t.Fatalf("%s bank %d cut %#v: %v", name, bank, cut, err)
				}
				media[authorityWrite.Slot] = outcome.State
				got, found, readErr := readMedia(area, bank, media)
				if cut.Kind == nandpageprogramcuts.BeforeAccept {
					if !reflect.DeepEqual(got, ftlcheckpointmixedbankreader.Candidate{}) || found || readErr != nil {
						t.Fatalf("%s bank %d pre-authority read=%#v/%v/%v", name, bank, got, found, readErr)
					}
					continue
				}
				if readErr != nil || !found {
					t.Fatalf("%s bank %d durable cut read=%#v/%v/%v", name, bank, got, found, readErr)
				}
				decoded, err := ftlmetadatamixedcheckpoint.Decode(frame)
				if err != nil || !reflect.DeepEqual(got.Checkpoint, decoded) || got.Authority.MixedSequence != decoded.MixedSequence {
					t.Fatalf("%s bank %d published candidate=%#v decode=%#v err=%v", name, bank, got, decoded, err)
				}
			}
		}
	}
}

func TestComposeSuccessorAuthorityEveryTerminalPrefixRemainsUnpublished(t *testing.T) {
	frames := checkpointFrames(t)
	for _, name := range []string{"legacy-empty", "lead-empty-owners-bank-a"} {
		frame := frames[name]
		area := testArea(t, 16)
		plan, err := ComposeSuccessor(area, ftlcheckpointlayout.BankA, 2, frame, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1})
		if err != nil {
			t.Fatal(err)
		}
		media := completeFragments(t, plan)
		write := plan.Writes[len(plan.Writes)-1]
		for prefix := 0; prefix < ftlcheckpointauthoritypage.SlotSize; prefix++ {
			outcome, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), write.Payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
			if err != nil || outcome.Acknowledged {
				t.Fatalf("%s authority prefix %d: %+v/%v", name, prefix, outcome, err)
			}
			media[write.Slot] = outcome.State
			got, found, readErr := readMedia(area, ftlcheckpointlayout.BankA, media)
			if !reflect.DeepEqual(got, ftlcheckpointmixedbankreader.Candidate{}) || found || readErr != nil {
				t.Fatalf("%s authority prefix %d visible: %#v/%v/%v", name, prefix, got, found, readErr)
			}
		}
	}
}

func TestComposeSuccessorCodecRefusalPrecedesLayoutAndAuthority(t *testing.T) {
	frames := checkpointFrames(t)
	badV2 := append([]byte(nil), frames["lead-empty-owners-bank-a"]...)
	badV2[len(badV2)-1] ^= 1
	badVersion := append([]byte(nil), frames["legacy-empty"]...)
	badVersion[4] = 3
	for _, test := range []struct {
		name  string
		frame []byte
		want  error
	}{
		{"checksum", badV2, ftlcheckpointrecord.ErrChecksum},
		{"unsupported version", badVersion, ftlcheckpointrecord.ErrVersion},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := ComposeSuccessor(ftlcheckpointlayout.Layout{}, ftlcheckpointlayout.Bank(7), 0, test.frame, -1, ftlcheckpointbankpublicationplan.Predecessor{})
			if !reflect.DeepEqual(got, ftlcheckpointbankpublicationplan.Plan{}) || err != test.want {
				t.Fatalf("codec refusal precedes lower planning: ComposeSuccessor=%#v/%v, want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestComposeSuccessorForwardsLayoutAndAuthorityRefusals(t *testing.T) {
	frame := checkpointFrames(t)["legacy-empty"]
	for _, test := range []struct {
		name        string
		area        ftlcheckpointlayout.Layout
		bank        ftlcheckpointlayout.Bank
		generation  uint64
		predecessor ftlcheckpointbankpublicationplan.Predecessor
		want        error
	}{
		{"invalid bank", testArea(t, 16), ftlcheckpointlayout.Bank(2), 9, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8}, ftlcheckpointlayout.ErrInvalidBank},
		{"generation after reservation", testArea(t, 16), ftlcheckpointlayout.BankA, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1}, ftlcheckpointbankauthority.ErrGeneration},
		{"predecessor adjacency", testArea(t, 16), ftlcheckpointlayout.BankA, 9, ftlcheckpointbankpublicationplan.Predecessor{Generation: 7}, ftlcheckpointbankauthority.ErrGenerationAdjacency},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := ComposeSuccessor(test.area, test.bank, test.generation, frame, 0, test.predecessor)
			if !reflect.DeepEqual(got, ftlcheckpointbankpublicationplan.Plan{}) || err != test.want {
				t.Fatalf("ComposeSuccessor=%#v/%v want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestCleanMixedSequenceControl(t *testing.T) {
	frame := checkpointFrames(t)["lead-empty-owners-bank-a"]
	checkpoint, err := ftlmetadatamixedcheckpoint.Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ComposeSuccessor(testArea(t, 16), ftlcheckpointlayout.BankA, 2, frame, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1})
	if err != nil {
		t.Fatal(err)
	}
	binding := inspectAuthority(t, plan)
	if binding.Authority.MixedSequence != checkpoint.MixedSequence {
		t.Fatalf("successor authority sequence must match decoded frame: got=%d want=%d", binding.Authority.MixedSequence, checkpoint.MixedSequence)
	}
}

func FuzzComposeSuccessor(f *testing.F) {
	for _, frame := range checkpointFrames(f) {
		f.Add(frame, byte(0), byte(2), int8(0), byte(1))
	}
	f.Add([]byte("FTLC\x02"), byte(2), byte(0), int8(-1), byte(0))
	f.Fuzz(func(t *testing.T, frame []byte, bankByte, generationByte byte, suffix int8, predecessorErase byte) {
		bank := ftlcheckpointlayout.Bank(bankByte % 3)
		generation := uint64(generationByte) + 1
		predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: generation - 1, LeadErases: uint64(predecessorErase)}
		area := testArea(t, 32)
		decoded, decodeErr := ftlmetadatamixedcheckpoint.Decode(frame)
		got, err := ComposeSuccessor(area, bank, generation, frame, int64(suffix), predecessor)
		if decodeErr != nil {
			if err != decodeErr || !reflect.DeepEqual(got, ftlcheckpointbankpublicationplan.Plan{}) {
				t.Fatalf("codec-first refusal: plan=%#v err=%v want %v", got, err, decodeErr)
			}
			return
		}
		want, lowerErr := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, bank, generation, frame, decoded.MixedSequence, int64(suffix), predecessor)
		if err != lowerErr || !reflect.DeepEqual(got, want) {
			t.Fatalf("framed delegation differs: got=%#v/%v want=%#v/%v", got, err, want, lowerErr)
		}
	})
}

func checkpointFrames(t testing.TB) map[string][]byte {
	t.Helper()
	contents, err := os.ReadFile("testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var document goldenDocument
	if err := json.Unmarshal(contents, &document); err != nil {
		t.Fatal(err)
	}
	if document.Version != 1 {
		t.Fatalf("fixture version=%d", document.Version)
	}
	frames := make(map[string][]byte, len(document.Frames))
	for _, item := range document.Frames {
		frame, err := hex.DecodeString(item.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		frames[item.Name] = frame
	}
	return frames
}

func testArea(t testing.TB, pagesPerBlock int64) ftlcheckpointlayout.Layout {
	t.Helper()
	metadata, err := ftlmetadatalayout.New(4, pagesPerBlock, []int64{0, 1})
	if err != nil {
		t.Fatal(err)
	}
	area, err := ftlcheckpointlayout.New(metadata, []int64{0}, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	return area
}

func inspectAuthority(t testing.TB, plan ftlcheckpointbankpublicationplan.Plan) ftlcheckpointauthoritypage.Binding {
	t.Helper()
	last := plan.Writes[len(plan.Writes)-1]
	page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), last.Payload[:]...), Programmed: true}
	binding, _, err := ftlcheckpointauthoritypage.InspectVersioned(page)
	if err != nil {
		t.Fatal(err)
	}
	return binding
}

func completeFragments(t testing.TB, plan ftlcheckpointbankpublicationplan.Plan) map[ftlcheckpointlayout.Slot]nandpageprogramcuts.PageState {
	t.Helper()
	media := make(map[ftlcheckpointlayout.Slot]nandpageprogramcuts.PageState, len(plan.Writes))
	for _, write := range plan.Writes[:len(plan.Writes)-1] {
		outcome, err := nandpageprogramcuts.Apply(ftlcheckpointfragments.SlotSize, erasedPage(), write.Payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil || !outcome.Acknowledged {
			t.Fatalf("fragment %v: %+v/%v", write.Slot, outcome, err)
		}
		media[write.Slot] = outcome.State
	}
	return media
}

func readMedia(area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, media map[ftlcheckpointlayout.Slot]nandpageprogramcuts.PageState) (ftlcheckpointmixedbankreader.Candidate, bool, error) {
	return ftlcheckpointmixedbankreader.Read(area, bank, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		page, ok := media[slot]
		if !ok {
			return nandpageprogramcuts.PageState{}, errors.New("reader touched a page without a planned write")
		}
		return nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}, nil
	})
}

func erasedPage() nandpageprogramcuts.PageState {
	bytes := bytes.Repeat([]byte{0xff}, ftlcheckpointfragments.SlotSize)
	return nandpageprogramcuts.PageState{Bytes: bytes}
}

func clonePlan(plan ftlcheckpointbankpublicationplan.Plan) ftlcheckpointbankpublicationplan.Plan {
	copyPlan := ftlcheckpointbankpublicationplan.Plan{
		Writes: append([]ftlcheckpointbankpublicationplan.Write(nil), plan.Writes...),
		Suffix: append([]ftlcheckpointlayout.Slot(nil), plan.Suffix...),
	}
	return copyPlan
}

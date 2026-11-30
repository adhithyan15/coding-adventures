package ftlcheckpointsuffixrecordslot

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"hash/crc32"
	"reflect"
	"testing"

	ftlleadintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-record"
	ftlleadintentslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-slot"
	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const (
	goldenFTLM = "46544c4d0101000001000000000000000000000000000000000000000000000000000000000000000000000000000000ea9f4434"
	goldenFTLE = "46544c450101090008070605040302010300000000000000070605040302010081010000000000000000000000000000f9c9db33"
	goldenFTLR = "46544c5201017f80ffffffffffffffffffffffffffffffffffffffffffff1f00010000000000000000000000000000800024147c"
)

const pageSize = frameSize + 1

func decodeGolden(t testing.TB, value string) [frameSize]byte {
	t.Helper()
	decoded, err := hex.DecodeString(value)
	if err != nil || len(decoded) != frameSize {
		t.Fatalf("invalid golden frame length=%d err=%v", len(decoded), err)
	}
	var frame [frameSize]byte
	copy(frame[:], decoded)
	return frame
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, pageSize)}
}

func committedPage(frame [frameSize]byte) nandpageprogramcuts.PageState {
	page := erasedPage()
	copy(page.Bytes[:frameSize], frame[:])
	page.Bytes[frameSize] = 0
	page.Programmed = true
	return page
}

func spentPage(frame [frameSize]byte) nandpageprogramcuts.PageState {
	page := committedPage(frame)
	page.Bytes[frameSize] = 0xff
	return page
}

func zeroObservation(observation Observation) bool {
	return reflect.DeepEqual(observation, Observation{})
}

func TestInspectPinnedFamiliesAndLegacyParity(t *testing.T) {
	ftlm := decodeGolden(t, goldenFTLM)
	ftle := decodeGolden(t, goldenFTLE)
	ftlr := decodeGolden(t, goldenFTLR)

	mappingRecord, err := ftlmappingrecord.Decode(ftlm[:])
	if err != nil {
		t.Fatal(err)
	}
	mappingProgram, err := ftlmappingrecordpage.Program(erasedPage(), mappingRecord, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || !mappingProgram.Acknowledged {
		t.Fatalf("program FTLM: ack=%t err=%v", mappingProgram.Acknowledged, err)
	}
	intentRecord, err := ftleraseintentrecord.Decode(ftle[:])
	if err != nil {
		t.Fatal(err)
	}
	intentSlot, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(intentRecord)
	if err != nil {
		t.Fatal(err)
	}
	intentProgram, err := nandpageprogramcuts.Apply(pageSize, erasedPage(), intentSlot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || !intentProgram.Acknowledged {
		t.Fatalf("program FTLE: ack=%t err=%v", intentProgram.Acknowledged, err)
	}
	leadRecord, err := ftlleadintent.Decode(ftlr[:])
	if err != nil {
		t.Fatal(err)
	}
	leadProgram, err := ftlleadintentslot.Program(erasedPage(), leadRecord, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || !leadProgram.Acknowledged {
		t.Fatalf("program FTLR: ack=%t err=%v", leadProgram.Acknowledged, err)
	}

	cases := []struct {
		name    string
		page    nandpageprogramcuts.PageState
		family  Family
		mapping ftlmappingrecord.Record
		intent  ftleraseroleevidence.RetainedIntent
		lead    ftlleadintent.Record
		frame   [frameSize]byte
	}{
		{"FTLM", mappingProgram.State, Mapping, mappingRecord, ftleraseroleevidence.RetainedIntent{}, ftlleadintent.Record{}, ftlm},
		{"FTLE", intentProgram.State, DataEraseIntent, ftlmappingrecord.Record{}, intentRecord, ftlleadintent.Record{}, ftle},
		{"FTLR", leadProgram.State, LeadEraseIntent, ftlmappingrecord.Record{}, ftleraseroleevidence.RetainedIntent{}, leadRecord, ftlr},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			if !bytes.Equal(test.page.Bytes[:frameSize], test.frame[:]) || test.page.Bytes[frameSize] != 0 {
				t.Fatalf("lower program bytes do not match pinned %s frame: %x", test.name, test.page.Bytes)
			}
			got, err := Inspect(test.page)
			if err != nil || got.State != ftlmappingrecordpage.Committed || got.Family != test.family || got.Frame != test.frame ||
				got.Mapping != test.mapping || !sameIntent(got.EraseIntent, test.intent) || !sameLead(got.LeadIntent, test.lead) {
				t.Fatalf("Inspect %s = %#v,%v", test.name, got, err)
			}
			if !zeroUnselected(test.name, got) {
				t.Fatalf("Inspect %s populated another family: %#v", test.name, got)
			}
			if test.name != "FTLR" {
				legacy, legacyErr := ftlmetadatarecordslot.Inspect(test.page)
				if legacyErr != nil || legacy.State != got.State || legacy.Family != legacyFamily(test.family) || legacy.Mapping != got.Mapping || !sameIntent(legacy.EraseIntent, got.EraseIntent) {
					t.Fatalf("legacy parity %s = %#v,%v, new=%#v", test.name, legacy, legacyErr, got)
				}
			} else if _, legacyErr := ftlmetadatarecordslot.Inspect(test.page); legacyErr != ftlmetadatarecordslot.ErrUnknownFamily {
				t.Fatalf("legacy FTLR refusal=%v, want exact ErrUnknownFamily", legacyErr)
			}
		})
	}
}

func TestInspectErasedSpentAndBothProgrammedFlags(t *testing.T) {
	frame := decodeGolden(t, goldenFTLR)
	cases := []struct {
		name string
		page nandpageprogramcuts.PageState
		want ftlmappingrecordpage.SlotState
	}{
		{"erased", erasedPage(), ftlmappingrecordpage.Erased},
		{"spent FTLR", spentPage(frame), ftlmappingrecordpage.Spent},
		{"programmed all erased", nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, pageSize), Programmed: true}, ftlmappingrecordpage.Spent},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := Inspect(test.page)
			if err != nil || got.State != test.want || got.Family != NoRecord || got.Frame != ([frameSize]byte{}) || !zeroRecordFields(got) {
				t.Fatalf("Inspect = %#v,%v, want state %v with no record", got, err, test.want)
			}
		})
	}
	if got, err := Inspect(nandpageprogramcuts.PageState{Bytes: append(append([]byte(nil), committedPage(frame).Bytes...), 0xff)}); err != nandpageprogramcuts.ErrInvalidPageState || !zeroObservation(got) {
		t.Fatalf("wrong width = %#v,%v, want zero and exact invalid state", got, err)
	}
	partial := committedPage(frame)
	partial.Programmed = false
	if got, err := Inspect(partial); err != nandpageprogramcuts.ErrInvalidPageState || !zeroObservation(got) {
		t.Fatalf("unprogrammed nonerased page = %#v,%v", got, err)
	}
}

func TestInspectEveryTerminalByteAndUnknownFamily(t *testing.T) {
	frame := decodeGolden(t, goldenFTLR)
	for terminal := 0; terminal < 256; terminal++ {
		page := committedPage(frame)
		page.Bytes[frameSize] = byte(terminal)
		got, err := Inspect(page)
		switch byte(terminal) {
		case 0:
			if err != nil || got.Family != LeadEraseIntent || got.Frame != frame {
				t.Fatalf("terminal 00 = %#v,%v", got, err)
			}
		case 0xff:
			if err != nil || got.State != ftlmappingrecordpage.Spent || got.Family != NoRecord || got.Frame != ([frameSize]byte{}) {
				t.Fatalf("terminal ff = %#v,%v", got, err)
			}
		default:
			if err != ftlmappingrecordpage.ErrCommitMarker || !zeroObservation(got) {
				t.Fatalf("terminal %02x = %#v,%v, want exact marker error", terminal, got, err)
			}
		}
	}
	unknown := committedPage(frame)
	copy(unknown.Bytes[:4], "FTLX")
	if got, err := Inspect(unknown); err != ftlmetadatarecordslot.ErrUnknownFamily || !zeroObservation(got) {
		t.Fatalf("committed unknown prefix = %#v,%v, want exact legacy refusal", got, err)
	}
}

func TestInspectFTLRCodecAndEnvelopeRefusalIdentity(t *testing.T) {
	valid := decodeGolden(t, goldenFTLR)
	badVersion := valid
	badVersion[4] = 2
	binaryReseal(badVersion[:])
	page := committedPage(badVersion)
	if got, err := Inspect(page); err != ftlleadintent.ErrVersion || !zeroObservation(got) {
		t.Fatalf("FTLR version refusal = %#v,%v, want exact codec error", got, err)
	}

	badMagic := valid
	copy(badMagic[:4], "FTLX")
	page = committedPage(badMagic)
	if got, err := Inspect(page); err != ftlmetadatarecordslot.ErrUnknownFamily || !zeroObservation(got) {
		t.Fatalf("non-FTLR committed unknown = %#v,%v", got, err)
	}

	marker := committedPage(valid)
	marker.Bytes[frameSize] = 0x7f
	if got, err := Inspect(marker); err != ftlmappingrecordpage.ErrCommitMarker || !zeroObservation(got) {
		t.Fatalf("invalid terminal marker = %#v,%v", got, err)
	}

	if got, err := Inspect(nandpageprogramcuts.PageState{}); err != nandpageprogramcuts.ErrInvalidPageState || !zeroObservation(got) {
		t.Fatalf("zero page = %#v,%v", got, err)
	}
}

func TestInspectFTLRExactFrameControl(t *testing.T) {
	frame := decodeGolden(t, goldenFTLR)
	page := committedPage(frame)
	got, err := Inspect(page)
	if err != nil || got.Frame != frame {
		t.Fatalf("FTLR frame ownership bytes: got=%x want=%x err=%v", got.Frame, frame, err)
	}
}

func TestInspectSpentFTLRControl(t *testing.T) {
	page := spentPage(decodeGolden(t, goldenFTLR))
	got, err := Inspect(page)
	if err != nil || got.State != ftlmappingrecordpage.Spent || got.Family != NoRecord || got.Frame != ([frameSize]byte{}) {
		t.Fatalf("spent FTLR must not dispatch to a codec: got=%#v err=%v", got, err)
	}
}

func TestInspectRetainsDetachedFramesAndRoleMasks(t *testing.T) {
	for _, golden := range []string{goldenFTLE, goldenFTLR} {
		frame := decodeGolden(t, golden)
		page := committedPage(frame)
		input := append([]byte(nil), page.Bytes...)
		got, err := Inspect(page)
		if err != nil {
			t.Fatal(err)
		}
		if golden == goldenFTLE {
			got.EraseIntent.Stale[0] = !got.EraseIntent.Stale[0]
		} else {
			got.LeadIntent.Stale[0] = !got.LeadIntent.Stale[0]
		}
		page.Bytes[0] ^= 0xff
		if got.Frame != frame || !bytes.Equal(input, committedPage(frame).Bytes) {
			t.Fatalf("returned frame or input image ownership changed: frame=%x", got.Frame)
		}
		page = committedPage(frame)
		again, err := Inspect(page)
		if err != nil || again.Frame != frame {
			t.Fatalf("reused raw page = %#v,%v", again, err)
		}
		if golden == goldenFTLE && sameIntent(got.EraseIntent, again.EraseIntent) {
			t.Fatal("mutating FTLE returned role mask changed subsequent decode")
		}
		if golden == goldenFTLR && sameLead(got.LeadIntent, again.LeadIntent) {
			t.Fatal("mutating FTLR returned role mask changed subsequent decode")
		}
	}
}

func TestInspectBoundedIndependentEnvelopeAndDispatchModel(t *testing.T) {
	frames := [][frameSize]byte{decodeGolden(t, goldenFTLM), decodeGolden(t, goldenFTLE), decodeGolden(t, goldenFTLR)}
	checked := 0
	for family, frame := range frames {
		for terminal := 0; terminal < 256; terminal++ {
			page := committedPage(frame)
			page.Bytes[frameSize] = byte(terminal)
			for _, programmed := range []bool{false, true} {
				page.Programmed = programmed
				want, wantErr := modelInspect(page)
				got, err := Inspect(page)
				if !reflect.DeepEqual(got, want) || !sameError(err, wantErr) {
					t.Fatalf("family=%d terminal=%02x programmed=%t got=%#v,%v want=%#v,%v", family, terminal, programmed, got, err, want, wantErr)
				}
				checked++
			}
		}
	}
	if checked != 3*256*2 {
		t.Fatalf("checked %d envelope decisions", checked)
	}
}

func FuzzInspectCommittedSuffixSlot(f *testing.F) {
	for _, golden := range []string{goldenFTLM, goldenFTLE, goldenFTLR} {
		frame, _ := hex.DecodeString(golden)
		page := append(frame, 0)
		f.Add(page, true)
		page[frameSize] = 0xff
		f.Add(page, true)
		page[frameSize] = 0
		f.Add(page, false)
	}
	f.Add(bytes.Repeat([]byte{0xff}, pageSize), false)
	f.Add([]byte("FTLX"+string(bytes.Repeat([]byte{0}, pageSize-4))), true)
	f.Fuzz(func(t *testing.T, raw []byte, programmed bool) {
		if len(raw) > 128 {
			return
		}
		page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), raw...), Programmed: programmed}
		want, wantErr := modelInspect(page)
		got, err := Inspect(page)
		if !reflect.DeepEqual(got, want) || !sameError(err, wantErr) {
			t.Fatalf("page=%x programmed=%t got=%#v,%v want=%#v,%v", raw, programmed, got, err, want, wantErr)
		}
	})
}

func modelInspect(page nandpageprogramcuts.PageState) (Observation, error) {
	if len(page.Bytes) != pageSize || (!page.Programmed && !allErased(page.Bytes)) {
		return Observation{}, nandpageprogramcuts.ErrInvalidPageState
	}
	if !page.Programmed {
		return Observation{State: ftlmappingrecordpage.Erased}, nil
	}
	if page.Bytes[frameSize] == 0xff {
		return Observation{State: ftlmappingrecordpage.Spent}, nil
	}
	if page.Bytes[frameSize] != 0 {
		return Observation{}, ftlmappingrecordpage.ErrCommitMarker
	}
	var frame [frameSize]byte
	copy(frame[:], page.Bytes[:frameSize])
	switch string(frame[:4]) {
	case "FTLM":
		record, err := ftlmappingrecord.Decode(frame[:])
		if err != nil {
			return Observation{}, err
		}
		return Observation{State: ftlmappingrecordpage.Committed, Family: Mapping, Frame: frame, Mapping: record}, nil
	case "FTLE":
		record, err := ftleraseintentrecord.Decode(frame[:])
		if err != nil {
			return Observation{}, err
		}
		return Observation{State: ftlmappingrecordpage.Committed, Family: DataEraseIntent, Frame: frame, EraseIntent: record}, nil
	case "FTLR":
		record, err := ftlleadintent.Decode(frame[:])
		if err != nil {
			return Observation{}, err
		}
		return Observation{State: ftlmappingrecordpage.Committed, Family: LeadEraseIntent, Frame: frame, LeadIntent: record}, nil
	default:
		return Observation{}, ftlmetadatarecordslot.ErrUnknownFamily
	}
}

func allErased(raw []byte) bool {
	for _, value := range raw {
		if value != 0xff {
			return false
		}
	}
	return true
}

func binaryReseal(frame []byte) {
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], crc32.MakeTable(crc32.Castagnoli)))
}

func sameError(got, want error) bool {
	return got == want
}

func sameIntent(left, right ftleraseroleevidence.RetainedIntent) bool {
	return left.Sequence == right.Sequence && left.Block == right.Block && left.CompletedErases == right.CompletedErases && reflect.DeepEqual(left.Stale, right.Stale)
}

func sameLead(left, right ftlleadintent.Record) bool {
	return left.Bank == right.Bank && left.Block == right.Block && left.Sequence == right.Sequence &&
		left.SuccessorGeneration == right.SuccessorGeneration && left.PriorCompletedErases == right.PriorCompletedErases && reflect.DeepEqual(left.Stale, right.Stale)
}

func zeroRecordFields(value Observation) bool {
	return value.Mapping == (ftlmappingrecord.Record{}) && zeroIntent(value.EraseIntent) && zeroLead(value.LeadIntent)
}

func zeroIntent(value ftleraseroleevidence.RetainedIntent) bool {
	return value.Sequence == 0 && value.Block == 0 && value.CompletedErases == 0 && value.Stale == nil
}

func zeroLead(value ftlleadintent.Record) bool {
	return value.Bank == 0 && value.Block == 0 && value.Sequence == 0 && value.SuccessorGeneration == 0 && value.PriorCompletedErases == 0 && value.Stale == nil
}

func zeroUnselected(name string, value Observation) bool {
	switch name {
	case "FTLM":
		return zeroIntent(value.EraseIntent) && zeroLead(value.LeadIntent)
	case "FTLE":
		return value.Mapping == (ftlmappingrecord.Record{}) && zeroLead(value.LeadIntent)
	case "FTLR":
		return value.Mapping == (ftlmappingrecord.Record{}) && zeroIntent(value.EraseIntent)
	default:
		return false
	}
}

func legacyFamily(family Family) ftlmetadatarecordslot.Family {
	if family == Mapping {
		return ftlmetadatarecordslot.Mapping
	}
	if family == DataEraseIntent {
		return ftlmetadatarecordslot.EraseIntent
	}
	return ftlmetadatarecordslot.NoRecord
}

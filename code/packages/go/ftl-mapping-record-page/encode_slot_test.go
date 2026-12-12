package ftlmappingrecordpage

import (
	"bytes"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestEncodeSlotMatchesPortableFrames(t *testing.T) {
	for _, record := range slotExamples() {
		got, err := EncodeSlot(record)
		if err != nil {
			t.Fatalf("EncodeSlot(%+v): %v", record, err)
		}
		frame, err := ftlmappingrecord.Encode(record)
		if err != nil {
			t.Fatalf("reference Encode(%+v): %v", record, err)
		}
		if !bytes.Equal(got[:ftlmappingrecord.FrameSize], frame[:]) {
			t.Fatalf("frame changed for %+v", record)
		}
		if got[ftlmappingrecord.FrameSize] != 0 {
			t.Fatalf("terminal marker=%02x, want 00", got[ftlmappingrecord.FrameSize])
		}
		programmed, err := Program(erasedSlotPage(), record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatalf("Complete program: %v", err)
		}
		if !bytes.Equal(programmed.State.Bytes, got[:]) {
			t.Fatalf("completed page differs from EncodeSlot for %+v", record)
		}
	}
}

func TestEncodeSlotForwardsOrderedErrorsAndZeroesOutput(t *testing.T) {
	valid := slotExamples()[0]
	cases := []struct {
		name   string
		record ftlmappingrecord.Record
		want   error
	}{
		{"kind-before-all", ftlmappingrecord.Record{Kind: 99}, ftlmappingrecord.ErrKind},
		{"sequence-before-addresses", ftlmappingrecord.Record{Kind: valid.Kind, Logical: -1}, ftlmappingrecord.ErrSequence},
		{"logical-before-physical", ftlmappingrecord.Record{Kind: valid.Kind, Sequence: 1, Logical: -1, Physical: -1}, ftlmappingrecord.ErrLogical},
		{"physical", ftlmappingrecord.Record{Kind: valid.Kind, Sequence: 1, Physical: -1}, ftlmappingrecord.ErrPhysical},
		{"erase-count", ftlmappingrecord.Record{Kind: valid.Kind, Sequence: 1, CompletedErases: ftlmappingrecord.MaxCompletedErases + 1}, ftlmappingrecord.ErrEraseCount},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := EncodeSlot(test.record)
			if err != test.want {
				t.Fatalf("error=%v, want identity %v", err, test.want)
			}
			if got != ([pageSize]byte{}) {
				t.Fatalf("refusal returned nonzero slot: %x", got)
			}
		})
	}
}

func TestEncodeSlotResultHasValueOwnership(t *testing.T) {
	record := slotExamples()[0]
	first, err := EncodeSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	want := first
	first[0] ^= 0xff
	second, err := EncodeSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	if second != want {
		t.Fatal("mutating returned array changed later result")
	}
}

func TestEncodeSlotBoundedFieldGrid(t *testing.T) {
	values := []int64{-1, 0, 1, 2, 127, 1<<31 - 1, 1<<53 - 1, 1 << 53, int64(^uint64(0) >> 1)}
	checked := 0
	for _, kind := range []ftlmappingrecord.Kind{0, ftlmappingrecord.Publish, ftlmappingrecord.Lose, 3} {
		for _, sequence := range []uint64{0, 1, 2, ^uint64(0)} {
			for _, logical := range values {
				for _, physical := range values {
					record := ftlmappingrecord.Record{Kind: kind, Sequence: sequence, Logical: logical, Physical: physical}
					got, gotErr := EncodeSlot(record)
					frame, wantErr := ftlmappingrecord.Encode(record)
					if gotErr != wantErr {
						t.Fatalf("error class mismatch for %+v: %v vs %v", record, gotErr, wantErr)
					}
					if wantErr != nil {
						if got != ([pageSize]byte{}) {
							t.Fatalf("nonzero refusal slot for %+v", record)
						}
					} else if !bytes.Equal(got[:ftlmappingrecord.FrameSize], frame[:]) || got[pageSize-1] != 0 {
						t.Fatalf("incorrect canonical slot for %+v", record)
					}
					checked++
				}
			}
		}
	}
	if checked != 1296 {
		t.Fatalf("checked %d records, want 1296", checked)
	}
}

func FuzzEncodeSlot(f *testing.F) {
	for _, record := range slotExamples() {
		f.Add(byte(record.Kind), record.Sequence, record.Logical, record.Physical, record.CompletedErases, record.PriorPublication)
	}
	f.Add(byte(0), uint64(0), int64(-1), int64(-1), ^uint64(0), ^uint64(0))
	f.Fuzz(func(t *testing.T, kind byte, sequence uint64, logical, physical int64, erases, prior uint64) {
		record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Kind(kind), Sequence: sequence, Logical: logical, Physical: physical, CompletedErases: erases, PriorPublication: prior}
		got, gotErr := EncodeSlot(record)
		frame, wantErr := ftlmappingrecord.Encode(record)
		if gotErr != wantErr {
			t.Fatalf("error mismatch: got %v want %v for %+v", gotErr, wantErr, record)
		}
		if wantErr != nil {
			if got != ([pageSize]byte{}) {
				t.Fatalf("refusal returned nonzero slot for %+v", record)
			}
			return
		}
		if !bytes.Equal(got[:ftlmappingrecord.FrameSize], frame[:]) || got[pageSize-1] != 0 {
			t.Fatalf("incorrect encoded slot for %+v", record)
		}
	})
}

func slotExamples() []ftlmappingrecord.Record {
	return []ftlmappingrecord.Record{
		{Kind: ftlmappingrecord.Publish, Sequence: 1},
		{Kind: ftlmappingrecord.Lose, Sequence: 0x0f0e0d0c0b0a0908, Logical: 0x0102030405060708, Physical: 0x5152535455565758, CompletedErases: 0x001f1e1d1c1b1a19, PriorPublication: 0x0001020304050607},
	}
}

func erasedSlotPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, pageSize)}
}

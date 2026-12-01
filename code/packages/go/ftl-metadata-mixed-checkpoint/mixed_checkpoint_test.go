package ftlmetadatamixedcheckpoint

import (
	"encoding/hex"
	"encoding/json"
	"os"
	"reflect"
	"testing"

	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadataleadcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-lead-checkpoint-record"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
)

type goldenFrame struct {
	Name     string `json:"name"`
	FrameHex string `json:"frame_hex"`
}
type goldenDocument struct {
	Version int           `json:"version"`
	Frames  []goldenFrame `json:"frames"`
}

func TestPortableCheckpointProjectionsAndRanks(t *testing.T) {
	for _, fixture := range fixtures(t) {
		t.Run(fixture.Name, func(t *testing.T) {
			frame, err := hex.DecodeString(fixture.FrameHex)
			if err != nil {
				t.Fatal(err)
			}
			want, wantErr := independentDecode(frame)
			got, err := Decode(frame)
			if err != wantErr || !reflect.DeepEqual(got, want) {
				t.Fatalf("Decode=%#v/%v want=%#v/%v", got, err, want, wantErr)
			}
			if err != nil {
				t.Fatal(err)
			}
			wantLength, wantLengthErr := independentDeclaredLength(frame)
			gotLength, lengthErr := DeclaredLength(frame)
			if lengthErr != wantLengthErr || gotLength != wantLength || gotLength != int64(len(frame)) {
				t.Fatalf("DeclaredLength=%d/%v want=%d/%v", gotLength, lengthErr, wantLength, wantLengthErr)
			}

			before := got
			for index := range frame {
				frame[index] ^= 0xff
			}
			if !reflect.DeepEqual(got, before) {
				t.Fatal("decoded projection aliases the input frame")
			}
		})
	}
}

func TestEveryVersionByteUsesExactlyOneLowerCodec(t *testing.T) {
	frames := fixtures(t)
	for _, fixture := range frames {
		original, err := hex.DecodeString(fixture.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		for version := 0; version <= 255; version++ {
			frame := append([]byte(nil), original...)
			frame[4] = byte(version)
			want, wantErr := independentDecode(frame)
			got, err := Decode(frame)
			if err != wantErr || !reflect.DeepEqual(got, want) {
				t.Fatalf("%s version=%d Decode=%#v/%v want=%#v/%v", fixture.Name, version, got, err, want, wantErr)
			}
			wantLength, wantLengthErr := independentDeclaredLength(frame)
			gotLength, lengthErr := DeclaredLength(frame)
			if lengthErr != wantLengthErr || gotLength != wantLength {
				t.Fatalf("%s version=%d DeclaredLength=%d/%v want=%d/%v", fixture.Name, version, gotLength, lengthErr, wantLength, wantLengthErr)
			}
		}
	}
}

func TestEveryShortHeaderUsesSelectedCodec(t *testing.T) {
	for width := 0; width < ftlmetadatacheckpointrecord.HeaderSize; width++ {
		for _, version := range []byte{0, 1, 2, 3, 255} {
			prefix := make([]byte, width)
			copy(prefix, []byte("FTLC\x01\x01\x01\x02"))
			if len(prefix) > 4 {
				prefix[4] = version
			}
			wantLength, wantLengthErr := independentDeclaredLength(prefix)
			gotLength, lengthErr := DeclaredLength(prefix)
			if lengthErr != wantLengthErr || gotLength != wantLength {
				t.Fatalf("short width=%d version=%d DeclaredLength=%d/%v want=%d/%v", width, version, gotLength, lengthErr, wantLength, wantLengthErr)
			}
			want, wantErr := independentDecode(prefix)
			got, err := Decode(prefix)
			if err != wantErr || !reflect.DeepEqual(got, want) {
				t.Fatalf("short width=%d version=%d Decode=%#v/%v want=%#v/%v", width, version, got, err, want, wantErr)
			}
		}
	}
}

func TestSelectedCodecOwnsMagicLengthAndChecksumPrecedence(t *testing.T) {
	for _, fixture := range fixtures(t) {
		frame, err := hex.DecodeString(fixture.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		for name, mutate := range map[string]func([]byte) []byte{
			"magic": func(frame []byte) []byte {
				frame[0] ^= 0xff
				return frame
			},
			"checksum": func(frame []byte) []byte {
				frame[len(frame)-1] ^= 0x80
				return frame
			},
			"truncated": func(frame []byte) []byte {
				return frame[:len(frame)-1]
			},
			"overlong": func(frame []byte) []byte {
				return append(frame, 0)
			},
		} {
			candidate := mutate(append([]byte(nil), frame...))
			want, wantErr := independentDecode(candidate)
			got, err := Decode(candidate)
			if err != wantErr || !reflect.DeepEqual(got, want) {
				t.Fatalf("%s %s Decode=%#v/%v want=%#v/%v", fixture.Name, name, got, err, want, wantErr)
			}
		}
	}
}

func TestDecodeRefusalsReturnZeroProjection(t *testing.T) {
	for _, fixture := range fixtures(t) {
		frame, err := hex.DecodeString(fixture.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		for _, broken := range [][]byte{nil, frame[:4], frame[:len(frame)-1]} {
			got, err := Decode(broken)
			if err == nil {
				t.Fatal("malformed frame admitted")
			}
			if !reflect.DeepEqual(got, Checkpoint{}) {
				t.Fatalf("refusal returned projection %#v: %v", got, err)
			}
		}
	}
}

func FuzzDispatch(f *testing.F) {
	for _, fixture := range fixtures(f) {
		frame, _ := hex.DecodeString(fixture.FrameHex)
		f.Add(frame)
		for _, version := range []byte{0, 1, 2, 3, 255} {
			candidate := append([]byte(nil), frame...)
			candidate[4] = version
			f.Add(candidate)
		}
	}
	f.Add([]byte{})
	f.Add([]byte("FTLC"))
	f.Add([]byte("FTLC\x02"))
	f.Fuzz(func(t *testing.T, frame []byte) {
		if len(frame) > ftlmetadatacheckpointrecord.MaxFrameSize+1 {
			t.Skip()
		}
		wantLength, wantLengthErr := independentDeclaredLength(frame)
		gotLength, lengthErr := DeclaredLength(frame)
		if lengthErr != wantLengthErr || gotLength != wantLength {
			t.Fatalf("DeclaredLength=%d/%v want=%d/%v", gotLength, lengthErr, wantLength, wantLengthErr)
		}
		want, wantErr := independentDecode(frame)
		got, err := Decode(frame)
		if err != wantErr || !reflect.DeepEqual(got, want) {
			t.Fatalf("Decode=%#v/%v want=%#v/%v", got, err, want, wantErr)
		}
	})
}

func independentDeclaredLength(prefix []byte) (int64, error) {
	if len(prefix) > 4 && prefix[4] == 2 {
		return ftlmetadataleadcheckpointrecord.DeclaredLength(prefix)
	}
	return ftlmetadatacheckpointrecord.DeclaredLength(prefix)
}

func independentDecode(frame []byte) (Checkpoint, error) {
	if len(frame) > 4 && frame[4] == 2 {
		record, err := ftlmetadataleadcheckpointrecord.Decode(frame)
		if err != nil {
			return Checkpoint{}, err
		}
		return Checkpoint{Version: LeadIntent, Lead: record, MixedSequence: record.Last.Sequence}, nil
	}
	record, err := ftlmetadatacheckpointrecord.Decode(frame)
	if err != nil {
		return Checkpoint{}, err
	}
	sequence := uint64(0)
	if record.HasLast {
		cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(record.Last)
		if err != nil {
			return Checkpoint{}, err
		}
		sequence, _ = cursor.LastSequence()
	}
	return Checkpoint{Version: Legacy, Legacy: record, MixedSequence: sequence}, nil
}

func fixtures(t testing.TB) []goldenFrame {
	t.Helper()
	data, err := os.ReadFile("testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var document goldenDocument
	if err := json.Unmarshal(data, &document); err != nil {
		t.Fatal(err)
	}
	if document.Version != 1 || len(document.Frames) < 4 {
		t.Fatalf("unexpected fixture document %#v", document)
	}
	return document.Frames
}

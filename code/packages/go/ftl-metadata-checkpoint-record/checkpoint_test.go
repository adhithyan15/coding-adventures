package ftlmetadatacheckpointrecord

import (
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"reflect"
	"strconv"
	"testing"

	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

type goldenDocument struct {
	Version int           `json:"version"`
	Frames  []goldenFrame `json:"frames"`
}

type goldenFrame struct {
	Name          string        `json:"name"`
	LogicalPages  int64         `json:"logical_pages"`
	PhysicalPages int64         `json:"physical_pages"`
	HasLast       bool          `json:"has_last"`
	Last          *goldenLast   `json:"last"`
	Owners        []goldenOwner `json:"owners"`
	FrameHex      string        `json:"frame_hex"`
}

type goldenLast struct {
	Kind                string `json:"kind"`
	SequenceHex         string `json:"sequence_hex"`
	Logical             int64  `json:"logical"`
	Physical            int64  `json:"physical"`
	Block               int64  `json:"block"`
	CompletedErasesHex  string `json:"completed_erases_hex"`
	PriorPublicationHex string `json:"prior_publication_hex"`
	Stale               []bool `json:"stale"`
}

type goldenOwner struct {
	Logical                int64  `json:"logical"`
	Physical               int64  `json:"physical"`
	PublicationSequenceHex string `json:"publication_sequence_hex"`
	CompletedErasesHex     string `json:"completed_erases_hex"`
}

func TestPortableGoldenFixtures(t *testing.T) {
	data, err := os.ReadFile("testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var doc goldenDocument
	if err := json.Unmarshal(data, &doc); err != nil {
		t.Fatal(err)
	}
	if doc.Version != 1 || len(doc.Frames) != 5 {
		t.Fatalf("golden catalog shape: %#v", doc)
	}
	seen := make(map[string]bool)
	for _, golden := range doc.Frames {
		t.Run(golden.Name, func(t *testing.T) {
			if golden.Name == "" || seen[golden.Name] {
				t.Fatalf("empty or duplicate fixture name %q", golden.Name)
			}
			seen[golden.Name] = true
			want, err := golden.record()
			if err != nil {
				t.Fatal(err)
			}
			frame, err := Encode(want)
			if err != nil {
				t.Fatal(err)
			}
			wantBytes, err := hex.DecodeString(golden.FrameHex)
			if err != nil {
				t.Fatal(err)
			}
			if golden.Name == "full-64-owner-frame" && len(wantBytes) != MaxFrameSize {
				t.Fatalf("full owner fixture width = %d, want %d", len(wantBytes), MaxFrameSize)
			}
			if !reflect.DeepEqual(frame, wantBytes) {
				t.Fatalf("canonical frame mismatch\n got %x\nwant %x", frame, wantBytes)
			}
			got, err := Decode(wantBytes)
			if err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(got, want) {
				t.Fatalf("decoded fixture mismatch\n got %#v\nwant %#v", got, want)
			}
			encodedAgain, err := Encode(got)
			if err != nil || !reflect.DeepEqual(encodedAgain, wantBytes) {
				t.Fatalf("re-encoded fixture mismatch: %x %v", encodedAgain, err)
			}
		})
	}
	for _, name := range []string{"empty", "one-owner-max-sequence", "last-loss", "obsolete-intent", "full-64-owner-frame"} {
		if !seen[name] {
			t.Errorf("missing portable golden %q", name)
		}
	}
}

func (golden goldenFrame) record() (Record, error) {
	record := Record{LogicalPages: golden.LogicalPages, PhysicalPages: golden.PhysicalPages, HasLast: golden.HasLast}
	for _, item := range golden.Owners {
		sequence, err := parseFixedHex(item.PublicationSequenceHex)
		if err != nil {
			return Record{}, err
		}
		generation, err := parseFixedHex(item.CompletedErasesHex)
		if err != nil {
			return Record{}, err
		}
		record.Owners = append(record.Owners, ftlmappingreplayowners.Owner{Logical: item.Logical, Physical: item.Physical, PublicationSequence: sequence, CompletedErases: generation})
	}
	if len(record.Owners) == 0 {
		record.Owners = nil
	}
	if !golden.HasLast {
		if golden.Last != nil {
			return Record{}, errors.New("absent last frame has last fields")
		}
		return record, nil
	}
	if golden.Last == nil {
		return Record{}, errors.New("present last frame lacks fields")
	}
	sequence, err := parseFixedHex(golden.Last.SequenceHex)
	if err != nil {
		return Record{}, err
	}
	generation, err := parseFixedHex(golden.Last.CompletedErasesHex)
	if err != nil {
		return Record{}, err
	}
	last := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed}
	switch golden.Last.Kind {
	case "publish", "lose":
		kind := ftlmappingrecord.Publish
		if golden.Last.Kind == "lose" {
			kind = ftlmappingrecord.Lose
		}
		prior, err := parseFixedHex(golden.Last.PriorPublicationHex)
		if err != nil {
			return Record{}, err
		}
		last.Family = ftlmetadatarecordslot.Mapping
		last.Mapping = ftlmappingrecord.Record{Kind: kind, Sequence: sequence, Logical: golden.Last.Logical, Physical: golden.Last.Physical, CompletedErases: generation, PriorPublication: prior}
	case "erase_intent":
		last.Family = ftlmetadatarecordslot.EraseIntent
		last.EraseIntent = ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: golden.Last.Block, CompletedErases: generation, Stale: append([]bool(nil), golden.Last.Stale...)}
	default:
		return Record{}, errors.New("unknown golden last-frame kind")
	}
	record.Last = last
	return record, nil
}

func parseFixedHex(value string) (uint64, error) {
	if len(value) != 16 {
		return 0, errors.New("portable uint64 must have sixteen hexadecimal digits")
	}
	return strconv.ParseUint(value, 16, 64)
}

func TestDeclaredLengthEnumeratesAllFlagsAndOwnerCounts(t *testing.T) {
	for flags := 0; flags < 256; flags++ {
		for ownerCount := 0; ownerCount < 256; ownerCount++ {
			prefix := []byte{'F', 'T', 'L', 'C', 1, byte(flags), 1, 2, byte(ownerCount), 0, 0, 0}
			got, err := DeclaredLength(prefix)
			want, wantErr := independentDeclaredLength(byte(flags), byte(ownerCount))
			if wantErr != nil {
				if !errors.Is(err, wantErr) || got != 0 {
					t.Fatalf("flags=%d owners=%d: DeclaredLength=%d,%v want zero,%v", flags, ownerCount, got, err, wantErr)
				}
			} else if err != nil || got != want {
				t.Fatalf("flags=%d owners=%d: DeclaredLength=%d,%v want %d", flags, ownerCount, got, err, want)
			}
		}
	}
}

func TestDeclaredLengthUsesOnlyHeaderAndMatchesAllGoldens(t *testing.T) {
	data, err := os.ReadFile("testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var doc goldenDocument
	if err := json.Unmarshal(data, &doc); err != nil {
		t.Fatal(err)
	}
	if len(doc.Frames) != 5 {
		t.Fatalf("fixture count %d", len(doc.Frames))
	}
	for _, golden := range doc.Frames {
		frame, err := hex.DecodeString(golden.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		got, err := DeclaredLength(frame)
		if err != nil || got != int64(len(frame)) {
			t.Fatalf("%s declared %d, %v; want %d", golden.Name, got, err, len(frame))
		}
		prefix := append([]byte(nil), frame[:HeaderSize]...)
		for i := HeaderSize; i < len(frame); i++ {
			frame[i] ^= 0xff
		}
		withTail := append(append([]byte(nil), prefix...), frame[HeaderSize:]...)
		gotTail, err := DeclaredLength(withTail)
		if err != nil || gotTail != got {
			t.Fatalf("%s inspected bytes after header: %d, %v; want %d", golden.Name, gotTail, err, got)
		}
	}
}

func TestDeclaredLengthFramingPrecedenceAndBounds(t *testing.T) {
	if length, err := DeclaredLength([]byte("FTLC")); !errors.Is(err, ErrLength) || length != 0 {
		t.Fatalf("short prefix = %d,%v", length, err)
	}
	for _, tc := range []struct {
		name   string
		offset int
		value  byte
		want   error
	}{
		{"magic", 0, 'X', ErrMagic},
		{"version", 4, 2, ErrVersion},
		{"flags", 5, 2, ErrFlags},
		{"reserved", 9, 1, ErrReserved},
	} {
		t.Run(tc.name, func(t *testing.T) {
			prefix := []byte{'F', 'T', 'L', 'C', 1, 0, 1, 2, 0, 0, 0, 0}
			prefix[tc.offset] = tc.value
			prefix = append(prefix, 0xaa, 0xbb, 0xcc)
			if length, err := DeclaredLength(prefix); !errors.Is(err, tc.want) || length != 0 {
				t.Fatalf("DeclaredLength=%d,%v want %v", length, err, tc.want)
			}
		})
	}
	for _, tc := range []struct {
		name          string
		flags, owners byte
		want          int64
		wantErr       error
	}{
		{"largest no-last", 0, 66, 1204, nil},
		{"first too-wide no-last", 0, 67, 0, ErrLength},
		{"largest with-last", 1, 64, MaxFrameSize, nil},
		{"first too-wide with-last", 1, 65, 0, ErrLength},
		{"all owner-count bits", 0, 255, 0, ErrLength},
	} {
		t.Run(tc.name, func(t *testing.T) {
			prefix := []byte{'F', 'T', 'L', 'C', 1, tc.flags, 1, 2, tc.owners, 0, 0, 0}
			got, err := DeclaredLength(prefix)
			if tc.wantErr != nil {
				if !errors.Is(err, tc.wantErr) || got != 0 {
					t.Fatalf("DeclaredLength=%d,%v want zero,%v", got, err, tc.wantErr)
				}
			} else if err != nil || got != tc.want {
				t.Fatalf("DeclaredLength=%d,%v want %d", got, err, tc.want)
			}
		})
	}
	invalidFull := append([]byte("bad"), make([]byte, MaxFrameSize+1)...)
	if _, err := Decode(invalidFull); !errors.Is(err, ErrLength) {
		t.Fatalf("oversized Decode framing precedence: %v", err)
	}
}

func TestDeclaredLengthAccountsForOptionalFrame(t *testing.T) {
	prefix := []byte{'F', 'T', 'L', 'C', 1, 1, 1, 2, 0, 0, 0, 0}
	length, err := DeclaredLength(prefix)
	if err != nil || length != HeaderSize+ftlmappingrecord.FrameSize+ChecksumSize {
		t.Fatalf("optional frame length = %d,%v", length, err)
	}
}

func TestDeclaredLengthRejectsWidthAboveMaximum(t *testing.T) {
	prefix := []byte{'F', 'T', 'L', 'C', 1, 0, 1, 2, 67, 0, 0, 0}
	if length, err := DeclaredLength(prefix); !errors.Is(err, ErrLength) || length != 0 {
		t.Fatalf("oversized declared width = %d,%v", length, err)
	}
}

func independentHeaderLength(prefix []byte) (int64, error) {
	if len(prefix) < 12 {
		return 0, ErrLength
	}
	if string(prefix[:4]) != "FTLC" {
		return 0, ErrMagic
	}
	if prefix[4] != 1 {
		return 0, ErrVersion
	}
	if prefix[5]&^byte(1) != 0 {
		return 0, ErrFlags
	}
	if prefix[9] != 0 || prefix[10] != 0 || prefix[11] != 0 {
		return 0, ErrReserved
	}
	return independentDeclaredLength(prefix[5], prefix[8])
}

func independentDeclaredLength(flags, owners byte) (int64, error) {
	if flags&^byte(1) != 0 {
		return 0, ErrFlags
	}
	length := int64(12+4) + int64(owners)*18
	if flags&1 != 0 {
		length += 52
	}
	if length > 1220 {
		return 0, ErrLength
	}
	return length, nil
}

func TestEmptyCheckpointGoldenAndDetachedDecode(t *testing.T) {
	got, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2})
	if err != nil {
		t.Fatal(err)
	}
	want := make([]byte, 16)
	copy(want, []byte{'F', 'T', 'L', 'C', 1, 0, 1, 2, 0, 0, 0, 0})
	putTestCRC(want)
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("empty frame mismatch: %x != %x", got, want)
	}
	decoded, err := Decode(got)
	if err != nil {
		t.Fatal(err)
	}
	if decoded.LogicalPages != 1 || decoded.PhysicalPages != 2 || decoded.HasLast || len(decoded.Owners) != 0 {
		t.Fatalf("unexpected empty checkpoint: %#v", decoded)
	}
	got[0] = 0
	if decoded.LogicalPages != 1 {
		t.Fatal("decoded scalars changed with source frame")
	}
}

func TestLastMappingAtMaximumSequence(t *testing.T) {
	mapping := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: ^uint64(0), Logical: 0, Physical: 1, CompletedErases: 7}
	observation := committedMapping(mapping)
	owners := []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 1, PublicationSequence: ^uint64(0), CompletedErases: 7}}
	frame, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2, Last: observation, HasLast: true, Owners: owners})
	if err != nil {
		t.Fatal(err)
	}
	if len(frame) != 86 {
		t.Fatalf("size = %d, want 86", len(frame))
	}
	if binary.LittleEndian.Uint64(frame[HeaderSize+8:HeaderSize+16]) != ^uint64(0) {
		t.Fatal("last sequence lost high bits")
	}
	decoded, err := Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	if decoded.Last.Mapping.Sequence != ^uint64(0) || !reflect.DeepEqual(decoded.Owners, owners) {
		t.Fatalf("round trip mismatch: %#v", decoded)
	}
	decoded.Owners[0].Physical = 0
	decoded.Last.Mapping.Physical = 0
	if decoded.Owners[0].Physical != 0 || owners[0].Physical != 1 {
		t.Fatal("owner copy aliases input")
	}
}

func TestLastLossAndObsoleteIntent(t *testing.T) {
	other := ftlmappingreplayowners.Owner{Logical: 1, Physical: 2, PublicationSequence: 1, CompletedErases: 9}
	loss := committedMapping(ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: 2, Logical: 0, Physical: 0, CompletedErases: 4, PriorPublication: 1})
	frame, err := Encode(Record{LogicalPages: 2, PhysicalPages: 3, Last: loss, HasLast: true, Owners: []ftlmappingreplayowners.Owner{other}})
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := Decode(frame)
	if err != nil || decoded.Last.Mapping.Kind != ftlmappingrecord.Lose {
		t.Fatalf("loss round trip: %#v, %v", decoded, err)
	}

	intent := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent,
		EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: 2, Block: 0, CompletedErases: 4, Stale: []bool{true, false}}}
	frame, err = Encode(Record{LogicalPages: 2, PhysicalPages: 3, Last: intent, HasLast: true, Owners: []ftlmappingreplayowners.Owner{other}})
	if err != nil {
		t.Fatal(err)
	}
	decoded, err = Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	decoded.Last.EraseIntent.Stale[0] = false
	if !intent.EraseIntent.Stale[0] {
		t.Fatal("intent stale mask aliases source")
	}
}

func TestFinalRecordSequenceCannotRemainOwned(t *testing.T) {
	lastIntent := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent,
		EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: ^uint64(0), Block: 0, CompletedErases: 0, Stale: []bool{true}}}
	owner := ftlmappingreplayowners.Owner{Logical: 0, Physical: 1, PublicationSequence: ^uint64(0), CompletedErases: 0}
	if frame, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2, Last: lastIntent, HasLast: true, Owners: []ftlmappingreplayowners.Owner{owner}}); !errors.Is(err, ErrOwnerConsistency) || frame != nil {
		t.Fatalf("intent sequence remained owned: %x %v", frame, err)
	}
	lastLoss := committedMapping(ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: ^uint64(0), Logical: 0, Physical: 0, CompletedErases: 1, PriorPublication: 1})
	owner = ftlmappingreplayowners.Owner{Logical: 1, Physical: 1, PublicationSequence: ^uint64(0), CompletedErases: 0}
	if frame, err := Encode(Record{LogicalPages: 2, PhysicalPages: 3, Last: lastLoss, HasLast: true, Owners: []ftlmappingreplayowners.Owner{owner}}); !errors.Is(err, ErrOwnerConsistency) || frame != nil {
		t.Fatalf("loss sequence remained owned: %x %v", frame, err)
	}
}

func TestInnerCodecErrorsSurviveOuterChecksum(t *testing.T) {
	mapping := committedMapping(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 1})
	frame, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2, Last: mapping, HasLast: true,
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 1, PublicationSequence: 1}}})
	if err != nil {
		t.Fatal(err)
	}
	bad := append([]byte(nil), frame...)
	bad[HeaderSize+5] = 9
	putInnerTestCRC(bad[HeaderSize : HeaderSize+ftlmappingrecord.FrameSize])
	putTestCRC(bad)
	if decoded, err := Decode(bad); !errors.Is(err, ftlmappingrecord.ErrKind) || !reflect.DeepEqual(decoded, Record{}) {
		t.Fatalf("inner decoder error = %#v, %v", decoded, err)
	}
	unknown := append([]byte(nil), frame...)
	copy(unknown[HeaderSize:HeaderSize+4], "FTLX")
	putTestCRC(unknown)
	if decoded, err := Decode(unknown); !errors.Is(err, ftlmetadatarecordslot.ErrUnknownFamily) || !reflect.DeepEqual(decoded, Record{}) {
		t.Fatalf("unknown family error = %#v, %v", decoded, err)
	}
}

func TestMaximumOwnerTable(t *testing.T) {
	owners := make([]ftlmappingreplayowners.Owner, 64)
	for i := range owners {
		owners[i] = ftlmappingreplayowners.Owner{Logical: int64(i), Physical: int64(i), PublicationSequence: uint64(i + 1), CompletedErases: uint64(i)}
	}
	last := committedMapping(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 65, Logical: 63, Physical: 63, CompletedErases: 63})
	owners[63].PublicationSequence = 65
	frame, err := Encode(Record{LogicalPages: 64, PhysicalPages: 128, Last: last, HasLast: true, Owners: owners})
	if err != nil {
		t.Fatal(err)
	}
	if len(frame) != MaxFrameSize {
		t.Fatalf("maximum frame size = %d, want %d", len(frame), MaxFrameSize)
	}
	decoded, err := Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(decoded.Owners, owners) {
		t.Fatal("maximum owner table changed")
	}
}

func TestDecodePrecedenceAndZeroResults(t *testing.T) {
	base, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2})
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name  string
		frame []byte
		want  error
	}{
		{"too short", []byte("bad"), ErrLength},
		{"magic before version", append([]byte("NOPE"), 9, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0), ErrMagic},
		{"version before flags", testMutate(base, 4, 2), ErrVersion},
		{"flags before reserved", testMutate(base, 5, 2), ErrFlags},
		{"reserved before width", testMutate(base, 9, 1), ErrReserved},
		{"declared width before checksum", testMutate(base, 8, 1), ErrLength},
		{"checksum before geometry", testMutate(base, 6, 0), ErrChecksum},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Decode(tc.frame)
			if !errors.Is(err, tc.want) {
				t.Fatalf("error %v, want %v", err, tc.want)
			}
			if !reflect.DeepEqual(got, Record{}) {
				t.Fatalf("nonzero refusal: %#v", got)
			}
		})
	}
	if encoded, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2, Last: ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed}}); err == nil || encoded != nil {
		t.Fatalf("absent nonzero last observation: %x %v", encoded, err)
	}
}

func TestRecomputedChecksumStillChecksGeometryAndConsistency(t *testing.T) {
	base, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2})
	if err != nil {
		t.Fatal(err)
	}
	badGeometry := append([]byte(nil), base...)
	badGeometry[6], badGeometry[7] = 0, 0
	putTestCRC(badGeometry)
	if length, err := DeclaredLength(badGeometry); err != nil || length != int64(len(badGeometry)) {
		t.Fatalf("header length inspected geometry: %d,%v", length, err)
	}
	if _, err := Decode(badGeometry); !errors.Is(err, ftlpagemap.ErrInvalidGeometry) {
		t.Fatalf("geometry error %v", err)
	}

	mapping := committedMapping(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 1})
	badConsistency, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2, Last: mapping, HasLast: true,
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 0, PublicationSequence: 1}}})
	if !errors.Is(err, ErrOwnerConsistency) || badConsistency != nil {
		t.Fatalf("publish mismatch: %x %v", badConsistency, err)
	}
	valid, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2, Last: mapping, HasLast: true,
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 1, PublicationSequence: 1}}})
	if err != nil {
		t.Fatal(err)
	}
	badLast := append([]byte(nil), valid...)
	badLast[HeaderSize+ftlmappingrecord.FrameSize+1] ^= 1 // physical owner cell
	putTestCRC(badLast)
	if length, err := DeclaredLength(badLast); err != nil || length != int64(len(badLast)) {
		t.Fatalf("header length inspected owner relationship: %d,%v", length, err)
	}
	if decoded, err := Decode(badLast); !errors.Is(err, ErrOwnerConsistency) || !reflect.DeepEqual(decoded, Record{}) {
		t.Fatalf("consistency decode = %#v, %v", decoded, err)
	}
}

func TestEveryBitMutationOfRepresentativeFrames(t *testing.T) {
	frames := [][]byte{}
	empty, _ := Encode(Record{LogicalPages: 1, PhysicalPages: 2})
	frames = append(frames, empty)
	mapping := committedMapping(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 1})
	live, err := Encode(Record{LogicalPages: 1, PhysicalPages: 2, Last: mapping, HasLast: true,
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 1, PublicationSequence: 1}}})
	if err != nil {
		t.Fatal(err)
	}
	frames = append(frames, live)
	for _, frame := range frames {
		for bit := 0; bit < len(frame)*8; bit++ {
			mutated := append([]byte(nil), frame...)
			mutated[bit/8] ^= 1 << uint(bit%8)
			if _, err := Decode(mutated); err == nil {
				t.Fatalf("accepted single-bit mutation at byte %d bit %d", bit/8, bit%8)
			}
		}
	}
}

func FuzzDeclaredLength(f *testing.F) {
	for _, seed := range [][]byte{
		{'F', 'T', 'L', 'C', 1, 0, 1, 2, 0, 0, 0, 0},
		{'F', 'T', 'L', 'C', 1, 1, 64, 128, 64, 0, 0, 0},
		{'F', 'T', 'L', 'C', 1, 0, 1, 2, 67, 0, 0, 0},
		{},
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, prefix []byte) {
		if len(prefix) > 2048 {
			t.Skip()
		}
		got, err := DeclaredLength(prefix)
		if len(prefix) < HeaderSize {
			if !errors.Is(err, ErrLength) || got != 0 {
				t.Fatalf("short prefix = %d,%v", got, err)
			}
			return
		}
		want, wantErr := independentHeaderLength(prefix)
		if wantErr != nil {
			if !errors.Is(err, wantErr) || got != 0 {
				t.Fatalf("prefix = %d,%v want zero,%v", got, err, wantErr)
			}
		} else if err != nil || got != want {
			t.Fatalf("prefix = %d,%v want %d", got, err, want)
		}
	})
}

func FuzzDecode(f *testing.F) {
	for _, seed := range [][]byte{{}, []byte("FTLC"), make([]byte, 16)} {
		f.Add(seed)
	}
	frame, _ := Encode(Record{LogicalPages: 1, PhysicalPages: 2})
	f.Add(frame)
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > MaxFrameSize {
			t.Skip()
		}
		record, err := Decode(data)
		if err == nil {
			encoded, encodeErr := Encode(record)
			if encodeErr != nil || !reflect.DeepEqual(encoded, data) {
				t.Fatalf("accepted frame did not re-encode exactly: %v", encodeErr)
			}
		} else if !reflect.DeepEqual(record, Record{}) {
			t.Fatal("refusal returned nonzero record")
		}
	})
}

func committedMapping(record ftlmappingrecord.Record) ftlmetadatarecordslot.Observation {
	return ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: record}
}

func testMutate(frame []byte, offset int, value byte) []byte {
	copyFrame := append([]byte(nil), frame...)
	copyFrame[offset] = value
	return copyFrame
}

func putTestCRC(frame []byte) {
	at := len(frame) - ChecksumSize
	binary.LittleEndian.PutUint32(frame[at:], independentCRC32C(frame[:at]))
}

func putInnerTestCRC(frame []byte) {
	at := len(frame) - 4
	binary.LittleEndian.PutUint32(frame[at:], independentCRC32C(frame[:at]))
}

func independentCRC32C(data []byte) uint32 {
	crc := uint32(0xffffffff)
	for _, value := range data {
		crc ^= uint32(value)
		for bit := 0; bit < 8; bit++ {
			if crc&1 != 0 {
				crc = crc>>1 ^ 0x82f63b78
			} else {
				crc >>= 1
			}
		}
	}
	return ^crc
}

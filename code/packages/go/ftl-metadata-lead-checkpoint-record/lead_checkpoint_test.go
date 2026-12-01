package ftlmetadataleadcheckpointrecord

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"os"
	"reflect"
	"strconv"
	"testing"

	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointleaderaseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-record"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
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
	Last          goldenLast    `json:"last"`
	Owners        []goldenOwner `json:"owners"`
	FrameHex      string        `json:"frame_hex"`
	CRC32CHex     string        `json:"crc32c_hex"`
}

type goldenLast struct {
	Bank                 uint8  `json:"bank"`
	Block                int64  `json:"block"`
	SequenceHex          string `json:"sequence_hex"`
	SuccessorGeneration  string `json:"successor_generation_hex"`
	PriorCompletedErases string `json:"prior_completed_erases_hex"`
	Stale                []bool `json:"stale"`
}

type goldenOwner struct {
	Logical                int64  `json:"logical"`
	Physical               int64  `json:"physical"`
	PublicationSequenceHex string `json:"publication_sequence_hex"`
	CompletedErasesHex     string `json:"completed_erases_hex"`
}

func (golden goldenFrame) record(t testing.TB) Record {
	t.Helper()
	record := Record{
		LogicalPages:  golden.LogicalPages,
		PhysicalPages: golden.PhysicalPages,
		Last: ftlcheckpointleaderaseintentrecord.Record{
			Bank:                 golden.Last.Bank,
			Block:                golden.Last.Block,
			Sequence:             parseHexUint64(t, golden.Last.SequenceHex),
			SuccessorGeneration:  parseHexUint64(t, golden.Last.SuccessorGeneration),
			PriorCompletedErases: parseHexUint64(t, golden.Last.PriorCompletedErases),
			Stale:                append([]bool(nil), golden.Last.Stale...),
		},
	}
	for _, owner := range golden.Owners {
		record.Owners = append(record.Owners, ftlmappingreplayowners.Owner{
			Logical:             owner.Logical,
			Physical:            owner.Physical,
			PublicationSequence: parseHexUint64(t, owner.PublicationSequenceHex),
			CompletedErases:     parseHexUint64(t, owner.CompletedErasesHex),
		})
	}
	return record
}

func parseHexUint64(t testing.TB, value string) uint64 {
	t.Helper()
	if len(value) != 16 {
		t.Fatalf("non-fixed uint64 %q", value)
	}
	parsed, err := strconv.ParseUint(value, 16, 64)
	if err != nil {
		t.Fatal(err)
	}
	return parsed
}

func TestPortableGoldenFrames(t *testing.T) {
	data, err := os.ReadFile("testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var document goldenDocument
	if err := json.Unmarshal(data, &document); err != nil {
		t.Fatal(err)
	}
	if document.Version != 1 || len(document.Frames) != 3 {
		t.Fatalf("golden catalog shape: %#v", document)
	}
	seen := map[string]bool{}
	for _, vector := range document.Frames {
		t.Run(vector.Name, func(t *testing.T) {
			if vector.Name == "" || seen[vector.Name] {
				t.Fatalf("empty or duplicate vector name %q", vector.Name)
			}
			seen[vector.Name] = true
			want, err := hex.DecodeString(vector.FrameHex)
			if err != nil {
				t.Fatal(err)
			}
			if len(want) != minFrameSize+ftlmetadatacheckpointrecord.OwnerSize*len(vector.Owners) {
				t.Fatalf("%s width=%d", vector.Name, len(want))
			}
			if vector.Name == "maximum-64-owner-frame" && len(want) != ftlmetadatacheckpointrecord.MaxFrameSize {
				t.Fatalf("maximum width=%d want=%d", len(want), ftlmetadatacheckpointrecord.MaxFrameSize)
			}
			record := vector.record(t)
			got, err := Encode(record)
			if err != nil || !bytes.Equal(got, want) {
				t.Fatalf("Encode=%x/%v want=%x", got, err, want)
			}
			if actualCRC := fmtHex32(binary.LittleEndian.Uint32(want[len(want)-4:])); actualCRC != vector.CRC32CHex {
				t.Fatalf("outer CRC=%s want %s", actualCRC, vector.CRC32CHex)
			}
			if independentCRC(want[:len(want)-4]) != binary.LittleEndian.Uint32(want[len(want)-4:]) {
				t.Fatal("independent CRC-32C mismatch")
			}
			decoded, err := Decode(want)
			if err != nil || !reflect.DeepEqual(decoded, record) {
				t.Fatalf("Decode=%#v/%v want=%#v", decoded, err, record)
			}
			reencoded, err := Encode(decoded)
			if err != nil || !bytes.Equal(reencoded, want) {
				t.Fatalf("re-encode=%x/%v", reencoded, err)
			}
			declared, err := DeclaredLength(want)
			if err != nil || declared != int64(len(want)) {
				t.Fatalf("DeclaredLength=%d/%v want %d", declared, err, len(want))
			}
		})
	}
	for _, name := range []string{"empty-owners-bank-a", "two-owners-bank-b", "maximum-64-owner-frame"} {
		if !seen[name] {
			t.Errorf("missing portable vector %q", name)
		}
	}
}

func fmtHex32(value uint32) string {
	return fmt.Sprintf("%08x", value)
}

// independentCRC uses the reflected Castagnoli polynomial without package code.
func independentCRC(data []byte) uint32 {
	crc := uint32(math.MaxUint32)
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

func TestDeclaredLengthAndHeaderPrecedence(t *testing.T) {
	for flags := 0; flags < 256; flags++ {
		for count := 0; count < 256; count++ {
			prefix := []byte{'F', 'T', 'L', 'C', 2, byte(flags), 1, 2, byte(count), 0, 0, 0}
			got, err := DeclaredLength(prefix)
			wantErr := error(nil)
			want := int64(minFrameSize + ftlmetadatacheckpointrecord.OwnerSize*count)
			switch {
			case flags != 1:
				wantErr = ftlmetadatacheckpointrecord.ErrFlags
			case count > maxOwnerCount:
				wantErr = ftlmetadatacheckpointrecord.ErrLength
			}
			if wantErr != nil {
				if got != 0 || err != wantErr {
					t.Fatalf("flags=%d count=%d got=%d/%v want zero/%v", flags, count, got, err, wantErr)
				}
			} else if got != want || err != nil {
				t.Fatalf("flags=%d count=%d got=%d/%v want=%d", flags, count, got, err, want)
			}
		}
	}
	if got, err := DeclaredLength([]byte("FTLC")); got != 0 || err != ftlmetadatacheckpointrecord.ErrLength {
		t.Fatalf("short header=%d/%v", got, err)
	}
	base := []byte{'F', 'T', 'L', 'C', 2, 1, 1, 2, 0, 0, 0, 0}
	cases := []struct {
		name   string
		mutate func([]byte)
		want   error
	}{
		{"magic before version", func(value []byte) { copy(value, "BAD!"); value[4] = 3 }, ftlmetadatacheckpointrecord.ErrMagic},
		{"version before flags", func(value []byte) { value[4] = 3; value[5] = 0 }, ftlmetadatacheckpointrecord.ErrVersion},
		{"flags before reserved", func(value []byte) { value[5] = 3; value[9] = 1 }, ftlmetadatacheckpointrecord.ErrFlags},
		{"reserved before count", func(value []byte) { value[9] = 1; value[8] = 255 }, ftlmetadatacheckpointrecord.ErrReserved},
		{"count bound", func(value []byte) { value[8] = 65 }, ftlmetadatacheckpointrecord.ErrLength},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			prefix := append([]byte(nil), base...)
			test.mutate(prefix)
			if got, err := DeclaredLength(prefix); got != 0 || err != test.want {
				t.Fatalf("header=%d/%v want zero/%v", got, err, test.want)
			}
		})
	}
}

func validRecord() Record {
	return Record{
		LogicalPages: 4, PhysicalPages: 8,
		Last: ftlcheckpointleaderaseintentrecord.Record{
			Bank: 1, Block: 3, Sequence: 7, SuccessorGeneration: 5,
			PriorCompletedErases: 2, Stale: []bool{true, false, true, false},
		},
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 2, PublicationSequence: 1, CompletedErases: 0}, {Logical: 3, Physical: 7, PublicationSequence: 4, CompletedErases: 6}},
	}
}

func TestEncodeAndDecodePreserveExactRefusalOrder(t *testing.T) {
	base := validRecord()
	badLast := base
	badLast.Last.Bank = 2
	badOwner := base
	badOwner.Owners = []ftlmappingreplayowners.Owner{{Logical: 4, Physical: 9, PublicationSequence: 8, CompletedErases: 0}}
	equal := base
	equal.Owners = append([]ftlmappingreplayowners.Owner(nil), base.Owners...)
	equal.Owners[1].PublicationSequence = base.Last.Sequence
	tooNew := base
	tooNew.Owners = append([]ftlmappingreplayowners.Owner(nil), base.Owners...)
	tooNew.Owners[1].PublicationSequence = base.Last.Sequence + 1
	cases := []struct {
		name  string
		value Record
		want  error
	}{
		{"geometry before FTLR", Record{LogicalPages: 0, PhysicalPages: 8, Last: badLast.Last}, ftlpagemap.ErrInvalidGeometry},
		{"FTLR before owner projection", badLast, ftlcheckpointleaderaseintentrecord.ErrBank},
		{"owner projection exact lower", badOwner, ftlpagemap.ErrInvalidLogicalPage},
		{"watermark equality after projection", equal, ftlmetadatacheckpointrecord.ErrOwnerConsistency},
		{"newer owner from projection", tooNew, ftlmappingreplayowners.ErrCheckpointOwnerSequence},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := Encode(test.value)
			if err != test.want || got != nil {
				t.Fatalf("Encode=%x/%v want nil/%v", got, err, test.want)
			}
		})
	}

	good, err := Encode(base)
	if err != nil {
		t.Fatal(err)
	}
	bad := append([]byte(nil), good...)
	bad[12+5] = 2 // Invalid FTLR bank, with both checksums repaired below.
	binary.LittleEndian.PutUint32(bad[12+48:12+52], independentCRC(bad[12:12+48]))
	seal(bad)
	badOwners := append([]byte(nil), good...)
	ownerAt := 12 + 52
	badOwners[ownerAt] = 4
	seal(badOwners)
	ownerEqual := append([]byte(nil), good...)
	binary.LittleEndian.PutUint64(ownerEqual[ownerAt+2:ownerAt+10], base.Last.Sequence)
	seal(ownerEqual)
	badCRC := append([]byte(nil), good...)
	badCRC[12+6] = 2
	for _, test := range []struct {
		name  string
		frame []byte
		want  error
	}{
		{"checksum before geometry", badCRC, ftlmetadatacheckpointrecord.ErrChecksum},
		{"FTLR before owner projection", bad, ftlcheckpointleaderaseintentrecord.ErrBank},
		{"owner projection before watermark", badOwners, ftlpagemap.ErrInvalidLogicalPage},
		{"watermark equality", ownerEqual, ftlmetadatacheckpointrecord.ErrOwnerConsistency},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Decode(test.frame)
			if err != test.want || !reflect.DeepEqual(got, Record{}) {
				t.Fatalf("Decode=%#v/%v want zero/%v", got, err, test.want)
			}
		})
	}
}

func seal(frame []byte) {
	at := len(frame) - ftlmetadatacheckpointrecord.ChecksumSize
	binary.LittleEndian.PutUint32(frame[at:], independentCRC(frame[:at]))
}

func TestDecodeShapeGeometryAndVersionRefusals(t *testing.T) {
	valid, err := Encode(validRecord())
	if err != nil {
		t.Fatal(err)
	}
	if got, err := Decode(valid[:minFrameSize-1]); !reflect.DeepEqual(got, Record{}) || err != ftlmetadatacheckpointrecord.ErrLength {
		t.Fatalf("short full frame=%#v/%v", got, err)
	}
	for _, test := range []struct {
		name string
		edit func([]byte)
		want error
	}{
		{"magic", func(frame []byte) { copy(frame[:4], "BAD!") }, ftlmetadatacheckpointrecord.ErrMagic},
		{"version", func(frame []byte) { frame[4] = 1 }, ftlmetadatacheckpointrecord.ErrVersion},
		{"flags", func(frame []byte) { frame[5] = 0 }, ftlmetadatacheckpointrecord.ErrFlags},
		{"reserved", func(frame []byte) { frame[9] = 1 }, ftlmetadatacheckpointrecord.ErrReserved},
		{"count exact length", func(frame []byte) { frame[8] = 3 }, ftlmetadatacheckpointrecord.ErrLength},
	} {
		t.Run(test.name, func(t *testing.T) {
			mutated := append([]byte(nil), valid...)
			test.edit(mutated)
			seal(mutated)
			got, err := Decode(mutated)
			if !errors.Is(err, test.want) || !reflect.DeepEqual(got, Record{}) {
				t.Fatalf("Decode=%#v/%v want zero/%v", got, err, test.want)
			}
		})
	}
	badGeometry := append([]byte(nil), valid...)
	badGeometry[6] = 0
	seal(badGeometry)
	if got, err := Decode(badGeometry); !reflect.DeepEqual(got, Record{}) || err != ftlpagemap.ErrInvalidGeometry {
		t.Fatalf("geometry=%#v/%v", got, err)
	}
	oldDecoder, err := ftlmetadatacheckpointrecord.Decode(valid)
	if !reflect.DeepEqual(oldDecoder, ftlmetadatacheckpointrecord.Record{}) || err != ftlmetadatacheckpointrecord.ErrVersion {
		t.Fatalf("legacy FTLC v1 decoder=%#v/%v", oldDecoder, err)
	}
}

func TestFTCASuccessorBindsLengthChecksumAndTerminalSequence(t *testing.T) {
	input := validRecord()
	frame, err := Encode(input)
	if err != nil {
		t.Fatal(err)
	}
	outer, err := ftlcheckpointbankauthority.EncodeSuccessor(ftlcheckpointbankauthority.Successor{
		Authority: ftlcheckpointbankauthority.Record{
			Bank: input.Last.Bank, Generation: input.Last.SuccessorGeneration,
			MixedSequence: input.Last.Sequence, CheckpointLength: uint32(len(frame)),
			CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-4:]),
		},
		PredecessorGeneration: input.Last.SuccessorGeneration - 1,
	})
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := ftlcheckpointbankauthority.DecodeSuccessor(outer)
	if err != nil || decoded.Authority.CheckpointLength != uint32(len(frame)) || decoded.Authority.CheckpointChecksum != binary.LittleEndian.Uint32(frame[len(frame)-4:]) || decoded.Authority.MixedSequence != input.Last.Sequence {
		t.Fatalf("FTCA v2 binding=%#v/%v", decoded, err)
	}
	if decoded.Authority.CheckpointLength != 68+2*18 {
		t.Fatalf("outer bound length=%d", decoded.Authority.CheckpointLength)
	}
}

func TestDecodedRolesAndOwnersAreDetached(t *testing.T) {
	record := validRecord()
	frame, err := Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	decoded.Last.Stale[0] = false
	decoded.Owners[0].Physical++
	if record.Last.Stale[0] != true || record.Owners[0].Physical != 2 {
		t.Fatal("Decode result shares caller-owned role or owner storage")
	}
	if _, err := Decode(frame); err != nil {
		t.Fatal(err)
	}
}

func TestNamedOwnerWatermarkControl(t *testing.T) {
	record := validRecord()
	record.Owners[1].PublicationSequence = record.Last.Sequence
	frame, err := Encode(record)
	if !errors.Is(err, ftlmetadatacheckpointrecord.ErrOwnerConsistency) || frame != nil {
		t.Fatalf("owner at terminal watermark must refuse: %x/%v", frame, err)
	}
}

func TestNamedOuterChecksumControl(t *testing.T) {
	frame, err := Encode(validRecord())
	if err != nil {
		t.Fatal(err)
	}
	frame[len(frame)-1] ^= 0x80
	if got, err := Decode(frame); !reflect.DeepEqual(got, Record{}) || err != ftlmetadatacheckpointrecord.ErrChecksum {
		t.Fatalf("outer checksum must be checked before contents: %#v/%v", got, err)
	}
}

func FuzzEncodeDecodeLeadCheckpoint(f *testing.F) {
	f.Add([]byte{0, 0, 0, 0})
	f.Add([]byte{1, 17, 3, 255, 0, 1, 1, 0, 1})
	f.Add([]byte{2, 63, 6, 17, 255, 255, 0, 0, 3, 1, 0})
	f.Add([]byte{255, 7, 0, 0, 255, 255, 255, 255})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 256 {
			input = input[:256]
		}
		bytesAt := func(index int) byte {
			if len(input) == 0 {
				return 0
			}
			return input[index%len(input)]
		}
		logical := int64(1 + bytesAt(0)%64)
		physical := logical + 1 + int64(bytesAt(1)%64)
		sequence := uint64(2) + uint64(bytesAt(2))
		ownerCount := int(bytesAt(3) % byte(min(int(logical), int(sequence-1), maxOwnerCount)+1))
		last := ftlcheckpointleaderaseintentrecord.Record{
			Bank: bytesAt(4) & 1, Block: int64(bytesAt(5) & 0x7f), Sequence: sequence,
			SuccessorGeneration:  uint64(bytesAt(6)) + 2,
			PriorCompletedErases: uint64(bytesAt(7)) & ((1 << 53) - 1),
			Stale:                make([]bool, 1+int(bytesAt(8)%128)),
		}
		for index := range last.Stale {
			last.Stale[index] = bytesAt(index+9)&1 != 0
		}
		last.Stale[0] = true
		record := Record{LogicalPages: logical, PhysicalPages: physical, Last: last}
		for index := 0; index < ownerCount; index++ {
			record.Owners = append(record.Owners, ftlmappingreplayowners.Owner{
				Logical: int64(index), Physical: int64(index), PublicationSequence: uint64(index + 1), CompletedErases: uint64(bytesAt(index + 137)),
			})
		}
		if bytesAt(8)&0x80 != 0 && len(record.Owners) > 0 {
			record.Owners[len(record.Owners)-1].PublicationSequence = record.Last.Sequence
		}
		got, err := Encode(record)
		if bytesAt(8)&0x80 != 0 && len(record.Owners) > 0 {
			if !errors.Is(err, ftlmetadatacheckpointrecord.ErrOwnerConsistency) || got != nil {
				t.Fatalf("terminal owner expected consistency refusal: %x/%v", got, err)
			}
			return
		}
		if err != nil {
			t.Fatalf("generated valid record refused: %v", err)
		}
		want := independentEncode(record)
		if !bytes.Equal(got, want) {
			t.Fatalf("independent wire mismatch\n got %x\nwant %x", got, want)
		}
		decoded, err := Decode(got)
		if err != nil || !reflect.DeepEqual(decoded, record) {
			t.Fatalf("round trip=%#v/%v want=%#v", decoded, err, record)
		}
	})
}

func independentEncode(record Record) []byte {
	last := record.Last
	frame := make([]byte, minFrameSize+ftlmetadatacheckpointrecord.OwnerSize*len(record.Owners))
	copy(frame, "FTLC")
	frame[4], frame[5] = 2, 1
	frame[6], frame[7], frame[8] = byte(record.LogicalPages), byte(record.PhysicalPages), byte(len(record.Owners))
	ftlr := make([]byte, ftlcheckpointleaderaseintentrecord.FrameSize)
	copy(ftlr, "FTLR")
	ftlr[4], ftlr[5], ftlr[6], ftlr[7] = 1, last.Bank, byte(last.Block), byte(len(last.Stale))
	binary.LittleEndian.PutUint64(ftlr[8:16], last.Sequence)
	binary.LittleEndian.PutUint64(ftlr[16:24], last.SuccessorGeneration)
	binary.LittleEndian.PutUint64(ftlr[24:32], last.PriorCompletedErases)
	for index, stale := range last.Stale {
		if stale {
			ftlr[32+index/8] |= 1 << uint(index%8)
		}
	}
	binary.LittleEndian.PutUint32(ftlr[48:], independentCRC(ftlr[:48]))
	copy(frame[12:64], ftlr)
	at := 64
	for _, owner := range record.Owners {
		frame[at], frame[at+1] = byte(owner.Logical), byte(owner.Physical)
		binary.LittleEndian.PutUint64(frame[at+2:at+10], owner.PublicationSequence)
		binary.LittleEndian.PutUint64(frame[at+10:at+18], owner.CompletedErases)
		at += 18
	}
	binary.LittleEndian.PutUint32(frame[at:], independentCRC(frame[:at]))
	return frame
}

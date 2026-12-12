package ftlmappingreplayowners

import (
	"errors"
	"reflect"
	"sort"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

func TestReplayMappingSuffixMatchesEveryMixedCheckpointBoundary(t *testing.T) {
	mixed := []ftlmappingrecord.Record{
		publish(1, 0, 2, 0, 0),
		// Mixed rank 2 is an erase intent; mapping ranks need not be contiguous.
		publish(3, 0, 3, 1, 1),
		loss(4, 0, 3, 1, 3),
		publish(6, 1, 4, 0, 0),
		loss(7, 1, 4, 0, 6),
		publish(9, 0, 3, 2, 0),
	}
	want, wantErr := suffixOracle(3, 6, 0, nil, mixed)
	if wantErr != nil {
		t.Fatal(wantErr)
	}
	for checkpoint := uint64(0); checkpoint <= 9; checkpoint++ {
		prefix, suffix := splitAtSequence(mixed, checkpoint)
		checkpointOwners, err := suffixOracle(3, 6, 0, nil, prefix)
		if err != nil {
			t.Fatalf("checkpoint %d prefix model: %v", checkpoint, err)
		}
		got, err := ReplayMappingSuffix(3, 6, checkpoint, checkpointOwners, suffix)
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("checkpoint=%d owners=%+v suffix=%+v got=%+v/%v want=%+v", checkpoint, checkpointOwners, suffix, got, err, want)
		}
		checked, modelErr := suffixOracle(3, 6, checkpoint, checkpointOwners, suffix)
		if modelErr != nil || !reflect.DeepEqual(got, checked) {
			t.Fatalf("checkpoint=%d independent model=%+v/%v got=%+v/%v", checkpoint, checked, modelErr, got, err)
		}
	}
	if len(want) != 1 || want[0] != (Owner{Logical: 0, Physical: 3, PublicationSequence: 9, CompletedErases: 2}) {
		t.Fatalf("full mixed history owners=%+v", want)
	}
}

func TestReplayMappingSuffixPreservesCheckpointPublicationIdentity(t *testing.T) {
	checkpointOwners := []Owner{{Logical: 0, Physical: 1, PublicationSequence: 3, CompletedErases: 1}}
	suffix := []ftlmappingrecord.Record{
		publish(7, 0, 2, 2, 3),
		loss(8, 0, 2, 2, 7),
		publish(10, 0, 2, 3, 0),
	}
	got, err := ReplayMappingSuffix(2, 5, 5, checkpointOwners, suffix)
	want := []Owner{{Logical: 0, Physical: 2, PublicationSequence: 10, CompletedErases: 3}}
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("suffix replacement/loss/republish owners=%+v err=%v want=%+v", got, err, want)
	}
	if checkpointOwners[0] != (Owner{Logical: 0, Physical: 1, PublicationSequence: 3, CompletedErases: 1}) || suffix[0].PriorPublication != 3 {
		t.Fatal("replay mutated checkpoint owner or input suffix")
	}
	got[0] = Owner{}
	again, err := ReplayMappingSuffix(2, 5, 5, checkpointOwners, suffix)
	if err != nil || !reflect.DeepEqual(again, want) {
		t.Fatalf("returned owner list was not detached: %+v/%v", again, err)
	}
}

func TestReplayMappingSuffixLossClearsOwnerForLaterReuse(t *testing.T) {
	checkpoint := []Owner{{Logical: 0, Physical: 1, PublicationSequence: 3, CompletedErases: 1}}
	suffix := []ftlmappingrecord.Record{loss(6, 0, 1, 1, 3)}
	owners, err := ReplayMappingSuffix(2, 5, 5, checkpoint, suffix)
	if err != nil || owners != nil {
		t.Fatalf("loss must clear checkpoint owner: owners=%+v err=%v", owners, err)
	}
}

func TestReplayMappingSuffixCheckpointValidationPrecedence(t *testing.T) {
	if owners, err := ReplayMappingSuffix(0, 0, 0, []Owner{{Logical: -1}}, nil); err != ftlpagemap.ErrInvalidGeometry || owners != nil {
		t.Fatalf("geometry precedence owners=%+v err=%v", owners, err)
	}
	for _, test := range []struct {
		name    string
		owners  []Owner
		seq     uint64
		wantErr error
	}{
		{"logical address precedes other fields", []Owner{{Logical: -1, Physical: -1}}, 0, ftlpagemap.ErrInvalidLogicalPage},
		{"physical address", []Owner{{Logical: 0, Physical: -1}}, 3, ftlpagemap.ErrInvalidPhysicalPage},
		{"erase generation", []Owner{{Logical: 0, Physical: 0, PublicationSequence: 1, CompletedErases: ftlmappingrecord.MaxCompletedErases + 1}}, 3, ftlmappingrecord.ErrEraseCount},
		{"zero publication rank", []Owner{{Logical: 0, Physical: 0}}, 3, ErrCheckpointOwnerSequence},
		{"publication beyond watermark", []Owner{{Logical: 0, Physical: 0, PublicationSequence: 4}}, 3, ErrCheckpointOwnerSequence},
		{"logical order", []Owner{{Logical: 1, Physical: 1, PublicationSequence: 1}, {Logical: 0, Physical: 0, PublicationSequence: 2}}, 3, ErrCheckpointOwnerOrder},
		{"repeated logical", []Owner{{Logical: 0, Physical: 0, PublicationSequence: 1}, {Logical: 0, Physical: 1, PublicationSequence: 2}}, 3, ErrCheckpointOwnerOrder},
		{"duplicate physical", []Owner{{Logical: 0, Physical: 1, PublicationSequence: 1}, {Logical: 1, Physical: 1, PublicationSequence: 2}}, 3, ErrTargetOccupied},
		{"repeated publication sequence", []Owner{{Logical: 0, Physical: 0, PublicationSequence: 1}, {Logical: 1, Physical: 1, PublicationSequence: 1}}, 3, ErrCheckpointOwnerSequence},
	} {
		t.Run(test.name, func(t *testing.T) {
			owners, err := ReplayMappingSuffix(3, 6, test.seq, test.owners, nil)
			if err != test.wantErr || owners != nil {
				t.Fatalf("owners=%+v err=%v want nil/%v", owners, err, test.wantErr)
			}
		})
	}
}

func TestReplayMappingSuffixOrderingAndCodecPrecedence(t *testing.T) {
	checkpoint := []Owner{{Logical: 0, Physical: 0, PublicationSequence: 1}}
	for _, test := range []struct {
		name    string
		records []ftlmappingrecord.Record
		wantErr error
	}{
		{"not above checkpoint", []ftlmappingrecord.Record{publish(3, 1, 2, 0, 0)}, ErrProjectionOrder},
		{"repeated rank", []ftlmappingrecord.Record{publish(4, 1, 2, 0, 0), publish(4, 2, 3, 0, 0)}, ErrProjectionOrder},
		{"descending rank", []ftlmappingrecord.Record{publish(5, 1, 2, 0, 0), publish(4, 2, 3, 0, 0)}, ErrProjectionOrder},
	} {
		t.Run(test.name, func(t *testing.T) {
			owners, err := ReplayMappingSuffix(3, 6, 3, checkpoint, test.records)
			if err != test.wantErr || owners != nil {
				t.Fatalf("owners=%+v err=%v want nil/%v", owners, err, test.wantErr)
			}
		})
	}
	badCodec := ftlmappingrecord.Record{Kind: 99, Sequence: 3}
	if owners, err := ReplayMappingSuffix(3, 6, 3, checkpoint, []ftlmappingrecord.Record{badCodec}); err != ftlmappingrecord.ErrKind || owners != nil {
		t.Fatalf("codec must precede suffix order owners=%+v err=%v", owners, err)
	}
	if owners, err := ReplayMappingSuffix(3, 6, 2, nil, []ftlmappingrecord.Record{publish(3, 0, 0, 0, 0)}); err != nil || !reflect.DeepEqual(owners, []Owner{{Logical: 0, Physical: 0, PublicationSequence: 3}}) {
		t.Fatalf("already reflected loss must leave address available for republish: owners=%+v err=%v", owners, err)
	}
}

func TestReplayMappingSuffixExactErrorsAndZeroOnRefusal(t *testing.T) {
	checkpoint := []Owner{{Logical: 0, Physical: 0, PublicationSequence: 1}}
	for _, test := range []struct {
		name    string
		seq     uint64
		owners  []Owner
		records []ftlmappingrecord.Record
		wantErr error
	}{
		{"prior identity", 3, checkpoint, []ftlmappingrecord.Record{publish(4, 0, 1, 0, 0)}, ErrHistoryConflict},
		{"occupied physical", 3, checkpoint, []ftlmappingrecord.Record{publish(4, 1, 0, 0, 0)}, ErrTargetOccupied},
		{"loss with wrong generation", 3, []Owner{{Logical: 0, Physical: 1, PublicationSequence: 1, CompletedErases: 1}}, []ftlmappingrecord.Record{loss(4, 0, 1, 0, 1)}, ErrHistoryConflict},
		{"invalid logical", 3, checkpoint, []ftlmappingrecord.Record{publish(4, 3, 2, 0, 1)}, ftlpagemap.ErrInvalidLogicalPage},
		{"invalid physical", 3, checkpoint, []ftlmappingrecord.Record{publish(4, 1, 6, 0, 0)}, ftlpagemap.ErrInvalidPhysicalPage},
		{"invalid codec first", 3, checkpoint, []ftlmappingrecord.Record{{Kind: 99, Sequence: 3}}, ftlmappingrecord.ErrKind},
	} {
		t.Run(test.name, func(t *testing.T) {
			owners, err := ReplayMappingSuffix(3, 6, test.seq, test.owners, test.records)
			if !errors.Is(err, test.wantErr) || owners != nil {
				t.Fatalf("owners=%+v err=%v want nil/%v", owners, err, test.wantErr)
			}
		})
	}
}

func TestReplayMappingSuffixFiniteIndependentModel(t *testing.T) {
	checkpoints := [][]Owner{
		nil,
		{{Logical: 0, Physical: 0, PublicationSequence: 1}},
		{{Logical: 0, Physical: 0, PublicationSequence: 1}, {Logical: 2, Physical: 2, PublicationSequence: 2, CompletedErases: 1}},
		{{Logical: 1, Physical: 1, PublicationSequence: 3}},
		{{Logical: 0, Physical: 0, PublicationSequence: 1}, {Logical: 1, Physical: 1, PublicationSequence: 1}},
		{{Logical: 0, Physical: 0, PublicationSequence: 0}},
	}
	sequences := []uint64{0, 1, 2, 3, 4}
	checked := 0
	for _, checkpoint := range checkpoints {
		for _, watermark := range sequences {
			for _, suffix := range [][]ftlmappingrecord.Record{
				nil,
				{publish(watermark+1, 0, 2, 0, 0)},
				{publish(watermark, 0, 2, 0, 0)},
				{publish(watermark+1, 0, 2, 0, 0), loss(watermark+2, 0, 2, 0, watermark+1)},
				{publish(watermark+1, 0, 2, ftlmappingrecord.MaxCompletedErases+1, 0)},
			} {
				want, wantErr := suffixOracle(3, 6, watermark, checkpoint, suffix)
				got, gotErr := ReplayMappingSuffix(3, 6, watermark, checkpoint, suffix)
				if gotErr != wantErr || !reflect.DeepEqual(got, want) {
					t.Fatalf("checkpoint=%+v watermark=%d suffix=%+v got=%+v/%v model=%+v/%v", checkpoint, watermark, suffix, got, gotErr, want, wantErr)
				}
				checked++
			}
		}
	}
	if checked != 150 {
		t.Fatalf("finite model cases=%d, want 150", checked)
	}
}

func FuzzReplayMappingSuffix(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte{1, 2, 0, 1, 1, 0, 0, 2, 0, 2, 1, 1})
	f.Add([]byte{7, 3, 4, 0xff, 0x80, 9, 2, 0, 0, 5, 1, 8})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 128 {
			data = data[:128]
		}
		checkpointSequence := uint64(1)
		checkpoint := []Owner{{Logical: 0, Physical: 0, PublicationSequence: 1}}
		if len(data) > 0 {
			checkpointSequence = uint64(data[0]%5 + 1)
		}
		if checkpointSequence >= 2 && len(data) > 1 && data[1]&1 != 0 {
			checkpoint = append(checkpoint, Owner{Logical: 2, Physical: 2, PublicationSequence: 2, CompletedErases: 1})
		}
		suffixBytes := data
		if len(suffixBytes) > 0 {
			suffixBytes = suffixBytes[1:]
		}
		rows := fuzzSuffixRecords(checkpointSequence, suffixBytes)
		want, wantErr := suffixOracle(3, 6, checkpointSequence, checkpoint, rows)
		got, gotErr := ReplayMappingSuffix(3, 6, checkpointSequence, checkpoint, rows)
		if gotErr != wantErr || !reflect.DeepEqual(got, want) {
			t.Fatalf("suffix mismatch checkpoint=%d owners=%+v rows=%+v got=%+v/%v model=%+v/%v", checkpointSequence, checkpoint, rows, got, gotErr, want, wantErr)
		}
	})
}

func splitAtSequence(records []ftlmappingrecord.Record, sequence uint64) ([]ftlmappingrecord.Record, []ftlmappingrecord.Record) {
	prefix := make([]ftlmappingrecord.Record, 0, len(records))
	suffix := make([]ftlmappingrecord.Record, 0, len(records))
	for _, record := range records {
		if record.Sequence <= sequence {
			prefix = append(prefix, record)
		} else {
			suffix = append(suffix, record)
		}
	}
	return prefix, suffix
}

func suffixOracle(logicalCount, physicalCount int64, checkpointSequence uint64, checkpointOwners []Owner, records []ftlmappingrecord.Record) ([]Owner, error) {
	if _, err := ftlpagemap.New(logicalCount, physicalCount); err != nil {
		return nil, err
	}
	owners := make(map[int64]Owner)
	physicalOwners := make(map[int64]int64)
	publicationRanks := make(map[uint64]int64)
	var priorLogical int64
	for index, owner := range checkpointOwners {
		if owner.Logical < 0 || owner.Logical >= logicalCount {
			return nil, ftlpagemap.ErrInvalidLogicalPage
		}
		if owner.Physical < 0 || owner.Physical >= physicalCount {
			return nil, ftlpagemap.ErrInvalidPhysicalPage
		}
		if owner.CompletedErases > ftlmappingrecord.MaxCompletedErases {
			return nil, ftlmappingrecord.ErrEraseCount
		}
		if owner.PublicationSequence == 0 || owner.PublicationSequence > checkpointSequence {
			return nil, ErrCheckpointOwnerSequence
		}
		if _, exists := publicationRanks[owner.PublicationSequence]; exists {
			return nil, ErrCheckpointOwnerSequence
		}
		if index > 0 && owner.Logical <= priorLogical {
			return nil, ErrCheckpointOwnerOrder
		}
		if _, exists := physicalOwners[owner.Physical]; exists {
			return nil, ErrTargetOccupied
		}
		owners[owner.Logical] = owner
		physicalOwners[owner.Physical] = owner.Logical
		publicationRanks[owner.PublicationSequence] = owner.Logical
		priorLogical = owner.Logical
	}
	previous := checkpointSequence
	for _, record := range records {
		if _, err := ftlmappingrecord.Encode(record); err != nil {
			return nil, err
		}
		if record.Sequence <= previous {
			return nil, ErrProjectionOrder
		}
		previous = record.Sequence
		if record.Logical < 0 || record.Logical >= logicalCount {
			return nil, ftlpagemap.ErrInvalidLogicalPage
		}
		if record.Physical < 0 || record.Physical >= physicalCount {
			return nil, ftlpagemap.ErrInvalidPhysicalPage
		}
		owner, exists := owners[record.Logical]
		prior := uint64(0)
		if exists {
			prior = owner.PublicationSequence
		}
		if record.PriorPublication != prior {
			return nil, ErrHistoryConflict
		}
		switch record.Kind {
		case ftlmappingrecord.Publish:
			if _, occupied := physicalOwners[record.Physical]; occupied {
				return nil, ErrTargetOccupied
			}
			if exists {
				delete(physicalOwners, owner.Physical)
			}
			owner = Owner{Logical: record.Logical, Physical: record.Physical, PublicationSequence: record.Sequence, CompletedErases: record.CompletedErases}
			owners[record.Logical] = owner
			physicalOwners[record.Physical] = record.Logical
		case ftlmappingrecord.Lose:
			if !exists || record.Physical != owner.Physical || record.CompletedErases != owner.CompletedErases {
				return nil, ErrHistoryConflict
			}
			delete(owners, record.Logical)
			delete(physicalOwners, owner.Physical)
		}
	}
	if len(owners) == 0 {
		return nil, nil
	}
	result := make([]Owner, 0, len(owners))
	for _, owner := range owners {
		result = append(result, owner)
	}
	sort.Slice(result, func(i, j int) bool { return result[i].Logical < result[j].Logical })
	return result, nil
}

func fuzzSuffixRecords(checkpointSequence uint64, data []byte) []ftlmappingrecord.Record {
	if len(data) > 12*8 {
		data = data[:12*8]
	}
	rows := make([]ftlmappingrecord.Record, 0, len(data)/6)
	for offset := 0; offset+5 < len(data); offset += 6 {
		sequence := checkpointSequence + uint64(data[offset]%4) + 1
		kind := ftlmappingrecord.Publish
		if data[offset+1]&1 != 0 {
			kind = ftlmappingrecord.Lose
		}
		if data[offset+1]&0x80 != 0 {
			kind = 99
		}
		prior := uint64(data[offset+4]) % (sequence + 1)
		rows = append(rows, ftlmappingrecord.Record{
			Kind: kind, Sequence: sequence,
			Logical: int64(int8(data[offset+2]) % 5), Physical: int64(int8(data[offset+3]) % 7),
			CompletedErases: uint64(data[offset+4] % 4), PriorPublication: prior,
		})
	}
	return rows
}

func TestReplayMappingSuffixOversizedCheckpointKeepsFirstTypedRefusal(t *testing.T) {
	owners := make([]Owner, 65)
	for index := range owners {
		owners[index] = Owner{Logical: int64(index), Physical: int64(index), PublicationSequence: uint64(index + 1)}
	}
	if got, err := ReplayMappingSuffix(64, 128, 100, owners, nil); err != ftlpagemap.ErrInvalidLogicalPage || got != nil {
		t.Fatalf("oversized checkpoint owners=%+v err=%v, want nil/invalid logical", got, err)
	}
}

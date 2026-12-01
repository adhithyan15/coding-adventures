package ftlmappingreplayowners

import (
	"errors"
	"math/rand"
	"reflect"
	"sort"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

func TestReplayMappingProjectionPreservesMixedRanksAndRankThreeLoss(t *testing.T) {
	projection := []ftlmappingrecord.Record{
		publish(1, 0, 2, 4, 0),
		// Global mixed rank 2 was an erase intent, so the next mapping rank is 3.
		publish(3, 0, 1, 5, 1),
	}
	owners, err := ReplayMappingProjection(2, 4, projection)
	want := []Owner{{Logical: 0, Physical: 1, PublicationSequence: 3, CompletedErases: 5}}
	if err != nil || !reflect.DeepEqual(owners, want) {
		t.Fatalf("rank-preserving projection=%+v err=%v want=%+v", owners, err, want)
	}
	withLoss := append(append([]ftlmappingrecord.Record(nil), projection...), loss(4, 0, 1, 5, 3))
	owners, err = ReplayMappingProjection(2, 4, withLoss)
	if err != nil || owners != nil {
		t.Fatalf("rank-three publication loss=%+v err=%v; want empty projection owners", owners, err)
	}
	if got, err := ReplayMappingProjection(2, 4, nil); got != nil || err != nil {
		t.Fatalf("empty projection=%+v err=%v; want nil, nil", got, err)
	}
}

func TestReplayMappingProjectionValidatesGeometryCodecThenSemanticRules(t *testing.T) {
	if owners, err := ReplayMappingProjection(0, 0, []ftlmappingrecord.Record{{Kind: 99}}); err != ftlpagemap.ErrInvalidGeometry || owners != nil {
		t.Fatalf("geometry must precede record codec: owners=%+v err=%v", owners, err)
	}
	rows := []ftlmappingrecord.Record{
		publish(4, 0, 1, 0, 0),
		{Kind: 99, Sequence: 2},
	}
	if owners, err := ReplayMappingProjection(2, 3, rows); err != ftlmappingrecord.ErrKind || owners != nil {
		t.Fatalf("codec must precede projection order: owners=%+v err=%v", owners, err)
	}
	for _, test := range []struct {
		name    string
		records []ftlmappingrecord.Record
		want    error
	}{
		{name: "logical address", records: []ftlmappingrecord.Record{publish(1, 2, 1, 0, 0)}, want: ftlpagemap.ErrInvalidLogicalPage},
		{name: "physical address", records: []ftlmappingrecord.Record{publish(1, 0, 3, 0, 0)}, want: ftlpagemap.ErrInvalidPhysicalPage},
		{name: "prior publication", records: []ftlmappingrecord.Record{publish(1, 0, 1, 0, 0), publish(3, 0, 2, 0, 0)}, want: ErrHistoryConflict},
		{name: "occupied target", records: []ftlmappingrecord.Record{publish(1, 0, 1, 0, 0), publish(3, 1, 1, 0, 0)}, want: ErrTargetOccupied},
	} {
		t.Run(test.name, func(t *testing.T) {
			owners, err := ReplayMappingProjection(2, 3, test.records)
			if !errors.Is(err, test.want) || owners != nil {
				t.Fatalf("refusal owners=%+v err=%v want=%v", owners, err, test.want)
			}
		})
	}
}

func TestReplayMappingProjectionRejectsRepeatedRank(t *testing.T) {
	rows := []ftlmappingrecord.Record{publish(1, 0, 0, 0, 0), publish(1, 1, 1, 0, 0)}
	if owners, err := ReplayMappingProjection(2, 3, rows); err != ErrProjectionOrder || owners != nil {
		t.Fatalf("H3D2B1_WITNESS_EQUAL: owners=%+v err=%v", owners, err)
	}
}

func TestReplayMappingProjectionRejectsDescendingRank(t *testing.T) {
	rows := []ftlmappingrecord.Record{publish(3, 0, 0, 0, 0), publish(2, 1, 1, 0, 0)}
	if owners, err := ReplayMappingProjection(2, 3, rows); err != ErrProjectionOrder || owners != nil {
		t.Fatalf("H3D2B1_WITNESS_DESCENDING: owners=%+v err=%v", owners, err)
	}
}

func TestReplayMappingProjectionReturnsDetachedSortedSnapshot(t *testing.T) {
	rows := []ftlmappingrecord.Record{
		publish(5, 2, 4, 1, 0),
		publish(8, 0, 1, 2, 0),
	}
	owners, err := ReplayMappingProjection(3, 6, rows)
	want := []Owner{
		{Logical: 0, Physical: 1, PublicationSequence: 8, CompletedErases: 2},
		{Logical: 2, Physical: 4, PublicationSequence: 5, CompletedErases: 1},
	}
	if err != nil || !reflect.DeepEqual(owners, want) {
		t.Fatalf("owners=%+v err=%v want=%+v", owners, err, want)
	}
	owners[0] = Owner{Logical: 1}
	if ownersAgain, err := ReplayMappingProjection(3, 6, rows); err != nil || !reflect.DeepEqual(ownersAgain, want) {
		t.Fatalf("result mutation leaked: owners=%+v err=%v", ownersAgain, err)
	}
}

func TestReplayMappingProjectionFiniteIndependentModel(t *testing.T) {
	categories := []ftlmappingrecord.Record{
		publish(1, 0, 0, 0, 0),
		publish(3, 0, 1, 1, 1),
		loss(4, 0, 1, 1, 3),
		publish(6, 1, 0, 2, 0),
		loss(7, 1, 0, 2, 6),
		publish(8, 0, 0, 0, 0),
	}
	checked := 0
	for length := 0; length <= 3; length++ {
		histories := 1
		for range length {
			histories *= len(categories)
		}
		for encoded := 0; encoded < histories; encoded++ {
			remaining := encoded
			rows := make([]ftlmappingrecord.Record, 0, length)
			for index := 0; index < length; index++ {
				rows = append(rows, categories[remaining%len(categories)])
				remaining /= len(categories)
			}
			want, wantErr := modelReplayProjection(2, 3, rows)
			got, gotErr := ReplayMappingProjection(2, 3, rows)
			if gotErr != wantErr || !reflect.DeepEqual(got, want) {
				t.Fatalf("len=%d id=%d rows=%+v got=%+v/%v model=%+v/%v", length, encoded, rows, got, gotErr, want, wantErr)
			}
			checked++
		}
	}
	if checked != 259 {
		t.Fatalf("checked %d projection histories; want 259", checked)
	}
	t.Logf("independent projection model checked %d finite records slices", checked)
}

func TestReplayMappingProjectionSeededModel(t *testing.T) {
	random := rand.New(rand.NewSource(0xD05D2B1))
	checked := 0
	for trial := 0; trial < 4096; trial++ {
		rows := make([]ftlmappingrecord.Record, random.Intn(12))
		sequence := uint64(random.Intn(5) + 1)
		for index := range rows {
			kind := ftlmappingrecord.Publish
			if random.Intn(4) == 0 {
				kind = ftlmappingrecord.Lose
			}
			rows[index] = ftlmappingrecord.Record{Kind: kind, Sequence: sequence, Logical: int64(random.Intn(3)), Physical: int64(random.Intn(4)), CompletedErases: uint64(random.Intn(4)), PriorPublication: uint64(random.Intn(int(sequence)))}
			switch random.Intn(5) {
			case 0:
				sequence++
			case 1:
				sequence += 2
			case 2:
				if sequence > 1 {
					sequence--
				}
			case 3:
				// Keep equal rank to exercise the projection-order refusal.
			case 4:
				sequence = uint64(random.Intn(9) + 1)
			}
		}
		want, wantErr := modelReplayProjection(3, 4, rows)
		got, gotErr := ReplayMappingProjection(3, 4, rows)
		if gotErr != wantErr || !reflect.DeepEqual(got, want) {
			t.Fatalf("seeded trial=%d rows=%+v got=%+v/%v model=%+v/%v", trial, rows, got, gotErr, want, wantErr)
		}
		checked++
	}
	if checked != 4096 {
		t.Fatalf("seeded comparisons=%d, want 4096", checked)
	}
}

func FuzzReplayMappingProjection(f *testing.F) {
	for _, seed := range [][]byte{{}, {1, 1, 0, 0, 0}, {3, 2, 1, 1, 0, 4}, {9, 1, 0, 0, 0, 3}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 256 {
			data = data[:256]
		}
		rows := fuzzProjectionRecords(data)
		want, wantErr := modelReplayProjection(3, 4, rows)
		got, gotErr := ReplayMappingProjection(3, 4, rows)
		if gotErr != wantErr || !reflect.DeepEqual(got, want) {
			t.Fatalf("projection mismatch data=%x got=%+v/%v model=%+v/%v", data, got, gotErr, want, wantErr)
		}
	})
}

func modelReplayProjection(logicalCount, physicalCount int64, records []ftlmappingrecord.Record) ([]Owner, error) {
	if _, err := ftlpagemap.New(logicalCount, physicalCount); err != nil {
		return nil, err
	}
	owners := make(map[int64]Owner)
	var previous uint64
	for index, record := range records {
		if _, err := ftlmappingrecord.Encode(record); err != nil {
			return nil, err
		}
		if index > 0 && record.Sequence <= previous {
			return nil, ErrProjectionOrder
		}
		previous = record.Sequence
		if record.Logical < 0 || record.Logical >= logicalCount {
			return nil, ftlpagemap.ErrInvalidLogicalPage
		}
		if record.Physical < 0 || record.Physical >= physicalCount {
			return nil, ftlpagemap.ErrInvalidPhysicalPage
		}
		current, exists := owners[record.Logical]
		prior := uint64(0)
		if exists {
			prior = current.PublicationSequence
		}
		if record.PriorPublication != prior {
			return nil, ErrHistoryConflict
		}
		switch record.Kind {
		case ftlmappingrecord.Publish:
			for _, owner := range owners {
				if owner.Physical == record.Physical {
					return nil, ErrTargetOccupied
				}
			}
			owners[record.Logical] = Owner{Logical: record.Logical, Physical: record.Physical, PublicationSequence: record.Sequence, CompletedErases: record.CompletedErases}
		case ftlmappingrecord.Lose:
			if !exists || current.Physical != record.Physical || current.CompletedErases != record.CompletedErases {
				return nil, ErrHistoryConflict
			}
			delete(owners, record.Logical)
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

func fuzzProjectionRecords(data []byte) []ftlmappingrecord.Record {
	if len(data) > 8*32 {
		data = data[:8*32]
	}
	rows := make([]ftlmappingrecord.Record, 0, len(data)/8)
	for offset := 0; offset+7 < len(data); offset += 8 {
		sequence := uint64(data[offset]) + 1
		prior := uint64(0)
		if sequence > 1 {
			prior = uint64(data[offset+1]) % sequence
		}
		kind := ftlmappingrecord.Publish
		if data[offset+2]&1 != 0 {
			kind = ftlmappingrecord.Lose
			if prior == 0 && sequence > 1 {
				prior = 1
			}
		}
		if data[offset+2]&0x80 != 0 {
			kind = 99
		}
		rows = append(rows, ftlmappingrecord.Record{Kind: kind, Sequence: sequence,
			Logical: int64(int8(data[offset+3]) % 5), Physical: int64(int8(data[offset+4]) % 6),
			CompletedErases: uint64(data[offset+5] % 4), PriorPublication: prior})
	}
	return rows
}

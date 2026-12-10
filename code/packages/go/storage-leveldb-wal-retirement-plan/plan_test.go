package storageleveldbwalretirementplan

import (
	"errors"
	"fmt"
	"reflect"
	"testing"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
)

func validInput() Input {
	return Input{
		RetirementLogs: []storageleveldbwalcatalog.Log{
			{Number: 3, Name: "000003.log"},
			{Number: 4, Name: "4.log"},
			{Number: 7, Name: "000007.log"},
			{Number: 9, Name: "000009.log"},
		},
		SealedSequence:       20,
		ActiveWAL:            8,
		Prior:                storageleveldbversionscalars.Counters{NextFileNumber: 10, LogNumber: 3, PrevLogNumber: 0, LastSequence: 18},
		Committed:            storageleveldbversionscalars.Counters{NextFileNumber: 10, LogNumber: 8, PrevLogNumber: 4, LastSequence: 20},
		MetadataAcknowledged: true,
		VersionInstalled:     true,
	}
}

func TestComposeRetiresOnlyLogsOutsideCommittedSelection(t *testing.T) {
	input := validInput()
	plan, err := Compose(input)
	if err != nil {
		t.Fatal(err)
	}
	wantRetire := []storageleveldbwalcatalog.Log{{Number: 3, Name: "000003.log"}, {Number: 7, Name: "000007.log"}}
	wantKeep := []storageleveldbwalcatalog.Log{{Number: 4, Name: "4.log"}, {Number: 9, Name: "000009.log"}}
	if !reflect.DeepEqual(plan.Retire, wantRetire) || !reflect.DeepEqual(plan.Keep, wantKeep) {
		t.Fatalf("plan=%+v, want Retire=%+v Keep=%+v", plan, wantRetire, wantKeep)
	}

	input.RetirementLogs[0].Name = "changed.log"
	if !reflect.DeepEqual(plan.Retire, wantRetire) {
		t.Fatalf("plan retained caller storage: %+v", plan.Retire)
	}
}

func TestComposeRequiresCommittedInstalledOwnerEvidence(t *testing.T) {
	cases := []struct {
		name string
		edit func(*Input)
		want error
	}{
		{"metadata-ack", func(i *Input) { i.MetadataAcknowledged = false }, ErrMetadataNotAcknowledged},
		{"version-installed", func(i *Input) { i.VersionInstalled = false }, ErrVersionNotInstalled},
		{"prior-next-zero", func(i *Input) { i.Prior.NextFileNumber = 0 }, ErrInvalidCounters},
		{"next-regressed", func(i *Input) { i.Committed.NextFileNumber = 9 }, ErrInvalidCounters},
		{"active-log-regressed", func(i *Input) { i.Committed.LogNumber = 2 }, ErrInvalidCounters},
		{"active-not-committed", func(i *Input) { i.ActiveWAL = 7 }, ErrInvalidActiveWAL},
		{"sequence-below-prior", func(i *Input) { i.Committed.LastSequence = 17 }, ErrInvalidSequence},
		{"sequence-below-sealed", func(i *Input) { i.Committed.LastSequence = 19 }, ErrInvalidSequence},
		{"captured-active", func(i *Input) {
			i.RetirementLogs = []storageleveldbwalcatalog.Log{{Number: 3, Name: "000003.log"}, {Number: 4, Name: "4.log"}, {Number: 7, Name: "000007.log"}, {Number: 8, Name: "000008.log"}, {Number: 9, Name: "000009.log"}}
		}, ErrCapturedActiveWAL},
		{"malformed-name", func(i *Input) { i.RetirementLogs[0].Name = "../000003.log" }, ErrInvalidLogIdentity},
		{"mismatched-number", func(i *Input) { i.RetirementLogs[0].Number = 2 }, ErrInvalidLogIdentity},
		{"duplicate-number", func(i *Input) { i.RetirementLogs[1] = storageleveldbwalcatalog.Log{Number: 3, Name: "3.log"} }, ErrDuplicateLogIdentity},
		{"descending-input", func(i *Input) { i.RetirementLogs[1], i.RetirementLogs[2] = i.RetirementLogs[2], i.RetirementLogs[1] }, ErrRetirementOrder},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			input := validInput()
			tc.edit(&input)
			plan, err := Compose(input)
			if !errors.Is(err, tc.want) {
				t.Fatalf("Compose error=%v, want %v", err, tc.want)
			}
			if plan.Retire != nil || plan.Keep != nil {
				t.Fatalf("refusal returned partial plan: %+v", plan)
			}
		})
	}
}

func TestComposeRejectsSameNumberWithAlternateObservedSpelling(t *testing.T) {
	input := validInput()
	input.RetirementLogs[1] = storageleveldbwalcatalog.Log{Number: 3, Name: "3.log"}
	_, err := Compose(input)
	if !errors.Is(err, ErrDuplicateLogIdentity) {
		t.Fatalf("Compose error=%v, want duplicate identity", err)
	}
}

func TestComposeUsesLevelDBSequenceBoundary(t *testing.T) {
	input := validInput()
	input.Prior.LastSequence = storageleveldbinternalkey.MaxSequence
	input.Committed.LastSequence = storageleveldbinternalkey.MaxSequence
	input.SealedSequence = storageleveldbinternalkey.MaxSequence
	if _, err := Compose(input); err != nil {
		t.Fatalf("maximum representable sequence was refused: %v", err)
	}

	cases := []struct {
		name string
		edit func(*Input)
	}{
		{"prior", func(i *Input) { i.Prior.LastSequence = storageleveldbinternalkey.MaxSequence + 1 }},
		{"active", func(i *Input) { i.Committed.LastSequence = storageleveldbinternalkey.MaxSequence + 1 }},
		{"sealed-cutoff", func(i *Input) { i.SealedSequence = storageleveldbinternalkey.MaxSequence + 1 }},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			input := validInput()
			tc.edit(&input)
			_, err := Compose(input)
			if !errors.Is(err, ErrInvalidSequence) {
				t.Fatalf("Compose error=%v, want %v", err, ErrInvalidSequence)
			}
		})
	}
}

func FuzzComposeRetirementPartition(f *testing.F) {
	f.Add(uint8(6), uint8(3), uint8(2), uint8(4))
	f.Add(uint8(2), uint8(1), uint8(1), uint8(0))
	f.Add(uint8(12), uint8(7), uint8(1), uint8(5))
	f.Fuzz(func(t *testing.T, countRaw, minimumRaw, previousRaw, activeRaw uint8) {
		count := int(countRaw % 24)
		minimum := uint64(minimumRaw%32) + 1
		previous := uint64(previousRaw % 32)
		active := uint64(activeRaw%32) + 1
		if active < minimum {
			active = minimum
		}
		names := make([]storageleveldbwalcatalog.Log, 0, count)
		for number := uint64(1); len(names) < count; number++ {
			if number == active {
				continue
			}
			names = append(names, storageleveldbwalcatalog.Log{Number: number, Name: fmt.Sprintf("%06d.log", number)})
		}
		input := Input{
			RetirementLogs:       names,
			SealedSequence:       2,
			ActiveWAL:            active,
			Prior:                storageleveldbversionscalars.Counters{NextFileNumber: active + 1, LogNumber: 0, LastSequence: 1},
			Committed:            storageleveldbversionscalars.Counters{NextFileNumber: active + 1, LogNumber: active, PrevLogNumber: previous, LastSequence: 2},
			MetadataAcknowledged: true,
			VersionInstalled:     true,
		}
		plan, err := Compose(input)
		if err != nil {
			t.Fatalf("valid generated input refused: %v", err)
		}
		if len(plan.Retire)+len(plan.Keep) != len(names) {
			t.Fatalf("partition sizes retire=%d keep=%d input=%d", len(plan.Retire), len(plan.Keep), len(names))
		}
		for i := 1; i < len(plan.Retire); i++ {
			if plan.Retire[i-1].Number >= plan.Retire[i].Number {
				t.Fatalf("retire order not preserved: %+v", plan.Retire)
			}
		}
		for _, log := range plan.Keep {
			if log.Number >= active || log.Number == previous {
				continue
			}
			t.Fatalf("unselected log kept: %+v (minimum=%d previous=%d)", log, active, previous)
		}
		for _, log := range plan.Retire {
			if log.Number >= active || log.Number == previous {
				t.Fatalf("selected log retired: %+v (minimum=%d previous=%d)", log, active, previous)
			}
		}
	})
}

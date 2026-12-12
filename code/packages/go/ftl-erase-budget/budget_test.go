package ftlerasebudget

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math/rand"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"unicode/utf8"

	relocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	erasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	programcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const (
	fixtureSchema = "coding-adventures.database-media.ftl-erase-budget.v1"
	fixtureLimit  = 64 * 1024
	fixtureDepth  = 32
)

type fixtureCase struct {
	name    string
	ceiling uint64
	blocks  []State
	want    []Assessment
}

type parsedCase struct {
	Name    string      `json:"name"`
	Ceiling json.Number `json:"ceiling"`
	Blocks  []struct {
		Completed  json.Number `json:"completed_erases"`
		Incomplete bool        `json:"incomplete_erase"`
	} `json:"blocks"`
	Expected []struct {
		Completed   json.Number `json:"completed_erases"`
		Remaining   json.Number `json:"remaining_erases"`
		Incomplete  bool        `json:"incomplete_erase"`
		Eligibility string      `json:"eligibility"`
	} `json:"expected"`
}

type fixtureDoc struct {
	Schema string       `json:"schema"`
	Cases  []parsedCase `json:"cases"`
}

func TestCanonicalFixtureModelFirst(t *testing.T) {
	raw := mustFixture(t)
	cases, err := decodeFixture(raw)
	if err != nil {
		t.Fatal(err)
	}
	for _, c := range cases {
		if err := validateDeclared(c); err != nil {
			t.Fatalf("%s independent model: %v", c.name, err)
		}
		got, err := Assess(c.blocks, c.ceiling)
		if err != nil || !reflect.DeepEqual(got, c.want) {
			t.Fatalf("%s: got %+v / %v, want %+v", c.name, got, err, c.want)
		}
	}
}

func TestRefusalPrecedenceAndOwnership(t *testing.T) {
	for _, tc := range []struct {
		name    string
		blocks  []State
		ceiling uint64
		want    error
	}{
		{"block count before ceiling", nil, maxSafeCount + 1, ErrBlockCount},
		{"ceiling before count", []State{{CompletedErases: 1}}, maxSafeCount + 1, ErrCeiling},
		{"count above ceiling", []State{{CompletedErases: 2}, {CompletedErases: 3}}, 1, ErrCompletedCount},
	} {
		before := append([]State(nil), tc.blocks...)
		got, err := Assess(tc.blocks, tc.ceiling)
		if !errors.Is(err, tc.want) || got != nil || !reflect.DeepEqual(tc.blocks, before) {
			t.Errorf("%s: result=%v err=%v input=%v", tc.name, got, err, tc.blocks)
		}
	}
	input := []State{{CompletedErases: 1}, {CompletedErases: 0, IncompleteErase: true}}
	got, err := Assess(input, 4)
	if err != nil {
		t.Fatal(err)
	}
	got[0].RemainingErases = 0
	got[1].IncompleteErase = false
	if input[0].CompletedErases != 1 || !input[1].IncompleteErase {
		t.Fatal("result aliases caller state")
	}
	input[0].CompletedErases = 3
	if got[0].CompletedErases != 1 {
		t.Fatal("result did not own its values")
	}
	max, err := Assess([]State{{CompletedErases: maxSafeCount}}, maxSafeCount)
	if err != nil || len(max) != 1 || max[0].Eligibility != Exhausted {
		t.Fatalf("max safe counter: %+v %v", max, err)
	}
	if _, err := Assess(make([]State, maxBlocks), 0); err != nil {
		t.Fatalf("max block geometry: %v", err)
	}
	if _, err := Assess(make([]State, maxBlocks+1), 0); !errors.Is(err, ErrBlockCount) {
		t.Fatalf("oversized geometry: %v", err)
	}
}

func TestFinalPermittedEraseIsExhausted(t *testing.T) {
	got, err := Assess([]State{{CompletedErases: 0}}, 1)
	if err != nil || got[0].RemainingErases != 1 || got[0].Eligibility != Ready {
		t.Fatalf("final permitted erase must leave the block exhausted (initial state check): %+v %v", got, err)
	}
	got, err = Assess([]State{{CompletedErases: 1}}, 1)
	if err != nil || got[0].RemainingErases != 0 || got[0].Eligibility != Exhausted {
		t.Fatalf("final permitted erase must leave the block exhausted: %+v %v", got, err)
	}
}

func TestIncompleteWithBudgetIsResumeOnly(t *testing.T) {
	got, err := Assess([]State{{CompletedErases: 1, IncompleteErase: true}}, 2)
	if err != nil || got[0].Eligibility != ResumeOnly {
		t.Fatalf("incomplete erase with budget must be resume only: %+v %v", got, err)
	}
}

func TestBlockCountsRemainIndependent(t *testing.T) {
	got, err := Assess([]State{{CompletedErases: 0}, {CompletedErases: 2}}, 4)
	if err != nil || got[0].CompletedErases != 0 || got[1].CompletedErases != 2 || got[0].RemainingErases != 4 || got[1].RemainingErases != 2 {
		t.Fatalf("block counts must remain independent: %+v %v", got, err)
	}
}

func TestExhaustiveSmallStatesAgainstIndependentOracle(t *testing.T) {
	for n := 1; n <= 3; n++ {
		vectors := 1
		for i := 0; i < n; i++ {
			vectors *= 8
		} // count 0..3 and marker bit
		for ceiling := uint64(0); ceiling <= 3; ceiling++ {
			for code := 0; code < vectors; code++ {
				value := code
				blocks := make([]State, n)
				valid := true
				want := make([]Assessment, n)
				for i := range blocks {
					count := uint64(value % 4)
					incomplete := value/4%2 != 0
					value /= 8
					blocks[i] = State{CompletedErases: count, IncompleteErase: incomplete}
					if count > ceiling {
						valid = false
						continue
					}
					remaining := ceiling - count
					eligibility := Ready
					if remaining == 0 {
						eligibility = Exhausted
					} else if incomplete {
						eligibility = ResumeOnly
					}
					want[i] = Assessment{CompletedErases: count, RemainingErases: remaining, IncompleteErase: incomplete, Eligibility: eligibility}
				}
				got, err := Assess(blocks, ceiling)
				if !valid {
					if !errors.Is(err, ErrCompletedCount) || got != nil {
						t.Fatalf("invalid vector %v/%d: %v %v", blocks, ceiling, got, err)
					}
					continue
				}
				if err != nil || !reflect.DeepEqual(got, want) {
					t.Fatalf("vector %v/%d: got %+v %v want %+v", blocks, ceiling, got, err, want)
				}
			}
		}
	}
}

func TestSeededStateVectors(t *testing.T) {
	rng := rand.New(rand.NewSource(0xDB05D1))
	for step := 0; step < 10000; step++ {
		n := 1 + rng.Intn(maxBlocks)
		ceiling := uint64(rng.Intn(20))
		states := make([]State, n)
		want := make([]Assessment, n)
		valid := true
		for i := range states {
			count := uint64(rng.Intn(22))
			flag := rng.Intn(2) != 0
			states[i] = State{CompletedErases: count, IncompleteErase: flag}
			if count > ceiling {
				valid = false
				continue
			}
			left := ceiling - count
			elig := Ready
			if left == 0 {
				elig = Exhausted
			} else if flag {
				elig = ResumeOnly
			}
			want[i] = Assessment{CompletedErases: count, RemainingErases: left, IncompleteErase: flag, Eligibility: elig}
		}
		got, err := Assess(states, ceiling)
		if !valid {
			if !errors.Is(err, ErrCompletedCount) || got != nil {
				t.Fatalf("step %d invalid refusal", step)
			}
		} else if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("step %d mismatch", step)
		}
	}
}

func TestEraseCutsDriveBudgetAndPreserveLiveMapping(t *testing.T) {
	device, err := relocation.NewWithEraseBlocks(1, 8, 1, 2, 2)
	if err != nil {
		t.Fatal(err)
	}
	for _, value := range []byte{0x10, 0x11, 0x12, 0x13, 0x5a} {
		next, _, writeErr := device.Write(0, []byte{value}, relocation.Cut{Kind: programcuts.Complete})
		if writeErr != nil {
			t.Fatal(writeErr)
		}
		device = next
	}
	live, present, err := device.Read(0)
	if err != nil || !present || !bytes.Equal(live, []byte{0x5a}) {
		t.Fatalf("live read before cuts: %x %t %v", live, present, err)
	}
	base := device
	cutCases := []struct {
		name     string
		cut      relocation.EraseCut
		marker   bool
		count    uint64
		released bool
		ack      bool
	}{
		{"before-accept", relocation.EraseCut{Kind: erasecuts.BeforeAccept}, false, 0, false, false},
		{"after-prefix", relocation.EraseCut{Kind: erasecuts.AfterPrefix, PrefixPages: 1}, true, 0, false, false},
		{"after-media", relocation.EraseCut{Kind: erasecuts.AfterMedia}, false, 1, true, false},
		{"acknowledged", relocation.EraseCut{Kind: erasecuts.Complete}, false, 1, true, true},
	}
	for _, tc := range cutCases {
		t.Run(tc.name, func(t *testing.T) {
			next, receipt, e := base.EraseBlock(0, tc.cut)
			if e != nil {
				t.Fatal(e)
			}
			progress := next.ReclamationSnapshot().Blocks
			states := []State{{CompletedErases: progress[0].CompletedErases, IncompleteErase: progress[0].IncompleteErase}, {CompletedErases: progress[1].CompletedErases, IncompleteErase: progress[1].IncompleteErase}}
			got, e := Assess(states, 2)
			if e != nil {
				t.Fatal(e)
			}
			if progress[0].CompletedErases != tc.count || progress[0].IncompleteErase != tc.marker || receipt.Released != tc.released || receipt.Acknowledged != tc.ack {
				t.Fatalf("progress=%+v receipt=%+v", progress, receipt)
			}
			wantFirst := Ready
			if tc.marker {
				wantFirst = ResumeOnly
			}
			if got[0].Eligibility != wantFirst || got[0].RemainingErases != 2-tc.count || got[1].CompletedErases != 0 || got[1].Eligibility != Ready {
				t.Fatalf("assessment %+v", got)
			}
			read, ok, e := next.Read(0)
			if e != nil || !ok || !bytes.Equal(read, live) {
				t.Fatalf("live mapping changed: %x %t %v", read, ok, e)
			}
			if tc.marker {
				resumed, _, e := next.EraseBlock(0, relocation.EraseCut{Kind: erasecuts.Complete})
				if e != nil {
					t.Fatal(e)
				}
				snapshot := resumed.ReclamationSnapshot()
				if snapshot.Blocks[0] != (relocation.BlockSnapshot{CompletedErases: 1}) {
					t.Fatalf("retry did not complete once: %+v", snapshot.Blocks)
				}
			}
		})
	}
	if base.ReclamationSnapshot().Blocks[0] != (relocation.BlockSnapshot{}) {
		t.Fatal("cut branches changed their predecessor state")
	}
	stillLive, present, err := base.Read(0)
	if err != nil || !present || !bytes.Equal(stillLive, live) {
		t.Fatalf("cut branches changed predecessor media: %x %t %v", stillLive, present, err)
	}
	// The other fully stale block is erased independently after moving the live page out.
	second := base
	for _, value := range []byte{0x60, 0x61} {
		n, _, e := second.Write(0, []byte{value}, relocation.Cut{Kind: programcuts.Complete})
		if e != nil {
			t.Fatal(e)
		}
		second = n
	}
	before := second.ReclamationSnapshot()
	if len(before.Blocks) != 4 || before.Blocks[0].CompletedErases != 0 || before.Blocks[1].CompletedErases != 0 {
		t.Fatalf("unexpected independent block setup %+v", before)
	}
	for _, block := range []int64{0, 1} {
		n, _, e := second.EraseBlock(block, relocation.EraseCut{Kind: erasecuts.Complete})
		if e != nil {
			t.Fatal(e)
		}
		second = n
	}
	progress := second.ReclamationSnapshot().Blocks
	if progress[0].CompletedErases != 1 || progress[1].CompletedErases != 1 || progress[2].CompletedErases != 0 || progress[3].CompletedErases != 0 {
		t.Fatalf("block accounting leaked: %+v", progress)
	}
	read, ok, e := second.Read(0)
	if e != nil || !ok || len(read) != 1 || read[0] != 0x61 {
		t.Fatalf("logical data not preserved: %x %t %v", read, ok, e)
	}
}

func TestFixtureDecoderRefusalsAndWellTypedCorruption(t *testing.T) {
	raw := mustFixture(t)
	bad := [][]byte{
		bytes.Replace(raw, []byte(`"schema"`), []byte(`"schema":"bad","schema"`), 1),
		bytes.Replace(raw, []byte(`"schema"`), []byte(`"unknown":0,"schema"`), 1),
		bytes.Replace(raw, []byte(`"ceiling": 3`), []byte(`"ceiling": 9007199254740992`), 1),
		bytes.Replace(raw, []byte(`"incomplete_erase": false`), []byte(`"incomplete_erase": null`), 1),
		bytes.Replace(raw, []byte(`"schema"`), []byte(`"Schema"`), 1),
		bytes.Replace(raw, []byte(`"ceiling": 3`), []byte(`"ceiling": 3.0`), 1),
		bytes.Replace(raw, []byte(`"expected": [`), []byte(`"expected": []`), 1),
		append(append([]byte(nil), raw...), []byte(`{}`)...),
		raw[:len(raw)-2], append(append([]byte(nil), raw...), 0xff), bytes.Repeat([]byte{' '}, fixtureLimit+1),
		[]byte(strings.Repeat("[", fixtureDepth+1) + strings.Repeat("]", fixtureDepth+1)),
	}
	for i, vector := range bad {
		if _, err := decodeFixture(vector); err == nil {
			t.Errorf("malformed case %d accepted", i)
		}
	}
	corrupted := bytes.Replace(raw, []byte(`"remaining_erases": 2`), []byte(`"remaining_erases": 1`), 1)
	if bytes.Equal(corrupted, raw) {
		t.Fatal("fixture corruption anchor missing")
	}
	cases, err := decodeFixture(corrupted)
	if err != nil {
		t.Fatalf("well-typed corruption did not decode: %v", err)
	}
	if err := validateDeclared(cases[0]); err == nil {
		t.Fatal("independent model accepted corrupted expected result")
	}
}

func FuzzParseEraseBudgetFixture(f *testing.F) {
	if raw, err := os.ReadFile(fixturePath()); err == nil {
		f.Add(raw)
	}
	f.Add([]byte(`{"schema":"bad","cases":[]}`))
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > fixtureLimit {
			return
		}
		cases, err := decodeFixture(raw)
		if err != nil {
			return
		}
		for _, c := range cases {
			if validateDeclared(c) != nil {
				return
			}
		}
		for _, c := range cases {
			got, e := Assess(c.blocks, c.ceiling)
			if e != nil || !reflect.DeepEqual(got, c.want) {
				t.Fatal("model-accepted fixture differs from runtime")
			}
		}
	})
}

const (
	stateFrameHeaderBytes = 9
	stateFrameEntryBytes  = 9
	maxStateFrameBlocks   = 255
	maxStateFrameBytes    = stateFrameHeaderBytes + maxStateFrameBlocks*stateFrameEntryBytes
)

var errInvalidStateFrame = errors.New("invalid erase-budget state frame")

// Frame layout: one unsigned block-count byte, an eight-byte little-endian
// ceiling, then one little-endian uint64 completed count and one independent
// 0/1 incomplete-marker byte per block. At 255 blocks the complete frame is
// exactly 2,304 bytes; this bound includes every representable count.
func encodeStateFrame(blocks []State, ceiling uint64) []byte {
	if len(blocks) > maxStateFrameBlocks {
		panic("test state frame exceeds one-byte block count")
	}
	frame := make([]byte, stateFrameHeaderBytes+len(blocks)*stateFrameEntryBytes)
	frame[0] = byte(len(blocks))
	binary.LittleEndian.PutUint64(frame[1:stateFrameHeaderBytes], ceiling)
	for index, block := range blocks {
		offset := stateFrameHeaderBytes + index*stateFrameEntryBytes
		binary.LittleEndian.PutUint64(frame[offset:offset+8], block.CompletedErases)
		if block.IncompleteErase {
			frame[offset+8] = 1
		}
	}
	return frame
}

func decodeStateFrame(frame []byte) ([]State, uint64, error) {
	if len(frame) < stateFrameHeaderBytes || len(frame) > maxStateFrameBytes {
		return nil, 0, errInvalidStateFrame
	}
	blockCount := int(frame[0])
	expectedBytes := stateFrameHeaderBytes + blockCount*stateFrameEntryBytes
	if len(frame) != expectedBytes {
		return nil, 0, errInvalidStateFrame
	}
	ceiling := binary.LittleEndian.Uint64(frame[1:stateFrameHeaderBytes])
	blocks := make([]State, blockCount)
	for index := range blocks {
		offset := stateFrameHeaderBytes + index*stateFrameEntryBytes
		marker := frame[offset+8]
		if marker > 1 {
			return nil, 0, errInvalidStateFrame
		}
		blocks[index] = State{
			CompletedErases: binary.LittleEndian.Uint64(frame[offset : offset+8]),
			IncompleteErase: marker == 1,
		}
	}
	return blocks, ceiling, nil
}

// referenceAssess is an independent statement of the public validation order
// and budget equations. It reads the decoded values without mutating them.
func referenceAssess(blocks []State, ceiling uint64) ([]Assessment, error) {
	if len(blocks) < 1 || len(blocks) > maxBlocks {
		return nil, ErrBlockCount
	}
	if ceiling > maxSafeCount {
		return nil, ErrCeiling
	}
	largestCount := uint64(0)
	for _, block := range blocks {
		if block.CompletedErases > largestCount {
			largestCount = block.CompletedErases
		}
	}
	if largestCount > ceiling {
		return nil, ErrCompletedCount
	}
	want := make([]Assessment, len(blocks))
	for index, block := range blocks {
		class := Ready
		switch {
		case block.CompletedErases == ceiling:
			class = Exhausted
		case block.IncompleteErase:
			class = ResumeOnly
		}
		want[index] = Assessment{
			CompletedErases: block.CompletedErases,
			RemainingErases: ceiling - block.CompletedErases,
			IncompleteErase: block.IncompleteErase,
			Eligibility:     class,
		}
	}
	return want, nil
}

func checkStateFrame(frame []byte) error {
	blocks, ceiling, err := decodeStateFrame(frame)
	if err != nil {
		return err
	}
	before := append(make([]State, 0, len(blocks)), blocks...)
	want, wantErr := referenceAssess(blocks, ceiling)
	got, gotErr := Assess(blocks, ceiling)
	if !reflect.DeepEqual(blocks, before) {
		return errors.New("assessment modified decoded input")
	}
	if wantErr != nil {
		if !errors.Is(gotErr, wantErr) {
			return fmt.Errorf("wrong refusal: got %v want %v", gotErr, wantErr)
		}
		if got != nil {
			return errors.New("refusal returned a non-nil result")
		}
		return nil
	}
	if gotErr != nil || !reflect.DeepEqual(got, want) {
		return fmt.Errorf("assessment mismatch: got %+v / %v, want %+v", got, gotErr, want)
	}
	return nil
}

type namedStateSeed struct {
	name    string
	blocks  []State
	ceiling uint64
	want    []Assessment
	wantErr error
}

func namedStateSeeds() []namedStateSeed {
	maxSafe := maxSafeCount
	return []namedStateSeed{
		{
			name:    "zero-budget-exhausts-with-either-marker",
			blocks:  []State{{CompletedErases: 0}, {CompletedErases: 0, IncompleteErase: true}},
			ceiling: 0,
			want: []Assessment{
				{CompletedErases: 0, Eligibility: Exhausted},
				{CompletedErases: 0, IncompleteErase: true, Eligibility: Exhausted},
			},
		},
		{
			name:    "ready-with-budget",
			blocks:  []State{{CompletedErases: 0}},
			ceiling: 1,
			want:    []Assessment{{CompletedErases: 0, RemainingErases: 1, Eligibility: Ready}},
		},
		{
			name:    "resume-with-same-count-marker-set",
			blocks:  []State{{CompletedErases: 0, IncompleteErase: true}},
			ceiling: 1,
			want:    []Assessment{{CompletedErases: 0, RemainingErases: 1, IncompleteErase: true, Eligibility: ResumeOnly}},
		},
		{
			name: "high-count-marker-independence",
			blocks: []State{
				{CompletedErases: maxSafe - 1},
				{CompletedErases: maxSafe - 1, IncompleteErase: true},
			},
			ceiling: maxSafe,
			want: []Assessment{
				{CompletedErases: maxSafe - 1, RemainingErases: 1, Eligibility: Ready},
				{CompletedErases: maxSafe - 1, RemainingErases: 1, IncompleteErase: true, Eligibility: ResumeOnly},
			},
		},
		{
			name: "portable-limit-exhausted-with-either-marker",
			blocks: []State{
				{CompletedErases: maxSafe},
				{CompletedErases: maxSafe, IncompleteErase: true},
			},
			ceiling: maxSafe,
			want: []Assessment{
				{CompletedErases: maxSafe, Eligibility: Exhausted},
				{CompletedErases: maxSafe, IncompleteErase: true, Eligibility: Exhausted},
			},
		},
		{
			name:    "next-ceiling-is-invalid",
			blocks:  []State{{}},
			ceiling: maxSafe + 1,
			wantErr: ErrCeiling,
		},
		{
			name:    "largest-unsigned-count-is-invalid",
			blocks:  []State{{CompletedErases: ^uint64(0)}},
			ceiling: maxSafe,
			wantErr: ErrCompletedCount,
		},
		{
			name:    "zero-geometry-precedes-invalid-ceiling",
			blocks:  []State{},
			ceiling: maxSafe + 1,
			wantErr: ErrBlockCount,
		},
		{
			name:    "oversized-geometry-precedes-invalid-ceiling",
			blocks:  make([]State, maxBlocks+1),
			ceiling: maxSafe + 1,
			wantErr: ErrBlockCount,
		},
		{
			name:    "maximum-admitted-geometry",
			blocks:  make([]State, maxBlocks),
			ceiling: 1,
			want:    readyAssessments(maxBlocks, 1),
		},
	}
}

func readyAssessments(blockCount int, ceiling uint64) []Assessment {
	result := make([]Assessment, blockCount)
	for index := range result {
		result[index] = Assessment{RemainingErases: ceiling, Eligibility: Ready}
	}
	return result
}

func TestWideStateVectorNamedSeeds(t *testing.T) {
	for _, seed := range namedStateSeeds() {
		t.Run(seed.name, func(t *testing.T) {
			frame := encodeStateFrame(seed.blocks, seed.ceiling)
			decoded, ceiling, err := decodeStateFrame(frame)
			if err != nil || ceiling != seed.ceiling || !reflect.DeepEqual(decoded, seed.blocks) {
				t.Fatalf("full-width frame decode = %+v/%d/%v", decoded, ceiling, err)
			}
			before := append(make([]State, 0, len(decoded)), decoded...)
			got, gotErr := Assess(decoded, ceiling)
			if seed.wantErr != nil {
				if !errors.Is(gotErr, seed.wantErr) || got != nil {
					t.Fatalf("got result=%v error=%v, want nil / %v", got, gotErr, seed.wantErr)
				}
			} else if gotErr != nil || !reflect.DeepEqual(got, seed.want) {
				t.Fatalf("got result=%+v error=%v, want %+v", got, gotErr, seed.want)
			}
			if !reflect.DeepEqual(decoded, before) {
				t.Fatal("Assess changed its input state")
			}
			if err := checkStateFrame(frame); err != nil {
				t.Fatalf("independent seed replay: %v", err)
			}
			if seed.wantErr == nil && len(got) > 0 {
				got[0].RemainingErases ^= 1
				if !reflect.DeepEqual(decoded, before) {
					t.Fatal("result values alias decoded input")
				}
			}
		})
	}
}

func TestStateFrameRejectsTruncatedCountAndMissingMarker(t *testing.T) {
	full := encodeStateFrame([]State{{CompletedErases: maxSafeCount - 1, IncompleteErase: true}}, maxSafeCount)
	truncatedCount := append([]byte(nil), full[:stateFrameHeaderBytes+7]...)
	missingMarker := append([]byte(nil), full[:len(full)-1]...)
	for _, control := range []struct {
		name    string
		frame   []byte
		witness string
	}{
		{name: "truncated-count", frame: truncatedCount, witness: "truncated count must fail exact frame-length witness"},
		{name: "missing-marker", frame: missingMarker, witness: "missing marker must fail exact frame-length witness"},
	} {
		t.Run(control.name, func(t *testing.T) {
			if _, _, err := decodeStateFrame(control.frame); !errors.Is(err, errInvalidStateFrame) {
				t.Fatalf("%s: decoder error=%v", control.witness, err)
			}
		})
	}
	invalidMarker := append([]byte(nil), full...)
	invalidMarker[len(invalidMarker)-1] = 2
	if _, _, err := decodeStateFrame(invalidMarker); !errors.Is(err, errInvalidStateFrame) {
		t.Fatalf("marker outside 0/1 domain accepted: %v", err)
	}
}

func FuzzEraseBudgetStateVectors(f *testing.F) {
	for _, seed := range namedStateSeeds() {
		f.Add(encodeStateFrame(seed.blocks, seed.ceiling))
	}
	f.Add([]byte{1})                            // truncated count frame
	f.Add([]byte{1, 0, 0, 0, 0, 0, 0, 0, 0, 0}) // missing marker frame
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > maxStateFrameBytes {
			return
		}
		if err := checkStateFrame(raw); err != nil && !errors.Is(err, errInvalidStateFrame) {
			t.Fatalf("state frame disagreement: %v", err)
		}
	})
}

func fixturePath() string {
	return filepath.Join("..", "..", "..", "specs", "fixtures", "database-media-v1", "ftl-erase-budget.json")
}
func mustFixture(t *testing.T) []byte {
	t.Helper()
	b, e := os.ReadFile(fixturePath())
	if e != nil {
		t.Fatal(e)
	}
	return b
}

func decodeFixture(raw []byte) ([]fixtureCase, error) {
	if len(raw) == 0 || len(raw) > fixtureLimit || !utf8.Valid(raw) {
		return nil, fmt.Errorf("invalid fixture size or UTF-8")
	}
	if err := checkDuplicateKeys(raw); err != nil {
		return nil, err
	}
	dec := json.NewDecoder(bytes.NewReader(raw))
	dec.UseNumber()
	var rawValue any
	if err := dec.Decode(&rawValue); err != nil {
		return nil, err
	}
	var trailing any
	if err := dec.Decode(&trailing); err != io.EOF {
		return nil, fmt.Errorf("trailing JSON value")
	}
	if err := checkExactShape(rawValue); err != nil {
		return nil, err
	}
	encoded, _ := json.Marshal(rawValue)
	typed := json.NewDecoder(bytes.NewReader(encoded))
	typed.UseNumber()
	var doc fixtureDoc
	if err := typed.Decode(&doc); err != nil {
		return nil, err
	}
	if doc.Schema != fixtureSchema || len(doc.Cases) == 0 || len(doc.Cases) > 16 {
		return nil, fmt.Errorf("invalid schema or case count")
	}
	result := make([]fixtureCase, 0, len(doc.Cases))
	for _, c := range doc.Cases {
		ceiling, e := safeInteger(c.Ceiling)
		if e != nil {
			return nil, e
		}
		if c.Name == "" || len(c.Blocks) < 1 || len(c.Blocks) > maxBlocks || len(c.Blocks) != len(c.Expected) {
			return nil, fmt.Errorf("invalid case shape")
		}
		parsed := fixtureCase{name: c.Name, ceiling: ceiling, blocks: make([]State, len(c.Blocks)), want: make([]Assessment, len(c.Expected))}
		for i, b := range c.Blocks {
			count, e := safeInteger(b.Completed)
			if e != nil {
				return nil, e
			}
			parsed.blocks[i] = State{CompletedErases: count, IncompleteErase: b.Incomplete}
		}
		for i, x := range c.Expected {
			count, e := safeInteger(x.Completed)
			if e != nil {
				return nil, e
			}
			remaining, e := safeInteger(x.Remaining)
			if e != nil {
				return nil, e
			}
			elig := Eligibility(255)
			switch x.Eligibility {
			case "ready":
				elig = Ready
			case "resume_only":
				elig = ResumeOnly
			case "exhausted":
				elig = Exhausted
			default:
				return nil, fmt.Errorf("unknown eligibility")
			}
			parsed.want[i] = Assessment{CompletedErases: count, RemainingErases: remaining, IncompleteErase: x.Incomplete, Eligibility: elig}
		}
		result = append(result, parsed)
	}
	return result, nil
}
func safeInteger(n json.Number) (uint64, error) {
	s := n.String()
	if s == "" || strings.Trim(s, "0123456789") != "" {
		return 0, fmt.Errorf("counter is not an unsigned decimal integer")
	}
	v, e := n.Int64()
	if e != nil || v < 0 || uint64(v) > maxSafeCount {
		return 0, fmt.Errorf("counter exceeds portable range")
	}
	return uint64(v), nil
}
func validateDeclared(c fixtureCase) error {
	if len(c.blocks) < 1 || len(c.blocks) > maxBlocks || len(c.blocks) != len(c.want) || c.ceiling > maxSafeCount {
		return fmt.Errorf("invalid declared dimensions")
	}
	for i, s := range c.blocks {
		if s.CompletedErases > c.ceiling {
			return fmt.Errorf("block %d exceeds ceiling", i)
		}
		remaining := c.ceiling - s.CompletedErases
		elig := Ready
		if remaining == 0 {
			elig = Exhausted
		} else if s.IncompleteErase {
			elig = ResumeOnly
		}
		want := Assessment{CompletedErases: s.CompletedErases, RemainingErases: remaining, IncompleteErase: s.IncompleteErase, Eligibility: elig}
		if c.want[i] != want {
			return fmt.Errorf("block %d declaration mismatch", i)
		}
	}
	return nil
}
func checkExactShape(v any) error {
	obj, ok := v.(map[string]any)
	if !ok || !exact(obj, "schema", "cases") {
		return fmt.Errorf("invalid document keys")
	}
	if _, ok := obj["schema"].(string); !ok {
		return fmt.Errorf("schema must be string")
	}
	arr, ok := obj["cases"].([]any)
	if !ok {
		return fmt.Errorf("cases must be array")
	}
	for _, entry := range arr {
		c, ok := entry.(map[string]any)
		if !ok || !exact(c, "name", "ceiling", "blocks", "expected") {
			return fmt.Errorf("invalid case keys")
		}
		if _, ok := c["name"].(string); !ok {
			return fmt.Errorf("name must be string")
		}
		if _, ok := c["ceiling"].(json.Number); !ok {
			return fmt.Errorf("ceiling must be integer")
		}
		blocks, ok := c["blocks"].([]any)
		if !ok {
			return fmt.Errorf("blocks must be array")
		}
		for _, b := range blocks {
			m, ok := b.(map[string]any)
			if !ok || !exact(m, "completed_erases", "incomplete_erase") {
				return fmt.Errorf("invalid block keys")
			}
			if _, ok := m["completed_erases"].(json.Number); !ok {
				return fmt.Errorf("completed count must be integer")
			}
			if _, ok := m["incomplete_erase"].(bool); !ok {
				return fmt.Errorf("incomplete marker must be boolean")
			}
		}
		expected, ok := c["expected"].([]any)
		if !ok {
			return fmt.Errorf("expected must be array")
		}
		for _, x := range expected {
			m, ok := x.(map[string]any)
			if !ok || !exact(m, "completed_erases", "remaining_erases", "incomplete_erase", "eligibility") {
				return fmt.Errorf("invalid expected keys")
			}
			for _, k := range []string{"completed_erases", "remaining_erases"} {
				if _, ok := m[k].(json.Number); !ok {
					return fmt.Errorf("%s must be integer", k)
				}
			}
			if _, ok := m["incomplete_erase"].(bool); !ok {
				return fmt.Errorf("expected marker must be boolean")
			}
			if _, ok := m["eligibility"].(string); !ok {
				return fmt.Errorf("eligibility must be string")
			}
		}
	}
	return nil
}
func exact(m map[string]any, keys ...string) bool {
	if len(m) != len(keys) {
		return false
	}
	for _, k := range keys {
		if _, ok := m[k]; !ok {
			return false
		}
	}
	return true
}
func checkDuplicateKeys(raw []byte) error {
	d := json.NewDecoder(bytes.NewReader(raw))
	var walk func(int) error
	walk = func(depth int) error {
		if depth > fixtureDepth {
			return fmt.Errorf("fixture nesting too deep")
		}
		tok, e := d.Token()
		if e != nil {
			return e
		}
		delim, ok := tok.(json.Delim)
		if !ok {
			return nil
		}
		switch delim {
		case '{':
			seen := map[string]bool{}
			for d.More() {
				keyToken, e := d.Token()
				if e != nil {
					return e
				}
				key, ok := keyToken.(string)
				if !ok || seen[key] {
					return fmt.Errorf("duplicate or invalid key")
				}
				seen[key] = true
				if e := walk(depth + 1); e != nil {
					return e
				}
			}
			_, e = d.Token()
			return e
		case '[':
			for d.More() {
				if e := walk(depth + 1); e != nil {
					return e
				}
			}
			_, e = d.Token()
			return e
		default:
			return fmt.Errorf("unexpected delimiter")
		}
	}
	if e := walk(0); e != nil {
		return e
	}
	if _, e := d.Token(); e != io.EOF {
		return fmt.Errorf("trailing JSON value")
	}
	return nil
}

package storageleveldblogrecordplan

import (
	"bytes"
	"errors"
	"math"
	"math/big"
	"math/rand"
	"testing"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

func TestZeroPlanAndEmptyLogicalRecord(t *testing.T) {
	var zero Plan
	if zero.End() != 0 {
		t.Fatalf("zero Plan.End()=%d, want zero", zero.End())
	}
	zeroCursor := zero.Cursor()
	if _, ok := zeroCursor.Next(); ok {
		t.Fatal("zero plan emitted a fragment")
	}
	plan, err := New(0, 0)
	if err != nil || plan.End() != storageleveldblogfragment.HeaderBytes {
		t.Fatalf("empty logical plan=(end %d, %v)", plan.End(), err)
	}
	cursor := plan.Cursor()
	fragment, ok := cursor.Next()
	if !ok || fragment.Type != storageleveldblogfragment.Full || fragment.PayloadLength != 0 || fragment.Offset != 0 {
		t.Fatalf("empty logical record instruction=(%+v,%v)", fragment, ok)
	}
}

func TestSteppedLayoutsAgainstIndependentWalk(t *testing.T) {
	remainders := []int64{0, 1, 2, 5, 6, 7, 8, 15, 32759, 32760, 32761, 32762, 32767}
	lengths := []int64{0, 1, 2, 6, 7, 8, 20, 32760, 32761, 32762, 65522, 65542}
	for _, remainder := range remainders {
		for _, length := range lengths {
			offset := int64(storageleveldblogfragment.BlockBytes*3) + remainder
			want, wantEnd := referenceWalk(offset, length)
			plan, err := New(offset, length)
			if err != nil {
				t.Fatalf("New(%d,%d): %v", offset, length, err)
			}
			if plan.End() != wantEnd {
				t.Fatalf("New(%d,%d).End=%d want %d", offset, length, plan.End(), wantEnd)
			}
			got := collect(plan.Cursor())
			if len(got) != len(want) {
				t.Fatalf("offset=%d length=%d: %d instructions want %d", offset, length, len(got), len(want))
			}
			for i := range want {
				if got[i] != want[i] {
					t.Fatalf("offset=%d length=%d step=%d got=%+v want=%+v", offset, length, i, got[i], want[i])
				}
			}
			replayPlan(t, offset, length, plan, got)
		}
	}
}

func TestExactlySevenRemainingAndInitialPadding(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	plan, err := New(block-7, 1)
	if err != nil {
		t.Fatal(err)
	}
	cursor := plan.Cursor()
	first, ok := cursor.Next()
	if !ok || first.Offset != block-7 || first.Type != storageleveldblogfragment.First || first.PayloadLength != 0 || first.PaddingBytes != 0 {
		t.Fatalf("seven-byte first instruction=%+v ok=%v", first, ok)
	}
	last, ok := cursor.Next()
	if !ok || last.Offset != block || last.Type != storageleveldblogfragment.Last || last.PayloadOffset != 0 || last.PayloadLength != 1 {
		t.Fatalf("seven-byte follow-up=%+v ok=%v", last, ok)
	}
	if _, ok := cursor.Next(); ok {
		t.Fatal("cursor emitted after LAST")
	}
	if _, ok := cursor.Next(); ok {
		t.Fatal("cursor exhaustion was not stable")
	}

	for rem := int64(1); rem < storageleveldblogfragment.HeaderBytes; rem++ {
		offset := 2*block + block - rem
		plan, err := New(offset, 0)
		if err != nil {
			t.Fatalf("empty padded plan at remainder %d: %v", rem, err)
		}
		cursor := plan.Cursor()
		fragment, ok := cursor.Next()
		if !ok || fragment.PaddingOffset != offset || fragment.PaddingBytes != rem || fragment.Offset != offset+rem || fragment.Type != storageleveldblogfragment.Full || fragment.PayloadLength != 0 {
			t.Fatalf("remainder %d empty instruction=%+v ok=%v", rem, fragment, ok)
		}
	}
}

func TestSignedExtentAndNegativeRefusals(t *testing.T) {
	if plan, err := New(-1, -1); !errors.Is(err, ErrNegativeOffset) || plan.End() != 0 {
		t.Fatalf("negative offset precedence: plan=%+v err=%v", plan, err)
	}
	if plan, err := New(0, -1); !errors.Is(err, ErrNegativeLength) || plan.End() != 0 {
		t.Fatalf("negative length: plan=%+v err=%v", plan, err)
	}
	max := int64(math.MaxInt64)
	plan, err := New(max-8, 1)
	if err != nil || plan.End() != max {
		t.Fatalf("exact int64 end = (%d,%v), want %d", plan.End(), err, max)
	}
	if refused, err := New(max-8, 2); !errors.Is(err, ErrExtentOverflow) || refused.End() != 0 {
		t.Fatalf("one-byte overflow = (%d,%v)", refused.End(), err)
	}
	if refused, err := New(max-1, 0); !errors.Is(err, ErrExtentOverflow) || refused.End() != 0 {
		t.Fatalf("padding overflow = (%d,%v)", refused.End(), err)
	}
}

func TestConstantTimeHugePlanAndIndependentCursors(t *testing.T) {
	blocks := int64(math.MaxInt64 / storageleveldblogfragment.BlockBytes)
	length := blocks * storageleveldblogfragment.MaxPayloadBytes
	plan, err := New(0, length)
	if err != nil || plan.End() != blocks*storageleveldblogfragment.BlockBytes {
		t.Fatalf("huge plan end=%d err=%v blocks=%d", plan.End(), err, blocks)
	}
	firstCursor := plan.Cursor()
	secondCursor := plan.Cursor()
	first, ok := firstCursor.Next()
	if !ok || first.Type != storageleveldblogfragment.First || first.PayloadLength != storageleveldblogfragment.MaxPayloadBytes {
		t.Fatalf("huge first instruction=%+v ok=%v", first, ok)
	}
	again, ok := secondCursor.Next()
	if !ok || again != first {
		t.Fatalf("independent cursor first=(%+v,%v), want %+v", again, ok, first)
	}
	for step := 0; step < 8; step++ {
		fragment, ok := firstCursor.Next()
		if !ok || fragment.Type != storageleveldblogfragment.Middle || fragment.Offset != int64(step+1)*storageleveldblogfragment.BlockBytes {
			t.Fatalf("huge cursor step %d=(%+v,%v)", step, fragment, ok)
		}
	}
	if allocations := testing.AllocsPerRun(1000, func() { _ = plan.Cursor() }); allocations != 0 {
		t.Fatalf("Cursor allocated %v times", allocations)
	}
}

func TestWideExtentOracle(t *testing.T) {
	rng := rand.New(rand.NewSource(0x22b))
	inputs := [][2]int64{
		{0, math.MaxInt64},
		{1, math.MaxInt64},
		{math.MaxInt64 - 7, 1},
		{math.MaxInt64 - 8, 2},
		{32761, math.MaxInt64 - 32761},
	}
	for range 4096 {
		inputs = append(inputs, [2]int64{rng.Int63(), rng.Int63()})
	}
	for _, input := range inputs {
		wantEnd, ok := bigReferenceEnd(input[0], input[1])
		plan, err := New(input[0], input[1])
		if ok {
			if err != nil || plan.End() != wantEnd {
				t.Fatalf("New(%d,%d)=(%d,%v), wide end=%d", input[0], input[1], plan.End(), err, wantEnd)
			}
		} else if !errors.Is(err, ErrExtentOverflow) || plan.End() != 0 {
			t.Fatalf("New(%d,%d)=(%d,%v), want extent overflow", input[0], input[1], plan.End(), err)
		}
	}
}

func FuzzPlanBoundaries(f *testing.F) {
	f.Add(int64(0), int64(0))
	f.Add(int64(32761), int64(1))
	f.Add(int64(-1), int64(1))
	f.Add(int64(math.MaxInt64-7), int64(1))
	f.Fuzz(func(t *testing.T, offset, length int64) {
		plan, err := New(offset, length)
		if err != nil {
			if plan.End() != 0 {
				t.Fatalf("refusal exposed end %d: %v", plan.End(), err)
			}
			return
		}
		if offset < 0 || length < 0 || plan.End() < offset {
			t.Fatalf("invalid accepted plan: offset=%d length=%d end=%d", offset, length, plan.End())
		}
		cursor := plan.Cursor()
		fragment, ok := cursor.Next()
		if !ok || fragment.Offset < offset || fragment.PayloadLength < 0 {
			t.Fatalf("invalid first instruction: %+v", fragment)
		}
	})
}

func collect(cursor Cursor) []Fragment {
	var fragments []Fragment
	for {
		fragment, ok := cursor.Next()
		if !ok {
			return fragments
		}
		fragments = append(fragments, fragment)
	}
}

func referenceWalk(offset, length int64) ([]Fragment, int64) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	const header = int64(storageleveldblogfragment.HeaderBytes)
	const capacity = int64(storageleveldblogfragment.MaxPayloadBytes)
	fragments := make([]Fragment, 0, 4)
	remaining := length
	payloadOffset := int64(0)
	first := true
	for {
		paddingOffset := offset
		padding := int64(0)
		space := block - offset%block
		if space < header {
			padding = space
			offset += space
			space = block
		}
		available := space - header
		fragment := Fragment{PaddingOffset: paddingOffset, PaddingBytes: padding, Offset: offset, PayloadOffset: payloadOffset}
		if length == 0 {
			fragment.Type = storageleveldblogfragment.Full
			fragment.PayloadLength = 0
			fragments = append(fragments, fragment)
			return fragments, offset + header
		}
		if first && remaining <= available {
			fragment.Type = storageleveldblogfragment.Full
			fragment.PayloadLength = remaining
			fragments = append(fragments, fragment)
			return fragments, offset + header + remaining
		}
		if first {
			fragment.Type = storageleveldblogfragment.First
			fragment.PayloadLength = available
		} else if remaining <= capacity {
			fragment.Type = storageleveldblogfragment.Last
			fragment.PayloadLength = remaining
		} else {
			fragment.Type = storageleveldblogfragment.Middle
			fragment.PayloadLength = capacity
		}
		fragments = append(fragments, fragment)
		remaining -= fragment.PayloadLength
		payloadOffset += fragment.PayloadLength
		offset += space
		first = false
		if fragment.Type == storageleveldblogfragment.Last {
			return fragments, offset - space + header + fragment.PayloadLength
		}
	}
}

func replayPlan(t *testing.T, start, length int64, plan Plan, fragments []Fragment) {
	t.Helper()
	storage := make([]byte, int(plan.End()-start))
	logical := make([]byte, int(length))
	for i := range logical {
		logical[i] = byte((i*17 + 3) % 251)
	}
	for _, instruction := range fragments {
		if instruction.PaddingBytes > 0 {
			begin := instruction.PaddingOffset - start
			end := begin + instruction.PaddingBytes
			if begin < 0 || end > int64(len(storage)) || !bytes.Equal(storage[int(begin):int(end)], make([]byte, int(instruction.PaddingBytes))) {
				t.Fatalf("invalid zero padding instruction %+v", instruction)
			}
		}
		payload := logical[int(instruction.PayloadOffset):int(instruction.PayloadOffset+instruction.PayloadLength)]
		frame, err := storageleveldblogfragment.Encode(instruction.Offset%storageleveldblogfragment.BlockBytes, instruction.Type, payload)
		if err != nil {
			t.Fatalf("Encode step %+v: %v", instruction, err)
		}
		begin := instruction.Offset - start
		copy(storage[int(begin):], frame)
		decoded, consumed, err := storageleveldblogfragment.Decode(instruction.Offset%storageleveldblogfragment.BlockBytes, frame)
		if err != nil || consumed != len(frame) || decoded.Type != instruction.Type || !bytes.Equal(decoded.Payload, payload) {
			t.Fatalf("physical replay %+v = (%+v,%d,%v)", instruction, decoded, consumed, err)
		}
	}
	if int64(len(storage)) != plan.End()-start {
		t.Fatal("replay allocation width disagrees with plan end")
	}
}

func bigReferenceEnd(offset, length int64) (int64, bool) {
	if offset < 0 || length < 0 {
		return 0, false
	}
	const block = int64(storageleveldblogfragment.BlockBytes)
	const header = int64(storageleveldblogfragment.HeaderBytes)
	const maxPayload = int64(storageleveldblogfragment.MaxPayloadBytes)
	bigOffset := big.NewInt(offset)
	bigLength := big.NewInt(length)
	remainder := new(big.Int).Mod(bigOffset, big.NewInt(block)).Int64()
	space := block - remainder
	padding := int64(0)
	if space < header {
		padding = space
		bigOffset.Add(bigOffset, big.NewInt(padding))
		space = block
	}
	capacity := space - header
	if length == 0 || length <= capacity {
		end := new(big.Int).Add(bigOffset, big.NewInt(header+length))
		return end.Int64(), end.IsInt64()
	}
	remaining := new(big.Int).Sub(bigLength, big.NewInt(capacity))
	boundary := new(big.Int).Add(bigOffset, big.NewInt(space))
	fullBeforeLast := new(big.Int).Sub(new(big.Int).Set(remaining), big.NewInt(1))
	fullBeforeLast.Div(fullBeforeLast, big.NewInt(maxPayload))
	lastPayload := new(big.Int).Sub(remaining, new(big.Int).Mul(new(big.Int).Set(fullBeforeLast), big.NewInt(maxPayload)))
	suffix := new(big.Int).Mul(new(big.Int).Set(fullBeforeLast), big.NewInt(block))
	suffix.Add(suffix, new(big.Int).Add(big.NewInt(header), lastPayload))
	end := new(big.Int).Add(boundary, suffix)
	return end.Int64(), end.IsInt64()
}

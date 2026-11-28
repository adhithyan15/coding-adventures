package storagebplusinternalinsert

import (
	"bytes"
	"errors"
	"math/rand"
	"reflect"
	"sort"
	"testing"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

func TestPlanInsertPromotesSeparatorAndPartitionsRoutes(t *testing.T) {
	page := mustPage(t, 64, storagebplusinternalpage.Internal{
		LeftPage:   10,
		Separators: []storagebplusinternalpage.Separator{{Key: []byte("a1234567"), RightPage: 20}},
	})
	key := []byte{0xff}
	originalPage := append([]byte(nil), page...)
	originalKey := append([]byte(nil), key...)
	plan, err := PlanInsert(page, key, 30)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(plan.Separator, []byte("a1234567")) || plan.Right == nil {
		t.Fatalf("plan did not expose a split and its promoted key: %+v", plan)
	}
	left, err := storagebplusinternalpage.Decode(plan.Left)
	if err != nil || left.LeftPage != 10 || len(left.Separators) != 0 {
		t.Fatalf("left unary child=%+v err=%v", left, err)
	}
	right, err := storagebplusinternalpage.Decode(plan.Right)
	if err != nil || right.LeftPage != 20 || len(right.Separators) != 1 || !bytes.Equal(right.Separators[0].Key, key) || right.Separators[0].RightPage != 30 {
		t.Fatalf("right routes=%+v err=%v", right, err)
	}
	if !bytes.Equal(page, originalPage) || !bytes.Equal(key, originalKey) {
		t.Fatal("PlanInsert modified caller-owned input")
	}
	plan.Left[0] ^= 0xff
	plan.Right[0] ^= 0xff
	plan.Separator[0] ^= 0xff
	again, err := PlanInsert(page, key, 30)
	if err != nil || !bytes.Equal(again.Separator, []byte("a1234567")) {
		t.Fatalf("mutating the returned plan changed a later plan: %+v, %v", again, err)
	}
}

func TestPlanInsertTieChoosesSmallestOrdinalAndAllowsRightUnary(t *testing.T) {
	page := mustPage(t, 64, storagebplusinternalpage.Internal{
		LeftPage:   3,
		Separators: []storagebplusinternalpage.Separator{{Key: []byte{}, RightPage: 7}},
	})
	plan, err := PlanInsert(page, []byte{0x01, 2, 3, 4, 5, 6, 7, 8}, 9)
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusinternalpage.Decode(plan.Left)
	if err != nil || len(left.Separators) != 1 || len(left.Separators[0].Key) != 0 {
		t.Fatalf("left side=%+v err=%v", left, err)
	}
	right, err := storagebplusinternalpage.Decode(plan.Right)
	if err != nil || right.LeftPage != 9 || len(right.Separators) != 0 {
		t.Fatalf("right unary side=%+v err=%v", right, err)
	}
	if !bytes.Equal(plan.Separator, []byte{0x01, 2, 3, 4, 5, 6, 7, 8}) {
		t.Fatalf("promoted key=%v", plan.Separator)
	}

	tied := mustPage(t, 64, storagebplusinternalpage.Internal{LeftPage: 1, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 2}}})
	tiePlan, err := PlanInsert(tied, []byte("t"), 3)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(tiePlan.Separator, []byte("m")) {
		t.Fatalf("equal-cost promotions did not keep the smallest ordinal: %q", tiePlan.Separator)
	}
}

func TestPlanInsertFitsOrReturnsTypedOverflowAndChildErrors(t *testing.T) {
	base := mustPage(t, 128, storagebplusinternalpage.Internal{LeftPage: 4, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 8}}})
	fitting, err := PlanInsert(base, []byte("a"), 9)
	if err != nil {
		t.Fatal(err)
	}
	inserted, err := Insert(base, []byte("a"), 9)
	if err != nil || !bytes.Equal(fitting.Left, inserted) || fitting.Right != nil || fitting.Separator != nil {
		t.Fatalf("fitting insertion plan=%+v insert=%x err=%v", fitting, inserted, err)
	}

	full := mustPage(t, 56, storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: nil, RightPage: 3}}})
	noSplit, err := PlanInsert(full, []byte{1}, 4)
	if !errors.Is(err, ErrNoInternalSplit) || !reflect.DeepEqual(noSplit, Plan{}) {
		t.Fatalf("infeasible overflow=(%+v,%v)", noSplit, err)
	}
	badChild, err := PlanInsert(full, []byte{1}, -1)
	if !errors.Is(err, storagebplusinternalpage.ErrChildPage) || !reflect.DeepEqual(badChild, Plan{}) {
		t.Fatalf("overflow child error=(%+v,%v)", badChild, err)
	}
	duplicate, err := PlanInsert(full, nil, -1)
	if !errors.Is(err, ErrDuplicateSeparator) || !reflect.DeepEqual(duplicate, Plan{}) {
		t.Fatalf("duplicate should precede child validation=(%+v,%v)", duplicate, err)
	}
}

func TestPlanInsertPreservesNonOverflowEncoderError(t *testing.T) {
	page := mustPage(t, 96, storagebplusinternalpage.Internal{
		LeftPage:   4,
		Separators: []storagebplusinternalpage.Separator{{Key: []byte("a"), RightPage: 8}},
	})
	plan, err := PlanInsert(page, []byte("b"), -1)
	if !errors.Is(err, storagebplusinternalpage.ErrChildPage) || !reflect.DeepEqual(plan, Plan{}) {
		t.Fatalf("fitting insertion must preserve the encoder child error: plan=%+v err=%v", plan, err)
	}
}

func TestPlanInsertRefusalPreservesCodecErrorsAndZeroPlan(t *testing.T) {
	bad := []byte("not a page")
	got, err := PlanInsert(bad, []byte("x"), -1)
	if err == nil || got.Left != nil || got.Right != nil || got.Separator != nil {
		t.Fatalf("decode refusal was not preserved: %+v %v", got, err)
	}
	page := mustPage(t, 56, storagebplusinternalpage.Internal{LeftPage: 1})
	got, err = PlanInsert(page, []byte("x"), 2)
	if !errors.Is(err, storageslottedpage.ErrPageFull) && !errors.Is(err, ErrNoInternalSplit) {
		t.Fatalf("unexpected overflow classification: %+v %v", got, err)
	}
}

func TestPlanInsertFinitePartitionModel(t *testing.T) {
	keys := [][]byte{
		nil,
		{0},
		{0, 0},
		{0, 1},
		{1},
		{2},
		{0x40, 0, 0, 0},
		{0x80},
		{0xff},
		bytes.Repeat([]byte{0x31}, 12),
		bytes.Repeat([]byte{0x71}, 28),
	}
	sort.Slice(keys, func(i, j int) bool { return bytes.Compare(keys[i], keys[j]) < 0 })
	widths := []int64{56, 57, 64, 72, 96, 128, 192, 256}
	cases, fits, splits, refusals := 0, 0, 0, 0
	for mask := 0; mask < 1<<len(keys); mask++ {
		count := bitsOnesCount(mask)
		if count > 4 {
			continue
		}
		base := storagebplusinternalpage.Internal{LeftPage: 17}
		for ordinal, key := range keys {
			if mask&(1<<ordinal) != 0 {
				base.Separators = append(base.Separators, storagebplusinternalpage.Separator{Key: key, RightPage: int64(100 + ordinal)})
			}
		}
		for _, width := range widths {
			page, encodeErr := storagebplusinternalpage.Encode(width, base)
			if encodeErr != nil {
				continue
			}
			for keyOrdinal, key := range keys {
				if containsKey(base.Separators, key) {
					continue
				}
				cases++
				inputPage := append([]byte(nil), page...)
				inputKey := append([]byte(nil), key...)
				checkPlanAgainstModel(t, width, base, page, key, int64(500+keyOrdinal))
				if !bytes.Equal(inputPage, page) || !bytes.Equal(inputKey, key) {
					t.Fatal("finite model call mutated caller input")
				}
				inserted, insertErr := Insert(page, key, int64(500+keyOrdinal))
				if insertErr == nil {
					fits++
				} else if errors.Is(insertErr, storageslottedpage.ErrPageFull) {
					if _, ok := brutePromotion(width, insertModel(base, key, int64(500+keyOrdinal))); ok {
						splits++
					} else {
						refusals++
					}
				} else {
					t.Fatalf("Insert error outside expected finite partition: %v %x", insertErr, inserted)
				}
			}
		}
	}
	t.Logf("finite partition model: %d calls, %d fitting insertions, %d split plans, %d no-split refusals", cases, fits, splits, refusals)
	if cases < 1000 || splits == 0 || refusals == 0 {
		t.Fatalf("finite grid did not cover enough outcomes: calls=%d split=%d refusal=%d", cases, splits, refusals)
	}
}

func checkPlanAgainstModel(t *testing.T, width int64, base storagebplusinternalpage.Internal, page, key []byte, rightPage int64) {
	t.Helper()
	insertedPage, insertErr := Insert(page, key, rightPage)
	plan, planErr := PlanInsert(page, key, rightPage)
	if insertErr == nil {
		if planErr != nil || !bytes.Equal(plan.Left, insertedPage) || plan.Right != nil || plan.Separator != nil {
			t.Fatalf("fitting PlanInsert=%+v,%v Insert=%x,%v", plan, planErr, insertedPage, insertErr)
		}
		return
	}
	if !errors.Is(insertErr, storageslottedpage.ErrPageFull) {
		if planErr == nil || !errors.Is(planErr, insertErr) || !reflect.DeepEqual(plan, Plan{}) {
			t.Fatalf("non-overflow error changed: Plan=(%+v,%v) Insert=%v", plan, planErr, insertErr)
		}
		return
	}

	ordered := insertModel(base, key, rightPage)
	ordinal, feasible := brutePromotion(width, ordered)
	if !feasible {
		if !errors.Is(planErr, ErrNoInternalSplit) || !reflect.DeepEqual(plan, Plan{}) {
			t.Fatalf("no feasible split=(%+v,%v) want ErrNoInternalSplit", plan, planErr)
		}
		return
	}
	if planErr != nil {
		t.Fatalf("feasible split refused: %+v %v", plan, planErr)
	}
	wantLeft := storagebplusinternalpage.Internal{LeftPage: ordered.LeftPage, Separators: ordered.Separators[:ordinal]}
	wantRight := storagebplusinternalpage.Internal{LeftPage: ordered.Separators[ordinal].RightPage, Separators: ordered.Separators[ordinal+1:]}
	leftBytes, err := storagebplusinternalpage.Encode(width, wantLeft)
	if err != nil {
		t.Fatal(err)
	}
	rightBytes, err := storagebplusinternalpage.Encode(width, wantRight)
	if err != nil {
		t.Fatal(err)
	}
	promoted := ordered.Separators[ordinal]
	if !bytes.Equal(plan.Left, leftBytes) || !bytes.Equal(plan.Right, rightBytes) || !bytes.Equal(plan.Separator, promoted.Key) {
		t.Fatalf("partition mismatch: ordinal=%d got=%+v want left=%x right=%x separator=%x", ordinal, plan, leftBytes, rightBytes, promoted.Key)
	}
	left, err := storagebplusinternalpage.Decode(plan.Left)
	if err != nil || !equalInternal(left, wantLeft) {
		t.Fatalf("decoded left=%+v err=%v want=%+v", left, err, wantLeft)
	}
	right, err := storagebplusinternalpage.Decode(plan.Right)
	if err != nil || !equalInternal(right, wantRight) {
		t.Fatalf("decoded right=%+v err=%v want=%+v", right, err, wantRight)
	}
	if containsKey(left.Separators, promoted.Key) || containsKey(right.Separators, promoted.Key) {
		t.Fatalf("promoted key remains in a child: %x", promoted.Key)
	}
	queries := append([][]byte{nil, {}, {0}, {0x7f}, {0xff}}, keyPoolFrom(ordered.Separators)...)
	for _, query := range queries {
		wantChild := route(ordered, query)
		if bytes.Compare(query, promoted.Key) < 0 {
			if got := route(left, query); got != wantChild {
				t.Fatalf("left route(%x)=%d want %d, promoted=%x", query, got, wantChild, promoted.Key)
			}
		} else if got := route(right, query); got != wantChild {
			t.Fatalf("right route(%x)=%d want %d, promoted=%x", query, got, wantChild, promoted.Key)
		}
	}
}

func insertModel(base storagebplusinternalpage.Internal, key []byte, rightPage int64) storagebplusinternalpage.Internal {
	out := storagebplusinternalpage.Internal{LeftPage: base.LeftPage, Separators: make([]storagebplusinternalpage.Separator, 0, len(base.Separators)+1)}
	inserted := false
	for _, separator := range base.Separators {
		if !inserted && bytes.Compare(key, separator.Key) < 0 {
			out.Separators = append(out.Separators, storagebplusinternalpage.Separator{Key: append([]byte(nil), key...), RightPage: rightPage})
			inserted = true
		}
		out.Separators = append(out.Separators, storagebplusinternalpage.Separator{Key: append([]byte(nil), separator.Key...), RightPage: separator.RightPage})
	}
	if !inserted {
		out.Separators = append(out.Separators, storagebplusinternalpage.Separator{Key: append([]byte(nil), key...), RightPage: rightPage})
	}
	return out
}

func brutePromotion(width int64, node storagebplusinternalpage.Internal) (int, bool) {
	best, bestDifference := -1, int64(-1)
	for ordinal, promoted := range node.Separators {
		leftDemand := int64(36)
		for _, separator := range node.Separators[:ordinal] {
			leftDemand += int64(20 + len(separator.Key))
		}
		rightDemand := int64(36)
		for _, separator := range node.Separators[ordinal+1:] {
			rightDemand += int64(20 + len(separator.Key))
		}
		singleDemand := int64(56 + len(promoted.Key))
		if leftDemand > width || rightDemand > width || singleDemand > width {
			continue
		}
		difference := leftDemand - rightDemand
		if difference < 0 {
			difference = -difference
		}
		if best < 0 || difference < bestDifference {
			best, bestDifference = ordinal, difference
		}
	}
	return best, best >= 0
}

func containsKey(separators []storagebplusinternalpage.Separator, key []byte) bool {
	for _, separator := range separators {
		if bytes.Equal(separator.Key, key) {
			return true
		}
	}
	return false
}

func keyPoolFrom(separators []storagebplusinternalpage.Separator) [][]byte {
	result := make([][]byte, 0, len(separators))
	for _, separator := range separators {
		result = append(result, separator.Key)
	}
	return result
}

func bitsOnesCount(value int) int {
	count := 0
	for value != 0 {
		count += value & 1
		value >>= 1
	}
	return count
}

func FuzzPlanInsertAgainstPartitionModel(f *testing.F) {
	for _, seed := range []struct {
		data   []byte
		width  uint8
		insert uint8
	}{
		{nil, 0, 255},
		{[]byte{0, 1, 2, 3}, 1, 0},
		{[]byte("bplus partition seed"), 4, 200},
		{bytes.Repeat([]byte{0x55}, 32), 7, 64},
	} {
		f.Add(seed.data, seed.width, seed.insert)
	}
	f.Fuzz(func(t *testing.T, data []byte, widthByte, insertByte uint8) {
		if len(data) > 256 {
			t.Skip()
		}
		width := int64(56 + int(widthByte%9)*24)
		count := len(data) % 5
		base := storagebplusinternalpage.Internal{LeftPage: int64(widthByte) + 1}
		for index := 0; index < count; index++ {
			key := []byte{byte(16 + index*40)}
			start := index * 3
			for offset := 0; offset < 3 && start+offset < len(data); offset++ {
				key = append(key, data[start+offset])
			}
			base.Separators = append(base.Separators, storagebplusinternalpage.Separator{Key: key, RightPage: int64(500 + index)})
		}
		page, err := storagebplusinternalpage.Encode(width, base)
		if err != nil {
			t.Skip()
		}
		insertKey := []byte{insertByte}
		if len(data) > 0 {
			insertKey = append(insertKey, data[:min(len(data), 16)]...)
		}
		checkPlanAgainstModel(t, width, base, page, insertKey, 1000+int64(insertByte))
	})
}

func TestSeededSplitPlansMatchExplicitModel(t *testing.T) {
	rng := rand.New(rand.NewSource(1307))
	widths := []int64{56, 64, 80, 128, 256, 512}
	for index := 0; index < 5000; index++ {
		width := widths[rng.Intn(len(widths))]
		count := rng.Intn(6)
		base := storagebplusinternalpage.Internal{LeftPage: int64(index + 1)}
		for ordinal := 0; ordinal < count; ordinal++ {
			key := make([]byte, rng.Intn(20))
			for i := range key {
				key[i] = byte(ordinal*40 + i + 1)
			}
			base.Separators = append(base.Separators, storagebplusinternalpage.Separator{Key: key, RightPage: int64(index + ordinal + 10000)})
		}
		page, err := storagebplusinternalpage.Encode(width, base)
		if err != nil {
			continue
		}
		key := []byte{byte(rng.Intn(255) + 1), byte(index)}
		if containsKey(base.Separators, key) {
			continue
		}
		checkPlanAgainstModel(t, width, base, page, key, int64(index+20000))
	}
}

package skiplist

import (
	"slices"
	"testing"
)

func TestSkipListBasicOperations(t *testing.T) {
	list := New(func(a, b int) bool { return a < b })
	if !list.Insert(5) || !list.Insert(2) || !list.Insert(8) || list.Insert(5) {
		t.Fatal("unexpected insert behavior")
	}
	if !list.Contains(2) || list.Len() != 3 {
		t.Fatalf("unexpected state: contains(2)=%v len=%d", list.Contains(2), list.Len())
	}
	if got := list.ToSlice(); len(got) != 3 || got[0] != 2 || got[2] != 8 {
		t.Fatalf("unexpected order: %v", got)
	}
	if got, ok := list.KthSmallest(2); !ok || got != 5 {
		t.Fatalf("expected kth=5, got %v %v", got, ok)
	}
	if rank := list.Rank(6); rank != 2 {
		t.Fatalf("expected rank 2, got %d", rank)
	}
	if !list.Delete(5) || list.Contains(5) {
		t.Fatal("delete failed")
	}
}

func TestExistingReadAndCloneMethodsRemainOrdered(t *testing.T) {
	var nilList *SkipList[int]
	if nilList.Len() != 0 || nilList.Size() != 0 || !nilList.IsEmpty() || nilList.Clone() != nil || nilList.ToSlice() != nil {
		t.Fatal("nil receiver did not preserve empty read behavior")
	}
	if _, ok := nilList.Min(); ok {
		t.Fatal("nil Min unexpectedly found a value")
	}
	if _, ok := nilList.Max(); ok {
		t.Fatal("nil Max unexpectedly found a value")
	}

	list := New(func(a, b int) bool { return a < b })
	if _, ok := list.Min(); ok {
		t.Fatal("empty Min unexpectedly found a value")
	}
	if _, ok := list.Max(); ok {
		t.Fatal("empty Max unexpectedly found a value")
	}
	if !list.IsEmpty() || list.Size() != 0 {
		t.Fatal("new list should be empty")
	}
	for _, value := range []int{4, 1, 7, 3} {
		list.Insert(value)
	}
	if list.IsEmpty() || list.Size() != 4 || list.Len() != 4 || !list.Contains(3) || list.Contains(8) {
		t.Fatal("unexpected list size or membership")
	}
	if rank := list.Rank(4); rank != 2 {
		t.Fatalf("Rank(4) = %d, want 2", rank)
	}
	if got, ok := list.KthSmallest(2); !ok || got != 3 {
		t.Fatalf("KthSmallest(2) = %d, %v, want 3, true", got, ok)
	}
	for _, k := range []int{0, 5} {
		if got, ok := list.KthSmallest(k); ok || got != 0 {
			t.Errorf("KthSmallest(%d) = %d, %v, want zero/false", k, got, ok)
		}
	}
	if got, ok := list.Min(); !ok || got != 1 {
		t.Fatalf("Min() = %d, %v, want 1, true", got, ok)
	}
	if got, ok := list.Max(); !ok || got != 7 {
		t.Fatalf("Max() = %d, %v, want 7, true", got, ok)
	}
	if got, want := list.Range(3, 7, true), []int{3, 4, 7}; !slices.Equal(got, want) {
		t.Fatalf("inclusive Range = %v, want %v", got, want)
	}
	if got, want := list.Range(2, 5, false), []int{3, 4}; !slices.Equal(got, want) {
		t.Fatalf("exclusive Range = %v, want %v", got, want)
	}
	if !list.Equal(4, 4) || list.Equal(4, 5) {
		t.Fatal("Equal returned an unexpected result")
	}

	clone := list.Clone()
	if !slices.Equal(clone.ToSlice(), list.ToSlice()) {
		t.Fatalf("clone contents = %v, want %v", clone.ToSlice(), list.ToSlice())
	}
	clone.Delete(4)
	clone.Insert(8)
	if got, want := list.ToSlice(), []int{1, 3, 4, 7}; !slices.Equal(got, want) {
		t.Fatalf("mutating clone changed original: %v", got)
	}
	if got, want := clone.ToSlice(), []int{1, 3, 7, 8}; !slices.Equal(got, want) {
		t.Fatalf("unexpected clone after mutation: %v, want %v", got, want)
	}
}

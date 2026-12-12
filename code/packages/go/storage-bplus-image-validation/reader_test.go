package storagebplusimagevalidation

import (
	"errors"
	"reflect"
	"testing"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

func TestValidateReachableUsesLeftToRightDFSAndMatchesMap(t *testing.T) {
	tree := validSmallTree(t)
	var calls []int64
	got, err := ValidateReachable(tree.catalogID, tree.catalog, func(id int64) ([]byte, error) {
		calls = append(calls, id)
		return tree.pages[id], nil
	})
	if err != nil || got != tree.report {
		t.Fatalf("reader validation=(%+v,%v), want %+v", got, err, tree.report)
	}
	if want := []int64{2, 0, 1, 4}; !reflect.DeepEqual(calls, want) {
		t.Fatalf("reader calls=%v, want exact DFS %v", calls, want)
	}
	mapResult, mapErr := Validate(tree.catalogID, tree.catalog, tree.pages)
	if mapErr != nil || mapResult != got {
		t.Fatalf("map result=(%+v,%v), reader=(%+v,%v)", mapResult, mapErr, got, err)
	}
}

func TestValidateReachablePreservesEachFirstReaderError(t *testing.T) {
	tree := validSmallTree(t)
	for failedAt, id := range []int64{2, 0, 1, 4} {
		t.Run(string(rune('0'+failedAt)), func(t *testing.T) {
			wantErr := errors.New("reader failure")
			var calls []int64
			got, err := ValidateReachable(tree.catalogID, tree.catalog, func(current int64) ([]byte, error) {
				calls = append(calls, current)
				if current == id {
					return nil, wantErr
				}
				return tree.pages[current], nil
			})
			wantCalls := []int64{2, 0, 1, 4}[:failedAt+1]
			if got != (Report{}) || err != wantErr || !reflect.DeepEqual(calls, wantCalls) {
				t.Fatalf("failure at %d: report=%+v err=%v calls=%v, want zero, exact error, %v", id, got, err, calls, wantCalls)
			}
		})
	}
}

func TestValidateReachableCatalogAndMalformedAncestorStopBeforeRead(t *testing.T) {
	blank := make([]byte, imageWidth)
	if got, err := ValidateReachable(0, blank, nil); err != nil || got != (Report{}) {
		t.Fatalf("vacant catalog with nil reader=(%+v,%v)", got, err)
	}
	if got, err := ValidateReachable(0, make([]byte, 31), nil); !errors.Is(err, storagebplusrootpage.ErrRootWidth) || got != (Report{}) {
		t.Fatalf("catalog decode must precede reader check: (%+v,%v)", got, err)
	}
	if got, err := ValidateReachable(-1, blank, nil); !errors.Is(err, ErrTreePageID) || got != (Report{}) {
		t.Fatalf("catalog ID must precede nil-reader check: (%+v,%v)", got, err)
	}
	tree := validSmallTree(t)
	badRoot := mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0})
	badRoot[0] = 'X'
	calls := 0
	got, err := ValidateReachable(tree.catalogID, tree.catalog, func(id int64) ([]byte, error) {
		calls++
		if id != tree.report.RootID {
			t.Fatalf("malformed ancestor read child %d", id)
		}
		return badRoot, nil
	})
	if got != (Report{}) || !errors.Is(err, storageslottedpage.ErrPageMagic) || calls != 1 {
		t.Fatalf("malformed ancestor=(%+v,%v), calls=%d", got, err, calls)
	}
	if got, err := ValidateReachable(tree.catalogID, tree.catalog, nil); !errors.Is(err, ErrTreeReader) || got != (Report{}) {
		t.Fatalf("nonvacant nil reader=(%+v,%v)", got, err)
	}
}

func TestValidateReachableDoesNotReadPastAliasOrLeafTail(t *testing.T) {
	t.Run("alias", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[2] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: []storagebplusinternalpage.Separator{{Key: []byte("b"), RightPage: 0}}})
		var calls []int64
		got, err := ValidateReachable(tree.catalogID, tree.catalog, func(id int64) ([]byte, error) {
			calls = append(calls, id)
			return tree.pages[id], nil
		})
		if got != (Report{}) || !errors.Is(err, ErrTreeAlias) || !reflect.DeepEqual(calls, []int64{2, 0}) {
			t.Fatalf("alias report=%+v err=%v calls=%v", got, err, calls)
		}
	})
	t.Run("leaf tail", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[4] = mustLeafPage(t, 777, leafEntry("d"))
		var calls []int64
		got, err := ValidateReachable(tree.catalogID, tree.catalog, func(id int64) ([]byte, error) {
			calls = append(calls, id)
			return tree.pages[id], nil
		})
		if got != (Report{}) || !errors.Is(err, ErrTreeLeafLink) || !reflect.DeepEqual(calls, []int64{2, 0, 1, 4}) {
			t.Fatalf("tail report=%+v err=%v calls=%v", got, err, calls)
		}
	})
}

func TestReaderAliasMutantWitness(t *testing.T) {
	tree := validSmallTree(t)
	tree.pages[2] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: []storagebplusinternalpage.Separator{{Key: []byte("b"), RightPage: 0}}})
	var calls []int64
	got, err := ValidateReachable(tree.catalogID, tree.catalog, func(id int64) ([]byte, error) {
		calls = append(calls, id)
		return tree.pages[id], nil
	})
	if got != (Report{}) || !errors.Is(err, ErrTreeAlias) || !reflect.DeepEqual(calls, []int64{2, 0}) {
		t.Fatalf("reader alias callback witness: report=%+v err=%v calls=%v", got, err, calls)
	}
}

func TestReaderErrorMutantWitness(t *testing.T) {
	tree := validSmallTree(t)
	wantErr := errors.New("reader identity witness")
	var calls []int64
	got, err := ValidateReachable(tree.catalogID, tree.catalog, func(id int64) ([]byte, error) {
		calls = append(calls, id)
		if id == 0 {
			return nil, wantErr
		}
		return tree.pages[id], nil
	})
	if got != (Report{}) || err != wantErr || !reflect.DeepEqual(calls, []int64{2, 0}) {
		t.Fatalf("reader error identity witness: report=%+v err=%v calls=%v", got, err, calls)
	}
}

func TestValidateReachableDepthBoundaryDoesNotReadSixtyFifthPage(t *testing.T) {
	var calls []int64
	got, err := ValidateReachable(100, mustRoot(t, 1), func(id int64) ([]byte, error) {
		calls = append(calls, id)
		if id < maxTreePages {
			return mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: id + 1}), nil
		}
		return mustLeafPage(t, storagebplusleafpage.NoNextPage), nil
	})
	if got != (Report{RootID: 1, Height: maxTreePages, Pages: maxTreePages, Leaves: 1}) || err != nil || len(calls) != maxTreePages {
		t.Fatalf("64-page result=(%+v,%v), calls=%d", got, err, len(calls))
	}
	calls = nil
	got, err = ValidateReachable(100, mustRoot(t, 1), func(id int64) ([]byte, error) {
		calls = append(calls, id)
		return mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: id + 1}), nil
	})
	if got != (Report{}) || !errors.Is(err, ErrTreeDepth) || len(calls) != maxTreePages {
		t.Fatalf("65-page refusal=(%+v,%v), calls=%d", got, err, len(calls))
	}
}

package storagepageretirementimage

import (
	"bytes"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcell "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
)

const maxPortable = uint64(9_007_199_254_740_991)

func dataLayout() storagepagelayout.Layout {
	return storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 512, BytesPerBlock: 8}, FirstBlock: 7, PageCount: 40, BlocksPerPage: 7}
}

func pageRanges() (storagepageownershipplacement.PageRange, storagepageownershipplacement.PageRange) {
	return storagepageownershipplacement.PageRange{First: 10, Count: 5}, storagepageownershipplacement.PageRange{First: 0, Count: 5}
}

func TestPrepareEncodesRetiredStateAtMappedCellWithManagedIdentity(t *testing.T) {
	data := dataLayout()
	managed, cells := pageRanges()
	pageID := int64(12)
	current := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 4}
	got, err := Prepare(data, managed, cells, pageID, current, 4, 7, 12)
	wantState := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 4, Epoch: 7, CommitLSN: 12}
	if err != nil || got.State != wantState || got.Image.PageID != 2 || len(got.Image.Image) != 56 {
		t.Fatalf("prepared retirement=(%+v,%v)", got, err)
	}
	decoded, err := storagepageownershipcell.DecodePage(got.Image.Image, pageID)
	if err != nil || decoded != wantState {
		t.Fatalf("image does not carry managed identity/state: %+v %v", decoded, err)
	}
	if _, err := storagepageownershipcell.DecodePage(got.Image.Image, got.Image.PageID); err != storagepageownershipcell.ErrCellPageID {
		t.Fatalf("frame accepted cell ID as managed ID: %v", err)
	}
	original := bytes.Clone(got.Image.Image)
	got.Image.Image[0] ^= 0xff
	again, err := Prepare(data, managed, cells, pageID, current, 4, 7, 12)
	if err != nil || !bytes.Equal(again.Image.Image, original) {
		t.Fatal("returned image mutated a later detached preparation")
	}
}

func TestPrepareMappedCellZeroAndPortableBoundary(t *testing.T) {
	data := dataLayout()
	managed := storagepageownershipplacement.PageRange{First: 5, Count: 2}
	cells := storagepageownershipplacement.PageRange{First: 0, Count: 2}
	current := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: maxPortable}
	got, err := Prepare(data, managed, cells, 5, current, maxPortable, maxPortable, maxPortable)
	want := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: maxPortable, Epoch: maxPortable, CommitLSN: maxPortable}
	if err != nil || got.Image.PageID != 0 || got.State != want {
		t.Fatalf("maximum boundary/cell zero=(%+v,%v)", got, err)
	}
	decoded, err := storagepageownershipcell.DecodePage(got.Image.Image, 5)
	if err != nil || decoded != want {
		t.Fatalf("cell-zero frame=(%+v,%v)", decoded, err)
	}
}

func TestPreparePreservesFirstPlacementAndLifecycleErrors(t *testing.T) {
	data := dataLayout()
	managed, cells := pageRanges()
	valid := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 2}
	for _, tc := range []struct {
		name                      string
		page                      int64
		state                     storagepagelifecycle.State
		generation, epoch, commit uint64
		want                      error
	}{
		{"placement_before_bad_state", 99, storagepagelifecycle.State{Phase: 99}, 1, 1, 1, storagepageownershipplacement.ErrManagedPage},
		{"stale_generation", 12, valid, 1, 1, 1, storagepagelifecycle.ErrGeneration},
		{"wrong_phase", 12, storagepagelifecycle.State{Phase: storagepagelifecycle.Reserved, Generation: 2}, 2, 1, 1, storagepagelifecycle.ErrTransition},
		{"zero_epoch", 12, valid, 2, 0, 1, storagepagelifecycle.ErrBoundary},
		{"zero_commit_rank", 12, valid, 2, 1, 0, storagepagelifecycle.ErrBoundary},
		{"portable_overflow", 12, valid, 2, maxPortable + 1, 1, storagepagelifecycle.ErrBoundary},
		{"invalid_state", 12, storagepagelifecycle.State{Phase: 99}, 1, 1, 1, storagepagelifecycle.ErrState},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Prepare(data, managed, cells, tc.page, tc.state, tc.generation, tc.epoch, tc.commit)
			if err != tc.want || !reflect.DeepEqual(got, Plan{}) {
				t.Fatalf("refusal=(%+v,%v), want %v", got, err, tc.want)
			}
		})
	}
}

func TestPreparePreservesPlacementRangeAndAliasErrors(t *testing.T) {
	data := dataLayout()
	valid := storagepageownershipplacement.PageRange{First: 10, Count: 5}
	cells := storagepageownershipplacement.PageRange{First: 0, Count: 5}
	state := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 1}
	for _, tc := range []struct {
		name           string
		managed, cells storagepageownershipplacement.PageRange
		want           error
	}{
		{"managed_range", storagepageownershipplacement.PageRange{First: -1, Count: 1}, cells, storagepageownershipplacement.ErrManagedRange},
		{"cell_range", valid, storagepageownershipplacement.PageRange{First: 39, Count: 2}, storagepageownershipplacement.ErrCellRange},
		{"unequal_count", valid, storagepageownershipplacement.PageRange{First: 0, Count: 4}, storagepageownershipplacement.ErrCount},
		{"overlapping_alias", valid, storagepageownershipplacement.PageRange{First: 12, Count: 5}, storagepageownershipplacement.ErrOverlap},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Prepare(data, tc.managed, tc.cells, 12, state, 1, 1, 1)
			if err != tc.want || !reflect.DeepEqual(got, Plan{}) {
				t.Fatalf("placement refusal=(%+v,%v), want %v", got, err, tc.want)
			}
		})
	}
}

func TestPrepareRejectsStaleGenerationBeforeEncoding(t *testing.T) {
	data := dataLayout()
	managed, cells := pageRanges()
	current := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 2}
	got, err := Prepare(data, managed, cells, 12, current, 1, 1, 1)
	if err != storagepagelifecycle.ErrGeneration || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("stale generation refusal=(%+v,%v)", got, err)
	}
}

func TestPrepareReturnsPageWidthRefusalAfterLifecycleAdmission(t *testing.T) {
	data := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 32, BytesPerBlock: 8}, FirstBlock: 0, PageCount: 4, BlocksPerPage: 1}
	managed := storagepageownershipplacement.PageRange{First: 0, Count: 1}
	cells := storagepageownershipplacement.PageRange{First: 2, Count: 1}
	current := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 1}
	got, err := Prepare(data, managed, cells, 0, current, 1, 1, 1)
	if err != storagepageownershipcell.ErrWidth || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("narrow page refusal=(%+v,%v)", got, err)
	}
}

func TestBoundedRetirementModel(t *testing.T) {
	data := dataLayout()
	managed, cells := pageRanges()
	for phase := storagepagelifecycle.Phase(0); phase <= storagepagelifecycle.Reusable; phase++ {
		for generation := uint64(0); generation <= 3; generation++ {
			for expected := uint64(0); expected <= 4; expected++ {
				for _, boundary := range [][2]uint64{{0, 1}, {1, 0}, {1, 1}, {maxPortable, maxPortable}, {maxPortable + 1, 1}} {
					state := storagepagelifecycle.State{Phase: phase, Generation: generation}
					if phase == storagepagelifecycle.Retired {
						state.Epoch, state.CommitLSN = 1, 1
					}
					got, err := Prepare(data, managed, cells, 12, state, expected, boundary[0], boundary[1])
					wantErr := modelRetireError(state, expected, boundary[0], boundary[1])
					if err != wantErr {
						t.Fatalf("state=%+v expected=%d boundary=%v err=%v want %v", state, expected, boundary, err, wantErr)
					}
					if err != nil {
						if !reflect.DeepEqual(got, Plan{}) {
							t.Fatalf("refusal returned plan %+v", got)
						}
						continue
					}
					want := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: generation, Epoch: boundary[0], CommitLSN: boundary[1]}
					decoded, decodeErr := storagepageownershipcell.DecodePage(got.Image.Image, 12)
					if got.State != want || got.Image.PageID != 2 || decodeErr != nil || decoded != want {
						t.Fatalf("accepted plan=%+v decoded=%+v err=%v want=%+v", got, decoded, decodeErr, want)
					}
				}
			}
		}
	}
}

func modelRetireError(state storagepagelifecycle.State, expected, epoch, commit uint64) error {
	valid := false
	switch state.Phase {
	case storagepagelifecycle.Unallocated:
		valid = state == (storagepagelifecycle.State{})
	case storagepagelifecycle.Reserved, storagepagelifecycle.Live, storagepagelifecycle.Reusable:
		valid = state.Generation > 0 && state.Generation <= maxPortable && state.Epoch == 0 && state.CommitLSN == 0
	case storagepagelifecycle.Retired:
		valid = state.Generation > 0 && state.Generation <= maxPortable && state.Epoch > 0 && state.Epoch <= maxPortable && state.CommitLSN > 0 && state.CommitLSN <= maxPortable
	}
	if !valid {
		return storagepagelifecycle.ErrState
	}
	if expected != state.Generation {
		return storagepagelifecycle.ErrGeneration
	}
	if state.Phase != storagepagelifecycle.Live {
		return storagepagelifecycle.ErrTransition
	}
	if epoch == 0 || epoch > maxPortable || commit == 0 || commit > maxPortable {
		return storagepagelifecycle.ErrBoundary
	}
	return nil
}

func FuzzPrepareRetirementImage(f *testing.F) {
	for _, raw := range [][]byte{{}, {1}, {1, 2, 3, 4}, bytes.Repeat([]byte{0xff}, 16)} {
		f.Add(raw)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 128 {
			t.Skip()
		}
		data := dataLayout()
		managed, cells := pageRanges()
		state := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 2}
		generation, epoch, commit := uint64(2), uint64(1), uint64(1)
		if len(raw) > 0 {
			generation = uint64(raw[0])
		}
		if len(raw) > 1 {
			epoch = uint64(raw[1])
		}
		if len(raw) > 2 {
			commit = uint64(raw[2])
		}
		if len(raw) > 3 {
			state.Generation = uint64(raw[3])
		}
		got, err := Prepare(data, managed, cells, 12, state, generation, epoch, commit)
		wantErr := modelRetireError(state, generation, epoch, commit)
		if err != wantErr {
			t.Fatalf("err=%v want=%v input=%v", err, wantErr, raw)
		}
		if err != nil {
			if !reflect.DeepEqual(got, Plan{}) {
				t.Fatalf("refusal returned plan %+v", got)
			}
			return
		}
		decoded, decodeErr := storagepageownershipcell.DecodePage(got.Image.Image, 12)
		if decodeErr != nil || decoded != got.State || got.Image.PageID != 2 {
			t.Fatalf("plan=%+v decode=%+v err=%v", got, decoded, decodeErr)
		}
	})
}

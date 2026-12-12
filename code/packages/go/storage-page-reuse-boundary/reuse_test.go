package storagepagereuseboundary

import (
	"encoding/binary"
	"testing"

	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
)

const modelPortableMax uint64 = 9_007_199_254_740_991

type modelOutcome struct {
	state storagepagelifecycle.State
	err   error
}

func modelPrepare(current storagepagelifecycle.State, expected uint64, record storagewalcheckpointrecord.Record) modelOutcome {
	zero := storagepagelifecycle.State{}
	validState := false
	switch current.Phase {
	case storagepagelifecycle.Unallocated:
		validState = current == zero
	case storagepagelifecycle.Reserved, storagepagelifecycle.Live, storagepagelifecycle.Reusable:
		validState = current.Generation > 0 && current.Generation <= modelPortableMax && current.Epoch == 0 && current.CommitLSN == 0
	case storagepagelifecycle.Retired:
		validState = current.Generation > 0 && current.Generation <= modelPortableMax && current.Epoch > 0 && current.Epoch <= modelPortableMax && current.CommitLSN > 0 && current.CommitLSN <= modelPortableMax
	}
	if !validState {
		return modelOutcome{err: storagepagelifecycle.ErrState}
	}
	if expected != current.Generation {
		return modelOutcome{err: storagepagelifecycle.ErrGeneration}
	}
	if current.Phase != storagepagelifecycle.Retired {
		return modelOutcome{err: storagepagelifecycle.ErrTransition}
	}
	if record.Phase != storagewalcheckpointrecord.Resetting && record.Phase != storagewalcheckpointrecord.Ready {
		return modelOutcome{err: storagewalcheckpointrecord.ErrPhase}
	}
	if record.Epoch == 0 || record.Epoch > modelPortableMax {
		return modelOutcome{err: storagewalcheckpointrecord.ErrEpoch}
	}
	if record.PreviousLSN > modelPortableMax {
		return modelOutcome{err: storagewalcheckpointrecord.ErrPreviousLSN}
	}
	if record.Phase != storagewalcheckpointrecord.Ready {
		return modelOutcome{err: ErrCheckpointResetting}
	}
	if record.Epoch <= current.Epoch {
		return modelOutcome{err: ErrRetirementEpoch}
	}
	if record.Epoch-current.Epoch == 1 && record.PreviousLSN < current.CommitLSN {
		return modelOutcome{err: ErrRetirementRank}
	}
	next := current
	next.Phase = storagepagelifecycle.Reusable
	next.Epoch, next.CommitLSN = 0, 0
	return modelOutcome{state: next}
}

func assertModel(t *testing.T, current storagepagelifecycle.State, expected uint64, record storagewalcheckpointrecord.Record) {
	t.Helper()
	want := modelPrepare(current, expected, record)
	got, err := Prepare(current, expected, record)
	if err != want.err {
		t.Fatalf("Prepare(%+v,%d,%+v) error=%v; want exact %v", current, expected, record, err, want.err)
	}
	if got != want.state {
		t.Fatalf("Prepare(%+v,%d,%+v) state=%+v; want %+v", current, expected, record, got, want.state)
	}
	if err != nil && got != (storagepagelifecycle.State{}) {
		t.Fatalf("refusal returned nonzero state: %+v", got)
	}
}

func TestPrepareLifecycleAndCheckpointPrecedence(t *testing.T) {
	retired := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 7, Epoch: 11, CommitLSN: 19}
	valid := storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 12, PreviousLSN: 19}
	t.Run("success_immediate_boundary", func(t *testing.T) {
		got, err := Prepare(retired, 7, valid)
		if err != nil || got != (storagepagelifecycle.State{Phase: storagepagelifecycle.Reusable, Generation: 7}) {
			t.Fatalf("Prepare = %+v, %v", got, err)
		}
		if retired != (storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 7, Epoch: 11, CommitLSN: 19}) {
			t.Fatal("input state changed")
		}
	})
	t.Run("success_skips_intervening_epoch_rank", func(t *testing.T) {
		later := valid
		later.Epoch, later.PreviousLSN = 15, 0
		got, err := Prepare(retired, 7, later)
		if err != nil || got != (storagepagelifecycle.State{Phase: storagepagelifecycle.Reusable, Generation: 7}) {
			t.Fatalf("later checkpoint = %+v, %v", got, err)
		}
	})
	t.Run("lifecycle_before_checkpoint", func(t *testing.T) {
		_, err := Prepare(storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 7}, 6, storagewalcheckpointrecord.Record{})
		if err != storagepagelifecycle.ErrGeneration {
			t.Fatalf("error=%v; want generation precedence", err)
		}
	})
	t.Run("lower_lifecycle_transition_before_checkpoint", func(t *testing.T) {
		_, err := Prepare(storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 7}, 7, storagewalcheckpointrecord.Record{})
		if err != storagepagelifecycle.ErrTransition {
			t.Fatalf("error=%v; want transition", err)
		}
	})
	t.Run("invalid_lifecycle_before_checkpoint", func(t *testing.T) {
		_, err := Prepare(storagepagelifecycle.State{Phase: storagepagelifecycle.Phase(255)}, 0, storagewalcheckpointrecord.Record{})
		if err != storagepagelifecycle.ErrState {
			t.Fatalf("error=%v; want state", err)
		}
	})
	t.Run("checkpoint_codec_before_phase_or_epoch_policy", func(t *testing.T) {
		bad := storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Phase(9), Epoch: 0, PreviousLSN: modelPortableMax + 1}
		_, err := Prepare(retired, 7, bad)
		if err != storagewalcheckpointrecord.ErrPhase {
			t.Fatalf("error=%v; want checkpoint phase", err)
		}
	})
	t.Run("resetting_before_epoch_policy", func(t *testing.T) {
		resetting := storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 11, PreviousLSN: 19}
		_, err := Prepare(retired, 7, resetting)
		if err != ErrCheckpointResetting {
			t.Fatalf("error=%v; want resetting", err)
		}
	})
}

func TestPrepareRejectsSameEpoch(t *testing.T) {
	t.Run("same_epoch", func(t *testing.T) {
		current := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 1, Epoch: 8, CommitLSN: 4}
		record := storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 8, PreviousLSN: 4}
		got, err := Prepare(current, 1, record)
		if err != ErrRetirementEpoch || got != (storagepagelifecycle.State{}) {
			t.Fatalf("Prepare = %+v, %v; want zero and ErrRetirementEpoch", got, err)
		}
	})
}

func TestPrepareRequiresImmediateRetirementRank(t *testing.T) {
	t.Run("previous_before", func(t *testing.T) {
		current := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 3, Epoch: 9, CommitLSN: 10}
		record := storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 10, PreviousLSN: 9}
		got, err := Prepare(current, 3, record)
		if err != ErrRetirementRank || got != (storagepagelifecycle.State{}) {
			t.Fatalf("Prepare = %+v, %v; want zero and ErrRetirementRank", got, err)
		}
	})
}

func TestPrepareModelGrid(t *testing.T) {
	phases := []storagepagelifecycle.Phase{0, 1, 2, 3, 4, 5}
	generations := []uint64{0, 1, 2, modelPortableMax, modelPortableMax + 1, ^uint64(0)}
	boundaries := []uint64{0, 1, 2, modelPortableMax, modelPortableMax + 1, ^uint64(0)}
	for _, phase := range phases {
		for _, generation := range generations {
			for _, epoch := range boundaries {
				for _, lsn := range boundaries {
					current := storagepagelifecycle.State{Phase: phase, Generation: generation, Epoch: epoch, CommitLSN: lsn}
					for _, expected := range []uint64{generation, generation ^ 1} {
						for _, checkpointPhase := range []storagewalcheckpointrecord.Phase{0, 1, 2, 3} {
							for _, checkpointEpoch := range boundaries {
								for _, previous := range boundaries {
									assertModel(t, current, expected, storagewalcheckpointrecord.Record{Phase: checkpointPhase, Epoch: checkpointEpoch, PreviousLSN: previous})
								}
							}
						}
					}
				}
			}
		}
	}
}

func FuzzPrepare(f *testing.F) {
	f.Add([]byte{3, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) != 50 {
			return
		}
		current := storagepagelifecycle.State{
			Phase:      storagepagelifecycle.Phase(data[0]),
			Generation: binary.LittleEndian.Uint64(data[1:9]),
			Epoch:      binary.LittleEndian.Uint64(data[9:17]),
			CommitLSN:  binary.LittleEndian.Uint64(data[17:25]),
		}
		expected := binary.LittleEndian.Uint64(data[25:33])
		record := storagewalcheckpointrecord.Record{
			Phase:       storagewalcheckpointrecord.Phase(data[33]),
			Epoch:       binary.LittleEndian.Uint64(data[34:42]),
			PreviousLSN: binary.LittleEndian.Uint64(data[42:50]),
		}
		assertModel(t, current, expected, record)
	})
}

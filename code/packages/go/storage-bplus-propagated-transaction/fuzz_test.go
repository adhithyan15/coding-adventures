package storagebpluspropagatedtransaction

import (
	"bytes"
	"reflect"
	"testing"

	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebpluswritepropagation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-write-propagation"
	storagewalreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen"
)

func FuzzUpsertPlanAndReopen(f *testing.F) {
	for _, seed := range [][]byte{{0}, {1, 2}, bytes.Repeat([]byte{0xA5}, 15), bytes.Repeat([]byte{0xFF}, 34)} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 40 {
			t.Skip()
		}
		device, l := newBase(t, false)
		value := append([]byte(nil), input...)
		key := []byte("z")
		snapshot, err := storagebpluscataloglookup.CapturePath(device, l.data, catalogID, key)
		if err != nil {
			t.Fatal(err)
		}
		plan, planErr := storagebpluswritepropagation.Upsert(snapshot, key, value, []int64{10, 11, 12, 13})
		result, gotErr := Upsert(device, l.log, l.data, l.checkpoint, 1, 90, catalogID, key, value, []int64{10, 11, 12, 13})
		if planErr != nil {
			if gotErr == nil || !reflect.DeepEqual(result, Result{}) {
				t.Fatalf("planner refusal mismatch: plan=%v result=%+v err=%v", planErr, result, gotErr)
			}
			return
		}
		if gotErr != nil {
			t.Fatalf("planned update refused: %v", gotErr)
		}
		if result.PlannedRootID != plan.RootID || result.Allocations != plan.Allocations {
			t.Fatalf("proposal differs: got=%+v plan=%+v", result, plan)
		}
		restarted, err := device.Restart()
		if err != nil {
			t.Fatal(err)
		}
		if _, err := storagewalreopen.Reopen(restarted, l.log, l.data, l.checkpoint); err != nil {
			t.Fatal(err)
		}
		got, present, err := storagebpluscataloglookup.Lookup(restarted, l.data, catalogID, key)
		if err != nil || !present || !bytes.Equal(got, value) {
			t.Fatalf("reopened key got=%x present=%v err=%v want=%x", got, present, err, value)
		}
	})
}

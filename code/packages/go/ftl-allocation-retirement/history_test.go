package ftlallocationretirement

import (
	"fmt"
	"math/rand"
	"reflect"
	"testing"
)

const historyCommandBytes = 4

func TestSeededModelHistories(t *testing.T) {
	random := rand.New(rand.NewSource(0x44524554))
	commands := make([]byte, 5_000*historyCommandBytes)
	if _, err := random.Read(commands); err != nil {
		t.Fatal(err)
	}
	if err := compareHistory(commands); err != nil {
		t.Fatalf("seeded allocation-retirement history diverged: %v", err)
	}
	t.Logf("seeded model history: %d commands", len(commands)/historyCommandBytes)
}

func FuzzAllocationRetirementHistories(f *testing.F) {
	f.Add([]byte{
		1, 0, 0, 0, // Begin block 0.
		2, 0, 0, 0, // Complete empty block 0.
		1, 1, 0, 0, // Factory bad refusal.
		0, 0, 0, 0, // Status block 0.
		3, 0, 0, 0, // Detached mask.
	})
	f.Add([]byte{1, 2, 0, 0, 2, 2, 0, 1, 2, 127, 127, 127})
	f.Add([]byte{0xff, 0xff, 0, 0, 1, 0x80, 0, 0})
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 1024 {
			return
		}
		if err := compareHistory(raw); err != nil {
			t.Fatalf("model-accepted history disagrees with runtime: %v", err)
		}
	})
}

func compareHistory(raw []byte) error {
	const physicalPages, pagesPerBlock = 6, 2
	bad := []int64{1}
	model, err := newModel(physicalPages, pagesPerBlock, bad)
	if err != nil {
		return err
	}
	ledger, err := New(physicalPages, pagesPerBlock, bad)
	if err != nil {
		return err
	}
	completeCommands := len(raw) / historyCommandBytes
	for commandIndex := 0; commandIndex < completeCommands; commandIndex++ {
		offset := commandIndex * historyCommandBytes
		operation := raw[offset] % 4
		block := int64(int8(raw[offset+1]))
		occupancy := Occupancy{LivePages: int64(int8(raw[offset+2])), ReservedPages: int64(int8(raw[offset+3]))}
		predecessor := ledger
		var runtimeError error
		var runtimeStatus *Status
		var modelStatusName string
		var wantError string
		switch operation {
		case 0: // Query a block, keeping signed indices intact.
			if block < 0 || block >= int64(len(model.statuses)) {
				wantError = "block"
			} else {
				modelStatusName = model.statusNames()[int(block)]
			}
			status, queryErr := ledger.Status(block)
			runtimeError = queryErr
			if queryErr == nil {
				runtimeStatus = &status
			}
		case 1: // Begin exclusion for a selected block.
			next, code := applyModel(model, modelCommand{kind: "begin", block: block})
			wantError = code
			ledger, runtimeError = ledger.BeginRetirement(block)
			if wantError == "" {
				model = next
			}
		case 2: // Complete with an arbitrary signed occupancy claim.
			next, code := applyModel(model, modelCommand{kind: "complete", block: block, occupancy: occupancy})
			wantError = code
			ledger, runtimeError = ledger.CompleteRetirement(block, occupancy)
			if wantError == "" {
				model = next
			}
		case 3: // Observe a detached physical mask.
			wantMask := model.excludedPages()
			gotMask, maskErr := ledger.ExcludedPages()
			runtimeError = maskErr
			if maskErr != nil || !equalBools(gotMask, wantMask) {
				return fmt.Errorf("command %d mask = %v, %v; model expects %v", commandIndex, gotMask, maskErr, wantMask)
			}
			if len(gotMask) > 0 {
				gotMask[0] = !gotMask[0]
				again, err := ledger.ExcludedPages()
				if err != nil || !equalBools(again, wantMask) {
					return fmt.Errorf("command %d mask output was retained", commandIndex)
				}
			}
			width, blocks, blockErr := ledger.BlockFence()
			if blockErr != nil || width != model.pagesPerBlock || !equalBools(blocks, model.excludedBlocks()) {
				return fmt.Errorf("command %d block fence width=%d mask=%v err=%v want width=%d mask=%v", commandIndex, width, blocks, blockErr, model.pagesPerBlock, model.excludedBlocks())
			}
		}
		if errorName(runtimeError) != wantError {
			return fmt.Errorf("command %d operation=%d block=%d error=%s want=%s", commandIndex, operation, block, errorName(runtimeError), wantError)
		}
		if operation == 0 && runtimeError == nil && (runtimeStatus == nil || runtimeStatus.String() != modelStatusName) {
			return fmt.Errorf("command %d status = %v; model expects %s", commandIndex, runtimeStatus, modelStatusName)
		}
		if runtimeError != nil && !reflect.DeepEqual(ledger, predecessor) {
			return fmt.Errorf("command %d refusal mutated predecessor", commandIndex)
		}
		if err := checkModelWithoutTesting(ledger, model); err != nil {
			return fmt.Errorf("command %d: %w", commandIndex, err)
		}
	}
	return nil
}

func checkModelWithoutTesting(ledger Ledger, model modelLedger) error {
	for block, want := range model.statusNames() {
		got, err := ledger.Status(int64(block))
		if err != nil || got.String() != want {
			return fmt.Errorf("block %d status=%s err=%v want=%s", block, got, err, want)
		}
	}
	mask, err := ledger.ExcludedPages()
	if err != nil || !equalBools(mask, model.excludedPages()) {
		return fmt.Errorf("mask=%v err=%v want=%v", mask, err, model.excludedPages())
	}
	width, blocks, err := ledger.BlockFence()
	if err != nil || width != model.pagesPerBlock || blocks == nil || !equalBools(blocks, model.excludedBlocks()) {
		return fmt.Errorf("block fence width=%d mask=%v err=%v want width=%d mask=%v", width, blocks, err, model.pagesPerBlock, model.excludedBlocks())
	}
	for block, excluded := range blocks {
		for page := block * int(width); excluded && page < (block+1)*int(width); page++ {
			if !mask[page] {
				return fmt.Errorf("block fence expansion missed page %d", page)
			}
		}
	}
	return nil
}

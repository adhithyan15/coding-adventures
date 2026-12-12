package ftlallocationretirement

import (
	"errors"
	"fmt"
)

type modelStatus uint8

const (
	modelAvailable modelStatus = iota
	modelFactoryBad
	modelDraining
	modelRetired
)

type modelLedger struct {
	pagesPerBlock int64
	statuses      []modelStatus
}

type modelCommand struct {
	kind      string
	block     int64
	occupancy Occupancy
}

func (model modelLedger) clone() modelLedger {
	model.statuses = append([]modelStatus(nil), model.statuses...)
	return model
}

func (model modelLedger) key() string {
	return fmt.Sprint(model.statuses)
}

func (model modelLedger) excludedPages() []bool {
	mask := make([]bool, len(model.statuses)*int(model.pagesPerBlock))
	for block, status := range model.statuses {
		if status == modelAvailable {
			continue
		}
		for page := block * int(model.pagesPerBlock); page < (block+1)*int(model.pagesPerBlock); page++ {
			mask[page] = true
		}
	}
	return mask
}

func (model modelLedger) excludedBlocks() []bool {
	mask := make([]bool, len(model.statuses))
	for block, status := range model.statuses {
		mask[block] = status != modelAvailable
	}
	return mask
}

func (model modelLedger) statusNames() []string {
	result := make([]string, len(model.statuses))
	for index, status := range model.statuses {
		switch status {
		case modelAvailable:
			result[index] = "available"
		case modelFactoryBad:
			result[index] = "factory_bad"
		case modelDraining:
			result[index] = "draining"
		case modelRetired:
			result[index] = "retired"
		}
	}
	return result
}

func (model modelLedger) validOccupancy(occupancy Occupancy) bool {
	if occupancy.LivePages < 0 || occupancy.LivePages > model.pagesPerBlock ||
		occupancy.ReservedPages < 0 || occupancy.ReservedPages > 1 {
		return false
	}
	return occupancy.LivePages <= model.pagesPerBlock-occupancy.ReservedPages
}

func applyModel(model modelLedger, command modelCommand) (modelLedger, string) {
	if command.block < 0 || command.block >= int64(len(model.statuses)) {
		return model, "block"
	}
	status := model.statuses[int(command.block)]
	switch command.kind {
	case "begin":
		switch status {
		case modelFactoryBad:
			return model, "factory_bad"
		case modelDraining, modelRetired:
			return model, ""
		case modelAvailable:
			result := model.clone()
			result.statuses[int(command.block)] = modelDraining
			return result, ""
		}
	case "complete":
		if !model.validOccupancy(command.occupancy) {
			return model, "occupancy"
		}
		switch status {
		case modelFactoryBad:
			return model, "factory_bad"
		case modelAvailable:
			return model, "not_draining"
		case modelDraining, modelRetired:
			if command.occupancy.LivePages != 0 || command.occupancy.ReservedPages != 0 {
				return model, "block_occupied"
			}
			if status == modelRetired {
				return model, ""
			}
			result := model.clone()
			result.statuses[int(command.block)] = modelRetired
			return result, ""
		}
	}
	return model, "unknown"
}

func applyRuntime(ledger Ledger, command modelCommand) (Ledger, error) {
	switch command.kind {
	case "begin":
		return ledger.BeginRetirement(command.block)
	case "complete":
		return ledger.CompleteRetirement(command.block, command.occupancy)
	default:
		return ledger, errors.New("unknown model command")
	}
}

func assertMatchesModel(t testingT, ledger Ledger, model modelLedger) {
	t.Helper()
	for block, expected := range model.statusNames() {
		actual, err := ledger.Status(int64(block))
		if err != nil || actual.String() != expected {
			t.Fatalf("block %d status = %s, %v; model expects %s", block, actual, err, expected)
		}
	}
	mask, err := ledger.ExcludedPages()
	if err != nil || !equalBools(mask, model.excludedPages()) {
		t.Fatalf("excluded mask = %v, %v; model expects %v", mask, err, model.excludedPages())
	}
	width, blocks, err := ledger.BlockFence()
	if err != nil || width != model.pagesPerBlock || blocks == nil || !equalBools(blocks, model.excludedBlocks()) {
		t.Fatalf("block fence width=%d mask=%v err=%v; model expects width=%d mask=%v", width, blocks, err, model.pagesPerBlock, model.excludedBlocks())
	}
	expanded := make([]bool, len(mask))
	for block, excluded := range blocks {
		for page := block * int(width); excluded && page < (block+1)*int(width); page++ {
			expanded[page] = true
		}
	}
	if !equalBools(expanded, mask) {
		t.Fatalf("block mask expansion differs from page mask: blocks=%v expanded=%v pages=%v", blocks, expanded, mask)
	}
}

type testingT interface {
	Helper()
	Fatalf(string, ...any)
}

func errorName(err error) string {
	switch {
	case err == nil:
		return ""
	case errors.Is(err, ErrGeometry):
		return "geometry"
	case errors.Is(err, ErrUnconfigured):
		return "unconfigured"
	case errors.Is(err, ErrTooManyFactoryBad):
		return "too_many_factory_bad"
	case errors.Is(err, ErrBlock):
		return "block"
	case errors.Is(err, ErrFactoryBadOrder):
		return "factory_bad_order"
	case errors.Is(err, ErrFactoryBad):
		return "factory_bad"
	case errors.Is(err, ErrOccupancy):
		return "occupancy"
	case errors.Is(err, ErrNotDraining):
		return "not_draining"
	case errors.Is(err, ErrBlockOccupied):
		return "block_occupied"
	default:
		return "unexpected"
	}
}

func equalBools(left, right []bool) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}

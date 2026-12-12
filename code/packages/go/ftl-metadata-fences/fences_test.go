package ftlmetadatafences

import (
	"errors"
	"math/rand"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
)

func TestRefusalOrderAndGeometry(t *testing.T) {
	var zeroLayout ftlmetadatalayout.Layout
	var zeroLedger ftlallocationretirement.Ledger
	if result, err := ObserveFences(zeroLayout, zeroLedger); !errors.Is(err, ftlmetadatalayout.ErrUnconfigured) || !zeroFences(result) {
		t.Fatalf("layout error precedence: result=%+v err=%v", result, err)
	}
	layout, err := ftlmetadatalayout.New(4, 2, []int64{0})
	if err != nil {
		t.Fatal(err)
	}
	if result, err := ObserveFences(layout, zeroLedger); !errors.Is(err, ftlallocationretirement.ErrUnconfigured) || !zeroFences(result) {
		t.Fatalf("ledger error: result=%+v err=%v", result, err)
	}
	for _, geometry := range [][2]int64{{8, 1}, {4, 1}, {12, 2}} {
		ledger, err := ftlallocationretirement.New(geometry[0], geometry[1], nil)
		if err != nil {
			t.Fatal(err)
		}
		result, err := ObserveFences(layout, ledger)
		if !errors.Is(err, ErrGeometryMismatch) || !zeroFences(result) {
			t.Fatalf("geometry %v: result=%+v err=%v", geometry, result, err)
		}
	}
}

func TestMetadataConflictsReportFirstPhysicalBlockAndZeroResult(t *testing.T) {
	layout, err := ftlmetadatalayout.New(6, 2, []int64{1, 3, 5})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(12, 2, []int64{1, 3, 5})
	if err != nil {
		t.Fatal(err)
	}
	result, err := ObserveFences(layout, ledger)
	var conflict MetadataBlockExcluded
	if !errors.As(err, &conflict) || conflict.Block != 1 || !errors.Is(err, ErrMetadataBlockExcluded) {
		t.Fatalf("conflict = %#v, err=%v; want first conflict at block 1", conflict, err)
	}
	if want := "metadata fences: a metadata block is already unavailable for allocation: block 1"; err.Error() != want {
		t.Fatalf("conflict text = %q, want %q", err.Error(), want)
	}
	if !zeroFences(result) {
		t.Fatalf("refusal returned nonzero fences: %+v", result)
	}
}

func TestSuccessfulUnionIsDetachedFromInputsAndOtherMask(t *testing.T) {
	layout, err := ftlmetadatalayout.New(6, 3, []int64{1, 4})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(18, 3, []int64{2})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err = ledger.BeginRetirement(5)
	if err != nil {
		t.Fatal(err)
	}
	wantMetadata := []bool{false, true, false, false, true, false}
	wantData := []bool{false, true, true, false, true, true}
	result, err := ObserveFences(layout, ledger)
	if err != nil {
		t.Fatal(err)
	}
	if result.PagesPerBlock != 3 || !equal(result.Metadata, wantMetadata) || !equal(result.DataExcluded, wantData) {
		t.Fatalf("fences = %+v, want width 3 metadata %v union %v", result, wantMetadata, wantData)
	}
	result.Metadata[1] = false
	result.DataExcluded[2] = false
	if result.Metadata[1] == result.DataExcluded[1] {
		t.Fatal("metadata and union masks alias each other")
	}
	again, err := ObserveFences(layout, ledger)
	if err != nil {
		t.Fatal(err)
	}
	if !equal(again.Metadata, wantMetadata) || !equal(again.DataExcluded, wantData) {
		t.Fatalf("mutating returned masks changed later observation: %+v", again)
	}
	ledger, err = ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	if again.DataExcluded[0] {
		t.Fatal("later ledger transition changed earlier detached result")
	}
}

func TestMetadataReservationCanLeaveNoDataEligibleBlock(t *testing.T) {
	layout, err := ftlmetadatalayout.New(2, 1, []int64{0})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(2, 1, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	got, err := ObserveFences(layout, ledger)
	if err != nil {
		t.Fatal(err)
	}
	if !equal(got.Metadata, []bool{true, false}) || !equal(got.DataExcluded, []bool{true, true}) {
		t.Fatalf("fully excluded data geometry = %+v", got)
	}
}

func TestBoundedStatusAndMetadataCompositions(t *testing.T) {
	combinations := 0
	for blocks := int64(2); blocks <= 5; blocks++ {
		width := int64(1)
		for metadataBits := uint64(1); metadataBits < (uint64(1)<<blocks)-1; metadataBits++ {
			metadata := bitsToBlocks(blocks, metadataBits)
			layout, err := ftlmetadatalayout.New(blocks, width, metadata)
			if err != nil {
				t.Fatal(err)
			}
			statusCases := 1
			for i := int64(0); i < blocks; i++ {
				statusCases *= 4
			}
			for statusCode := 0; statusCode < statusCases; statusCode++ {
				codes := decodeStatusCode(blocks, statusCode)
				ledger := ledgerForCodes(t, width, codes)
				wantMetadata := make([]bool, int(blocks))
				for _, block := range metadata {
					wantMetadata[int(block)] = true
				}
				wantData := append([]bool(nil), wantMetadata...)
				conflictBlock := int64(-1)
				for block, code := range codes {
					excluded := code != 0
					wantData[block] = wantData[block] || excluded
					if wantMetadata[block] && excluded && conflictBlock < 0 {
						conflictBlock = int64(block)
					}
				}
				got, gotErr := ObserveFences(layout, ledger)
				if conflictBlock >= 0 {
					var conflict MetadataBlockExcluded
					if !errors.As(gotErr, &conflict) || conflict.Block != conflictBlock || !zeroFences(got) {
						t.Fatalf("blocks=%d metadata=%v status=%v result=%+v err=%v want conflict %d", blocks, metadata, codes, got, gotErr, conflictBlock)
					}
				} else if gotErr != nil || got.PagesPerBlock != width || !equal(got.Metadata, wantMetadata) || !equal(got.DataExcluded, wantData) {
					t.Fatalf("blocks=%d metadata=%v status=%v result=%+v err=%v want %v/%v", blocks, metadata, codes, got, gotErr, wantMetadata, wantData)
				}
				combinations++
			}
		}
	}
	if combinations != 34720 {
		t.Fatalf("bounded combinations = %d, want 34720", combinations)
	}
}

func TestSeededCompositions(t *testing.T) {
	random := rand.New(rand.NewSource(0xDB05E2B2B1))
	for sample := 0; sample < 2048; sample++ {
		blocks := int64(2 + random.Intn(15))
		width := int64(1 + random.Intn(128/int(blocks)))
		permutation := random.Perm(int(blocks))
		metadataCount := 1 + random.Intn(int(blocks)-1)
		metadata := make([]int64, metadataCount)
		for index := range metadata {
			metadata[index] = int64(permutation[index])
		}
		sortInt64(metadata)
		layout, err := ftlmetadatalayout.New(blocks, width, metadata)
		if err != nil {
			t.Fatal(err)
		}
		codes := make([]uint8, int(blocks))
		for block := range codes {
			codes[block] = uint8(random.Intn(4))
		}
		ledger := ledgerForCodes(t, width, codes)
		checkObservation(t, layout, ledger, metadata, codes, width)
	}
}

func FuzzObserveFences(f *testing.F) {
	f.Add([]byte{6, 3, 0x2a, 0x09, 0x24})
	f.Add([]byte{2, 1, 0x01, 0x00})
	f.Add([]byte{8, 4, 0xff, 0xaa})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 128 {
			t.Skip()
		}
		blocks := int64(2)
		if len(data) > 0 {
			blocks += int64(data[0] % 15)
		}
		width := int64(1)
		if len(data) > 1 {
			width += int64(data[1] % byte(128/int(blocks)))
		}
		metadata := make([]int64, 0, blocks-1)
		codes := make([]uint8, int(blocks))
		for block := int64(0); block < blocks; block++ {
			var choice byte
			if len(data) > int(block)+2 {
				choice = data[int(block)+2]
			}
			if choice&1 != 0 {
				metadata = append(metadata, block)
			}
			codes[int(block)] = (choice >> 1) & 3
		}
		if len(metadata) == 0 {
			metadata = append(metadata, 0)
		}
		if len(metadata) == int(blocks) {
			metadata = metadata[:len(metadata)-1]
		}
		layout, err := ftlmetadatalayout.New(blocks, width, metadata)
		if err != nil {
			t.Fatal(err)
		}
		ledger := ledgerForCodes(t, width, codes)
		checkObservation(t, layout, ledger, metadata, codes, width)
	})
}

func checkObservation(t *testing.T, layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger, metadata []int64, codes []uint8, width int64) {
	t.Helper()
	metadataMask := make([]bool, len(codes))
	dataMask := make([]bool, len(codes))
	for _, block := range metadata {
		metadataMask[int(block)] = true
	}
	conflict := int64(-1)
	for block, code := range codes {
		dataMask[block] = metadataMask[block] || code != 0
		if metadataMask[block] && code != 0 && conflict < 0 {
			conflict = int64(block)
		}
	}
	got, err := ObserveFences(layout, ledger)
	if conflict >= 0 {
		var typed MetadataBlockExcluded
		if !errors.As(err, &typed) || typed.Block != conflict || !errors.Is(err, ErrMetadataBlockExcluded) || !zeroFences(got) {
			t.Fatalf("got=%+v err=%v want metadata conflict at %d", got, err, conflict)
		}
		return
	}
	if err != nil || got.PagesPerBlock != width || !equal(got.Metadata, metadataMask) || !equal(got.DataExcluded, dataMask) {
		t.Fatalf("got=%+v err=%v want width %d metadata %v data %v", got, err, width, metadataMask, dataMask)
	}
	gotPages, err := layout.PageFence()
	if err != nil || !equal(gotPages, expandBlocks(metadataMask, width)) {
		t.Fatalf("metadata page expansion = %v err=%v", gotPages, err)
	}
	ledgerPages, err := ledger.ExcludedPages()
	if err != nil || !equal(ledgerPages, expandBlocks(excludedBlocks(codes), width)) {
		t.Fatalf("ledger page expansion = %v err=%v", ledgerPages, err)
	}
}

func ledgerForCodes(t *testing.T, pagesPerBlock int64, codes []uint8) ftlallocationretirement.Ledger {
	t.Helper()
	factory := make([]int64, 0, len(codes))
	for block, code := range codes {
		if code == 1 {
			factory = append(factory, int64(block))
		}
	}
	ledger, err := ftlallocationretirement.New(int64(len(codes))*pagesPerBlock, pagesPerBlock, factory)
	if err != nil {
		t.Fatal(err)
	}
	for block, code := range codes {
		if code != 2 && code != 3 {
			continue
		}
		ledger, err = ledger.BeginRetirement(int64(block))
		if err != nil {
			t.Fatal(err)
		}
		if code == 3 {
			ledger, err = ledger.CompleteRetirement(int64(block), ftlallocationretirement.Occupancy{})
			if err != nil {
				t.Fatal(err)
			}
		}
	}
	return ledger
}

func decodeStatusCode(blocks int64, value int) []uint8 {
	codes := make([]uint8, int(blocks))
	for block := range codes {
		codes[block] = uint8(value % 4)
		value /= 4
	}
	return codes
}

func bitsToBlocks(blocks int64, bits uint64) []int64 {
	result := make([]int64, 0, blocks)
	for block := int64(0); block < blocks; block++ {
		if bits&(uint64(1)<<block) != 0 {
			result = append(result, block)
		}
	}
	return result
}

func sortInt64(values []int64) {
	for index := 1; index < len(values); index++ {
		for current := index; current > 0 && values[current] < values[current-1]; current-- {
			values[current], values[current-1] = values[current-1], values[current]
		}
	}
}

func equal(left, right []bool) bool {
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

func expandBlocks(blocks []bool, width int64) []bool {
	pages := make([]bool, len(blocks)*int(width))
	for block, excluded := range blocks {
		if !excluded {
			continue
		}
		for page := block * int(width); page < (block+1)*int(width); page++ {
			pages[page] = true
		}
	}
	return pages
}

func excludedBlocks(codes []uint8) []bool {
	blocks := make([]bool, len(codes))
	for index, code := range codes {
		blocks[index] = code != 0
	}
	return blocks
}

func zeroFences(value Fences) bool {
	return value.PagesPerBlock == 0 && value.Metadata == nil && value.DataExcluded == nil
}

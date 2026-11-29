// Package ftlcheckpointbankselection chooses a newer validated NAND checkpoint bank.
package ftlcheckpointbankselection

import (
	"errors"

	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
)

var (
	ErrNoAuthority             = errors.New("checkpoint bank selection: neither bank has an authority")
	ErrGeometryMismatch        = errors.New("checkpoint bank selection: bank checkpoint geometries differ")
	ErrAmbiguousGeneration     = errors.New("checkpoint bank selection: bank generations are equal")
	ErrMixedSequenceRegression = errors.New("checkpoint bank selection: newer bank regresses mixed sequence")
)

// Select reads bank A then bank B and returns the sole candidate or the
// candidate with the greater unsigned bank generation.
func Select(layout ftlmetadatacheckpointlayout.Layout, read ftlcheckpointbankreader.ReadPage) (ftlcheckpointbankreader.Candidate, error) {
	var zero ftlcheckpointbankreader.Candidate
	a, hasA, err := ftlcheckpointbankreader.Read(layout, ftlmetadatacheckpointlayout.BankA, read)
	if err != nil {
		return zero, err
	}
	b, hasB, err := ftlcheckpointbankreader.Read(layout, ftlmetadatacheckpointlayout.BankB, read)
	if err != nil {
		return zero, err
	}
	if !hasA && !hasB {
		return zero, ErrNoAuthority
	}
	if hasA && !hasB {
		return a, nil
	}
	if !hasA && hasB {
		return b, nil
	}
	if a.Checkpoint.LogicalPages != b.Checkpoint.LogicalPages || a.Checkpoint.PhysicalPages != b.Checkpoint.PhysicalPages {
		return zero, ErrGeometryMismatch
	}
	if a.Authority.Generation == b.Authority.Generation {
		return zero, ErrAmbiguousGeneration
	}
	newer, older := b, a
	if a.Authority.Generation > b.Authority.Generation {
		newer, older = a, b
	}
	if newer.Authority.MixedSequence < older.Authority.MixedSequence {
		return zero, ErrMixedSequenceRegression
	}
	return newer, nil
}

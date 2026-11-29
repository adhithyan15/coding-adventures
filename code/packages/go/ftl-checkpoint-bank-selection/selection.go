// Package ftlcheckpointbankselection chooses a newer validated NAND checkpoint bank.
package ftlcheckpointbankselection

import (
	"errors"

	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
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
	index, err := selectCandidateIndex(a, hasA, b, hasB)
	if err != nil {
		return zero, err
	}
	if index == 0 {
		return a, nil
	}
	return b, nil
}

// LeadEraseObservation reports the durable erase progress of the block that
// owns one protected bank's leading physical page.
type LeadEraseObservation struct {
	CompletedErases uint64
	IncompleteErase bool
}

// ObserveLeadErase reads the erase progress for the block owning a bank's
// leading physical page.
type ObserveLeadErase func(slot ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error)

type versionedAttempt struct {
	candidate ftlcheckpointbankreader.VersionedCandidate
	found     bool
	err       error
	firstSlot ftlmetadatacheckpointlayout.Slot
	firstErr  error
	readFirst bool
}

// SelectVersioned extends bank selection with one narrowly-scoped recovery:
// a committed successor may stand in for a predecessor whose leading block
// is currently at an incomplete erase cut.
func SelectVersioned(layout ftlmetadatacheckpointlayout.Layout, read ftlcheckpointbankreader.ReadPage, observe ObserveLeadErase) (ftlcheckpointbankreader.VersionedCandidate, error) {
	var zero ftlcheckpointbankreader.VersionedCandidate
	if read == nil {
		_, _, err := ftlcheckpointbankreader.ReadVersioned(layout, ftlmetadatacheckpointlayout.BankA, nil)
		return zero, err
	}

	a := readVersionedAttempt(layout, ftlmetadatacheckpointlayout.BankA, read)
	var deferredA bool
	if a.err != nil {
		if !isLeadingIncomplete(a) || observe == nil {
			return zero, a.err
		}
		deferredA = true
	}

	b := readVersionedAttempt(layout, ftlmetadatacheckpointlayout.BankB, read)
	if b.err != nil {
		if !isLeadingIncomplete(b) || observe == nil {
			if deferredA {
				return zero, a.err
			}
			return zero, b.err
		}
		// Both leading blocks are incomplete. Neither can qualify the other.
		if deferredA {
			return zero, a.err
		}
		if !a.found || !hasPredecessor(a.candidate) {
			return zero, b.err
		}
		if !leadEraseMatches(observe, b.firstSlot, a.candidate.PredecessorLeadErases) {
			return zero, b.err
		}
		return a.candidate, nil
	}

	if deferredA {
		if !b.found || !hasPredecessor(b.candidate) {
			return zero, a.err
		}
		if !leadEraseMatches(observe, a.firstSlot, b.candidate.PredecessorLeadErases) {
			return zero, a.err
		}
		return b.candidate, nil
	}

	index, err := selectCandidateIndex(a.candidate.Candidate, a.found, b.candidate.Candidate, b.found)
	if err != nil {
		return zero, err
	}
	if index == 0 {
		return a.candidate, nil
	}
	return b.candidate, nil
}

func readVersionedAttempt(layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, read ftlcheckpointbankreader.ReadPage) versionedAttempt {
	attempt := versionedAttempt{}
	attempt.candidate, attempt.found, attempt.err = ftlcheckpointbankreader.ReadVersioned(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		page, err := read(slot)
		if !attempt.readFirst {
			attempt.readFirst = true
			attempt.firstSlot = slot
			attempt.firstErr = err
		}
		return page, err
	})
	return attempt
}

func isLeadingIncomplete(attempt versionedAttempt) bool {
	return attempt.err == ftlmetadataslotreader.ErrIncompleteErase &&
		attempt.readFirst && attempt.firstErr == ftlmetadataslotreader.ErrIncompleteErase
}

func leadEraseMatches(observe ObserveLeadErase, slot ftlmetadatacheckpointlayout.Slot, expected uint64) bool {
	if observe == nil {
		return false
	}
	actual, err := observe(slot)
	return err == nil && actual.IncompleteErase && actual.CompletedErases == expected
}

func hasPredecessor(candidate ftlcheckpointbankreader.VersionedCandidate) bool {
	generation := candidate.Authority.Generation
	return generation != 0 && candidate.PredecessorGeneration != 0 && candidate.PredecessorGeneration == generation-1
}

func selectCandidateIndex(a ftlcheckpointbankreader.Candidate, hasA bool, b ftlcheckpointbankreader.Candidate, hasB bool) (int, error) {
	if !hasA && !hasB {
		return 0, ErrNoAuthority
	}
	if hasA && !hasB {
		return 0, nil
	}
	if !hasA && hasB {
		return 1, nil
	}
	if a.Checkpoint.LogicalPages != b.Checkpoint.LogicalPages || a.Checkpoint.PhysicalPages != b.Checkpoint.PhysicalPages {
		return 0, ErrGeometryMismatch
	}
	if a.Authority.Generation == b.Authority.Generation {
		return 0, ErrAmbiguousGeneration
	}
	newer, older := b, a
	newerIndex := 1
	if a.Authority.Generation > b.Authority.Generation {
		newer, older = a, b
		newerIndex = 0
	}
	if newer.Authority.MixedSequence < older.Authority.MixedSequence {
		return 0, ErrMixedSequenceRegression
	}
	return newerIndex, nil
}

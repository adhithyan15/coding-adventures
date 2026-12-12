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
	ErrNilVersionedAdapter     = errors.New("checkpoint bank selection: nil versioned candidate adapter")
)

// Summary contains the geometry and ordering fields shared by admitted banks.
type Summary struct {
	LogicalPages  int64
	PhysicalPages int64
	Generation    uint64
	MixedSequence uint64
}

// Choose orders two already-admitted bank summaries without media access.
// Refusals return the zero bank and preserve the selector's established error
// identity and precedence.
func Choose(a Summary, hasA bool, b Summary, hasB bool) (ftlmetadatacheckpointlayout.Bank, error) {
	if !hasA && !hasB {
		return 0, ErrNoAuthority
	}
	if hasA && !hasB {
		return ftlmetadatacheckpointlayout.BankA, nil
	}
	if !hasA && hasB {
		return ftlmetadatacheckpointlayout.BankB, nil
	}
	if a.LogicalPages != b.LogicalPages || a.PhysicalPages != b.PhysicalPages {
		return 0, ErrGeometryMismatch
	}
	if a.Generation == b.Generation {
		return 0, ErrAmbiguousGeneration
	}
	newer, older := a, b
	newerBank := ftlmetadatacheckpointlayout.BankA
	if b.Generation > a.Generation {
		newer, older = b, a
		newerBank = ftlmetadatacheckpointlayout.BankB
	}
	if newer.MixedSequence < older.MixedSequence {
		return 0, ErrMixedSequenceRegression
	}
	return newerBank, nil
}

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
	bank, err := selectCandidateBank(a, hasA, b, hasB)
	if err != nil {
		return zero, err
	}
	if bank == ftlmetadatacheckpointlayout.BankA {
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

// VersionedSummary combines the common ordering fields with predecessor
// evidence used only when one bank's leading erase is incomplete.
type VersionedSummary struct {
	Summary
	PredecessorGeneration uint64
	PredecessorLeadErases uint64
}

// SelectVersioned extends bank selection with one narrowly-scoped recovery:
// a committed successor may stand in for a predecessor whose leading block
// is currently at an incomplete erase cut.
func SelectVersioned(layout ftlmetadatacheckpointlayout.Layout, read ftlcheckpointbankreader.ReadPage, observe ObserveLeadErase) (ftlcheckpointbankreader.VersionedCandidate, error) {
	return SelectWithLeadingErase(
		layout,
		read,
		observe,
		ftlcheckpointbankreader.ReadVersioned,
		versionedCandidateSummary,
	)
}

// SelectWithLeadingErase shares the typed two-bank read and leading-erase
// qualification policy across candidate decoders. It invokes summarize only
// for candidates admitted by readCandidate.
func SelectWithLeadingErase[T any](
	area ftlmetadatacheckpointlayout.Layout,
	read ftlcheckpointbankreader.ReadPage,
	observe ObserveLeadErase,
	readCandidate func(ftlmetadatacheckpointlayout.Layout, ftlmetadatacheckpointlayout.Bank, ftlcheckpointbankreader.ReadPage) (T, bool, error),
	summarize func(T) VersionedSummary,
) (T, error) {
	var zero T
	if readCandidate == nil || summarize == nil {
		return zero, ErrNilVersionedAdapter
	}

	a := readCandidateAttempt(area, ftlmetadatacheckpointlayout.BankA, read, readCandidate)
	deferredA := false
	if a.err != nil {
		if !isLeadingIncomplete(a) || observe == nil {
			return zero, a.err
		}
		deferredA = true
	}

	b := readCandidateAttempt(area, ftlmetadatacheckpointlayout.BankB, read, readCandidate)
	if b.err != nil {
		if deferredA {
			return zero, a.err
		}
		if !isLeadingIncomplete(b) || observe == nil {
			return zero, b.err
		}
		// A was ordinarily read, so it may qualify B's leading erase.
		if !a.found {
			return zero, b.err
		}
		summary := summarize(a.candidate)
		if !hasPredecessor(summary) || !leadEraseMatches(observe, b.firstSlot, summary.PredecessorLeadErases) {
			return zero, b.err
		}
		return a.candidate, nil
	}

	if deferredA {
		if !b.found {
			return zero, a.err
		}
		summary := summarize(b.candidate)
		if !hasPredecessor(summary) || !leadEraseMatches(observe, a.firstSlot, summary.PredecessorLeadErases) {
			return zero, a.err
		}
		return b.candidate, nil
	}

	summaryA, summaryB := Summary{}, Summary{}
	if a.found {
		summaryA = summarize(a.candidate).Summary
	}
	if b.found {
		summaryB = summarize(b.candidate).Summary
	}
	bank, err := Choose(summaryA, a.found, summaryB, b.found)
	if err != nil {
		return zero, err
	}
	if bank == ftlmetadatacheckpointlayout.BankA {
		return a.candidate, nil
	}
	return b.candidate, nil
}

type candidateAttempt[T any] struct {
	candidate T
	found     bool
	err       error
	firstSlot ftlmetadatacheckpointlayout.Slot
	firstErr  error
	readFirst bool
}

func readCandidateAttempt[T any](
	area ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	read ftlcheckpointbankreader.ReadPage,
	readCandidate func(ftlmetadatacheckpointlayout.Layout, ftlmetadatacheckpointlayout.Bank, ftlcheckpointbankreader.ReadPage) (T, bool, error),
) candidateAttempt[T] {
	attempt := candidateAttempt[T]{}
	trackedRead := read
	if read != nil {
		trackedRead = func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			page, err := read(slot)
			if !attempt.readFirst {
				attempt.readFirst = true
				attempt.firstSlot = slot
				attempt.firstErr = err
			}
			return page, err
		}
	}
	attempt.candidate, attempt.found, attempt.err = readCandidate(area, bank, trackedRead)
	return attempt
}

func isLeadingIncomplete[T any](attempt candidateAttempt[T]) bool {
	return attempt.err == ftlmetadataslotreader.ErrIncompleteErase &&
		attempt.readFirst && attempt.firstErr == ftlmetadataslotreader.ErrIncompleteErase
}

func versionedCandidateSummary(candidate ftlcheckpointbankreader.VersionedCandidate) VersionedSummary {
	return VersionedSummary{
		Summary: Summary{
			LogicalPages:  candidate.Candidate.Checkpoint.LogicalPages,
			PhysicalPages: candidate.Candidate.Checkpoint.PhysicalPages,
			Generation:    candidate.Authority.Generation,
			MixedSequence: candidate.Authority.MixedSequence,
		},
		PredecessorGeneration: candidate.PredecessorGeneration,
		PredecessorLeadErases: candidate.PredecessorLeadErases,
	}
}

func leadEraseMatches(observe ObserveLeadErase, slot ftlmetadatacheckpointlayout.Slot, expected uint64) bool {
	if observe == nil {
		return false
	}
	actual, err := observe(slot)
	return err == nil && actual.IncompleteErase && actual.CompletedErases == expected
}

func hasPredecessor(summary VersionedSummary) bool {
	generation := summary.Generation
	return generation != 0 && summary.PredecessorGeneration != 0 && summary.PredecessorGeneration == generation-1
}

func selectCandidateBank(a ftlcheckpointbankreader.Candidate, hasA bool, b ftlcheckpointbankreader.Candidate, hasB bool) (ftlmetadatacheckpointlayout.Bank, error) {
	return Choose(
		Summary{LogicalPages: a.Checkpoint.LogicalPages, PhysicalPages: a.Checkpoint.PhysicalPages, Generation: a.Authority.Generation, MixedSequence: a.Authority.MixedSequence},
		hasA,
		Summary{LogicalPages: b.Checkpoint.LogicalPages, PhysicalPages: b.Checkpoint.PhysicalPages, Generation: b.Authority.Generation, MixedSequence: b.Authority.MixedSequence},
		hasB,
	)
}

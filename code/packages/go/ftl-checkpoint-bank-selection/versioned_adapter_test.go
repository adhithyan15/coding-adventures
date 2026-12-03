package ftlcheckpointbankselection

import (
	"errors"
	"reflect"
	"testing"

	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

type adapterCandidate struct {
	name    string
	summary VersionedSummary
}

func TestSelectWithLeadingEraseRejectsMissingAdaptersBeforeMedia(t *testing.T) {
	layout, _ := selectionWideLayout(t)
	readCalls := 0
	read := func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		readCalls++
		return erasedPage(), nil
	}
	readCandidate := func(ftlmetadatacheckpointlayout.Layout, ftlmetadatacheckpointlayout.Bank, ftlcheckpointbankreader.ReadPage) (adapterCandidate, bool, error) {
		return adapterCandidate{}, false, nil
	}
	summarize := func(adapterCandidate) VersionedSummary { return VersionedSummary{} }
	for _, tc := range []struct {
		name      string
		readFn    func(ftlmetadatacheckpointlayout.Layout, ftlmetadatacheckpointlayout.Bank, ftlcheckpointbankreader.ReadPage) (adapterCandidate, bool, error)
		summaryFn func(adapterCandidate) VersionedSummary
	}{
		{name: "missing reader adapter", readFn: nil, summaryFn: summarize},
		{name: "missing summary adapter", readFn: readCandidate, summaryFn: nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := SelectWithLeadingErase[adapterCandidate](layout, read, nil, tc.readFn, tc.summaryFn)
			if got != (adapterCandidate{}) || err != ErrNilVersionedAdapter || readCalls != 0 {
				t.Fatalf("SelectWithLeadingErase=%#v err=%v read calls=%d", got, err, readCalls)
			}
		})
	}
}

func TestSelectWithLeadingEraseSummarizesOnlyAdmittedCandidates(t *testing.T) {
	layout, _ := selectionWideLayout(t)
	candidates := map[ftlmetadatacheckpointlayout.Bank]adapterCandidate{
		ftlmetadatacheckpointlayout.BankB: {
			name:    "bank B",
			summary: VersionedSummary{Summary: Summary{LogicalPages: 3, PhysicalPages: 4, Generation: 12, MixedSequence: 7}},
		},
	}
	var trace []ftlmetadatacheckpointlayout.Slot
	read := func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return erasedPage(), nil
	}
	readCandidate := func(area ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, read ftlcheckpointbankreader.ReadPage) (adapterCandidate, bool, error) {
		reservation, err := area.Reserve(bank, 16, 0)
		if err != nil {
			return adapterCandidate{}, false, err
		}
		if _, err := read(reservation.Fragments[0]); err != nil {
			return adapterCandidate{}, false, err
		}
		candidate, found := candidates[bank]
		return candidate, found, nil
	}
	var summarized []string
	summarize := func(candidate adapterCandidate) VersionedSummary {
		summarized = append(summarized, candidate.name)
		return candidate.summary
	}
	got, err := SelectWithLeadingErase(layout, read, nil, readCandidate, summarize)
	if err != nil || got != candidates[ftlmetadatacheckpointlayout.BankB] {
		t.Fatalf("selection=%#v err=%v", got, err)
	}
	wantTrace := []ftlmetadatacheckpointlayout.Slot{{Block: 1, Page: 0}, {Block: 2, Page: 0}}
	if !reflect.DeepEqual(trace, wantTrace) || !reflect.DeepEqual(summarized, []string{"bank B"}) {
		t.Fatalf("trace=%v summaries=%v want trace=%v and only admitted B", trace, summarized, wantTrace)
	}
}

func TestSelectWithLeadingEraseUsesTypedPredecessorEvidence(t *testing.T) {
	layout, _ := selectionWideLayout(t)
	candidate := adapterCandidate{
		name: "typed successor",
		summary: VersionedSummary{
			Summary:               Summary{LogicalPages: 3, PhysicalPages: 4, Generation: 8, MixedSequence: 9},
			PredecessorGeneration: 7,
			PredecessorLeadErases: 2,
		},
	}
	reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankA, 16, 0)
	if err != nil {
		t.Fatal(err)
	}
	leading := reservation.Fragments[0]
	reads, observes, summaries := 0, 0, 0
	read := func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads++
		if slot == leading {
			return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
		}
		return erasedPage(), nil
	}
	readCandidate := func(_ ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, read ftlcheckpointbankreader.ReadPage) (adapterCandidate, bool, error) {
		reservation, err := layout.Reserve(bank, 16, 0)
		if err != nil {
			return adapterCandidate{}, false, err
		}
		if _, err := read(reservation.Fragments[0]); err != nil {
			return adapterCandidate{}, false, err
		}
		if bank == ftlmetadatacheckpointlayout.BankB {
			return candidate, true, nil
		}
		return adapterCandidate{}, false, nil
	}
	observe := func(slot ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
		observes++
		if slot != leading {
			return LeadEraseObservation{}, errors.New("wrong leading slot")
		}
		return LeadEraseObservation{CompletedErases: 2, IncompleteErase: true}, nil
	}
	summarize := func(value adapterCandidate) VersionedSummary {
		summaries++
		return value.summary
	}
	got, err := SelectWithLeadingErase(layout, read, observe, readCandidate, summarize)
	if err != nil || got != candidate || reads != 2 || observes != 1 || summaries != 1 {
		t.Fatalf("selection=%#v err=%v reads=%d observes=%d summaries=%d", got, err, reads, observes, summaries)
	}
}

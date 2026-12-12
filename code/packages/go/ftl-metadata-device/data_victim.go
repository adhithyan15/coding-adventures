package ftlmetadatadevice

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlerasebudget "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-budget"
	ftlerasevictim "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-victim"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
)

// SelectDataVictim ranks a data block using current page roles and the
// metadata, retirement, incomplete-erase and erase-budget fences. It is
// read-only; callers must carry the same policy into the subsequent lifecycle.
func SelectDataVictim(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
) (ftlerasevictim.CopyAwareVictim, bool, error) {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return ftlerasevictim.CopyAwareVictim{}, false, err
	}

	observation, err := device.ObserveReclamation()
	if err != nil {
		return ftlerasevictim.CopyAwareVictim{}, false, err
	}
	if observation.Active {
		return ftlerasevictim.CopyAwareVictim{}, false, ftlnandrelocation.ErrEvacuationActive
	}

	states := make([]ftlerasebudget.State, len(observation.Blocks))
	for block, progress := range observation.Blocks {
		states[block] = ftlerasebudget.State{
			CompletedErases: progress.CompletedErases,
			IncompleteErase: progress.IncompleteErase,
		}
	}
	budget, err := ftlerasebudget.Assess(states, observation.MaxCompletedErases)
	if err != nil {
		return ftlerasevictim.CopyAwareVictim{}, false, err
	}

	destinationExcluded := fences.DataExcluded
	victimExcluded := append([]bool(nil), fences.DataExcluded...)
	for block, progress := range observation.Blocks {
		if progress.IncompleteErase {
			destinationExcluded[block] = true
		}
		if budget[block].Eligibility != ftlerasebudget.Ready {
			victimExcluded[block] = true
		}
	}
	return ftlerasevictim.SelectCopyAwareWithFences(
		observation.PhysicalStatus,
		observation.PagesPerBlock,
		victimExcluded,
		destinationExcluded,
	)
}

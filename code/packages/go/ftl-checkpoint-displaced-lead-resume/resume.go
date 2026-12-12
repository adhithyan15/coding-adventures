// Package ftlcheckpointdisplacedleadresume applies one warm retry cut to an
// incomplete displaced checkpoint lead.
package ftlcheckpointdisplacedleadresume

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointdisplacedleadqualification "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-qualification"
	ftlcheckpointdisplacedleadresumequalification "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-resume-qualification"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// Result retains the exact warm qualification and lower erase receipt.
// Attempted distinguishes a lower BeforeAccept on block zero from no call.
type Result struct {
	Qualification ftlcheckpointdisplacedleadqualification.Result
	Attempted     bool
	Erase         ftlnandrelocation.EraseReceipt
}

// Resume qualifies the retained incomplete lead and applies one lower cut.
// The caller must keep the immutable device and other inputs stable through
// return. Qualification refusals have a zero result; after qualification the
// lower device, receipt and error are returned unchanged.
func Resume(
	device ftlnandrelocation.Device,
	metadata ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	bankA, bankB []int64,
	cut ftlnandrelocation.EraseCut,
) (ftlnandrelocation.Device, Result, error) {
	qualification, err := ftlcheckpointdisplacedleadresumequalification.QualifyWarm(
		device, metadata, ledger, profile, bankA, bankB,
	)
	if err != nil {
		return device, Result{}, err
	}
	latest, receipt, eraseErr := device.EraseBlock(qualification.LeadBlock, cut)
	return latest, Result{Qualification: qualification, Attempted: true, Erase: receipt}, eraseErr
}

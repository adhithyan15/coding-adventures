// Package ftlcheckpointdisplacedleaderase begins reclamation of one
// qualified predecessor checkpoint lead with the ordinary NAND erase law.
package ftlcheckpointdisplacedleaderase

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointdisplacedleadqualification "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-qualification"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// Result retains the read-only qualification and the exact lower erase
// receipt. Attempted is explicit because a BeforeAccept attempt on block zero
// has an all-zero-valued receipt.
type Result struct {
	Qualification ftlcheckpointdisplacedleadqualification.Result
	Attempted     bool
	Erase         ftlnandrelocation.EraseReceipt
}

// Erase qualifies and then issues exactly one erase command for the intact
// predecessor checkpoint lead. Inputs and device access must remain stable
// until this synchronous call returns.
//
// A qualification refusal returns the input device and a zero Result. Once
// the lower call is made, the result retains the qualification even when
// EraseBlock refuses. For every accepted power-cut outcome, the returned
// device is the latest immutable state from EraseBlock, including a fully
// erased block whose acknowledgement was lost.
func Erase(
	device ftlnandrelocation.Device,
	metadata ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	bankA, bankB []int64,
	cut ftlnandrelocation.EraseCut,
) (ftlnandrelocation.Device, Result, error) {
	qualification, err := ftlcheckpointdisplacedleadqualification.Qualify(
		device,
		metadata,
		ledger,
		profile,
		bankA,
		bankB,
	)
	if err != nil {
		return device, Result{}, err
	}

	latest, receipt, eraseErr := device.EraseBlock(qualification.LeadBlock, cut)
	return latest, Result{
		Qualification: qualification,
		Attempted:     true,
		Erase:         receipt,
	}, eraseErr
}

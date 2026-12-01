// Package ftlcheckpointbankpublish programs one preflighted NAND checkpoint bank.
package ftlcheckpointbankpublish

import (
	"errors"

	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
)

var (
	ErrNilReader             = errors.New("checkpoint bank publish: nil page reader")
	ErrNilProgram            = errors.New("checkpoint bank publish: nil page programmer")
	ErrBankNotErased         = errors.New("checkpoint bank publish: target bank is not erased")
	ErrProgramUnacknowledged = errors.New("checkpoint bank publish: program was not acknowledged")
)

// ProgramPage applies one planned payload to a physical slot.
type ProgramPage func(slot ftlmetadatacheckpointlayout.Slot, payload [53]byte) (acknowledged bool, err error)

// Receipt counts attempted program callbacks and clean acknowledgements.
type Receipt struct {
	Attempted    int
	Acknowledged int
}

// Publish preflights every page in the selected bank before programming any
// checkpoint fragments or its final authority. The caller holds exclusive
// media access for the whole operation.
func Publish(
	area ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	generation uint64,
	snapshot ftlcheckpointrecord.Record,
	suffixSlots int64,
	read ftlcheckpointbankreader.ReadPage,
	program ProgramPage,
) (Receipt, error) {
	plan, err := ftlcheckpointbankpublicationplan.Compose(area, bank, generation, snapshot, suffixSlots)
	if err != nil {
		return Receipt{}, err
	}
	return publishPlan(area, bank, plan, read, program, nil)
}

// PublishSuccessor preflights a complete target bank before programming a
// version-two successor checkpoint and its guarded authority. The caller holds
// exclusive media access for the whole operation.
func PublishSuccessor(
	area ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	generation uint64,
	snapshot ftlcheckpointrecord.Record,
	suffixSlots int64,
	predecessor ftlcheckpointbankpublicationplan.Predecessor,
	read ftlcheckpointbankreader.ReadPage,
	program ProgramPage,
) (Receipt, error) {
	plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(area, bank, generation, snapshot, suffixSlots, predecessor)
	if err != nil {
		return Receipt{}, err
	}
	return publishPlan(area, bank, plan, read, program, nil)
}

// PublishFramedSuccessor preflights and programs a codec-validated checkpoint
// frame with its exact mixed sequence and a version-two guarded authority.
// The caller holds exclusive media access and keeps frame stable throughout.
func PublishFramedSuccessor(
	area ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	generation uint64,
	frame []byte,
	mixedSequence uint64,
	suffixSlots int64,
	predecessor ftlcheckpointbankpublicationplan.Predecessor,
	read ftlcheckpointbankreader.ReadPage,
	program ProgramPage,
) (Receipt, error) {
	plan, err := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, bank, generation, frame, mixedSequence, suffixSlots, predecessor)
	if err != nil {
		return Receipt{}, err
	}
	frameLength := int64(len(frame))
	return publishPlan(area, bank, plan, read, program, &frameLength)
}

func publishPlan(
	area ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	plan ftlcheckpointbankpublicationplan.Plan,
	read ftlcheckpointbankreader.ReadPage,
	program ProgramPage,
	framedLength *int64,
) (Receipt, error) {
	if read == nil {
		return Receipt{}, ErrNilReader
	}
	if program == nil {
		return Receipt{}, ErrNilProgram
	}

	var frameLength int64
	var err error
	if framedLength == nil {
		frameLength, err = ftlcheckpointrecord.DeclaredLength(plan.Writes[0].Payload[:])
		if err != nil {
			return Receipt{}, err
		}
	} else {
		frameLength = *framedLength
	}
	capacity, err := area.SuffixCapacity(bank, frameLength)
	if err != nil {
		return Receipt{}, err
	}
	reservation, err := area.Reserve(bank, frameLength, capacity)
	if err != nil {
		return Receipt{}, err
	}

	check := func(slot ftlmetadatacheckpointlayout.Slot) error {
		page, readErr := read(slot)
		if readErr != nil {
			return readErr
		}
		_, slotState, inspectErr := ftlmappingrecordpage.InspectEnvelope(page)
		if inspectErr != nil {
			return inspectErr
		}
		if slotState != ftlmappingrecordpage.Erased {
			return ErrBankNotErased
		}
		return nil
	}
	for _, slot := range reservation.Fragments {
		if err := check(slot); err != nil {
			return Receipt{}, err
		}
	}
	if err := check(reservation.Authority); err != nil {
		return Receipt{}, err
	}
	for _, slot := range reservation.Suffix {
		if err := check(slot); err != nil {
			return Receipt{}, err
		}
	}

	var receipt Receipt
	for _, write := range plan.Writes {
		receipt.Attempted++
		acknowledged, programErr := program(write.Slot, write.Payload)
		if programErr != nil {
			return receipt, programErr
		}
		if !acknowledged {
			return receipt, ErrProgramUnacknowledged
		}
		receipt.Acknowledged++
	}
	return receipt, nil
}

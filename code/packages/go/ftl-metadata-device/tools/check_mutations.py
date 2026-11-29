"""Run clean-controlled mutations for metadata-device transition adapters."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
FILES = (
    "go.mod",
    "erase_intent_program.go",
    "metadata_erase_intent_test.go",
    "record_observation.go",
    "metadata_record_observation_test.go",
    "device.go",
    "device_test.go",
    "metadata_slot_test.go",
    "metadata_program_test.go",
    "erase_data_test.go",
    "data_victim.go",
    "data_victim_test.go",
    "protected_data_evacuation.go",
    "protected_data_evacuation_test.go",
    "start_data_erase.go",
    "start_data_erase_test.go",
    "metadata_append_window.go",
    "metadata_append_window_test.go",
    "captured_metadata_window.go",
    "captured_metadata_window_test.go",
    "publish_data_erase_intent.go",
    "publish_data_erase_intent_test.go",
    "settled_recovery.go",
    "settled_recovery_test.go",
    "quiet_checkpoint.go",
    "quiet_checkpoint_test.go",
    "reopen_recovery.go",
    "reopen_recovery_test.go",
    "durable_write.go",
    "durable_write_test.go",
    "checkpoint_program.go",
    "checkpoint_program_test.go",
)
DEPENDENCIES = (
    "ftl-allocation-retirement",
    "ftl-erase-intent-selector",
    "ftl-erase-intent-set",
    "ftl-erase-role-evidence",
    "ftl-erase-budget",
    "ftl-erase-victim",
    "ftl-evacuation-plan",
    "ftl-metadata-fences",
    "ftl-metadata-layout",
    "ftl-metadata-record-reader",
    "ftl-metadata-record-slot",
    "ftl-metadata-replay-order",
    "ftl-mapping-replay-sequence",
    "ftl-mapping-replay-owners",
    "ftl-terminal-owner",
    "ftl-metadata-slot-reader",
    "ftl-mapping-record",
    "ftl-mapping-record-page",
    "ftl-nand-relocation",
    "ftl-page-map",
    "ftl-protected-erase-intent",
    "ftl-read-faults",
    "ftl-erase-intent-record",
    "ftl-retirement-controller",
    "nand-block-erase-cuts",
    "nand-factory-bad-blocks",
    "nand-in-service-read-faults",
    "nand-page-program-cuts",
)
MUTATIONS = (
    (
        "encode-before-composition-guard",
        "TestProgramMetadataSlotCompositionGuardPrecedesEncoding",
        "composition guard must precede encoding",
        "if err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, err\n\t}",
        "if _, err := ftlmappingrecordpage.EncodeSlot(record); err != nil {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, err\n\t}\n\tif err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, err\n\t}",
    ),
    (
        "skip-current-slot-readability",
        "TestProgramMetadataSlotUnreadableBeforeEncoding",
        "unreadable page must refuse before encoding",
        "if err := profile.CheckRead(int(block), int(page)); err != nil {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, err\n\t}",
        "if false {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, nandinservicereadfaults.ErrBlockUnavailable\n\t}",
    ),
    (
        "override-requested-cut",
        "TestProgramMetadataSlotForwardsExactCutAndPayload",
        "prefix changed byte",
        "return device.ProgramUnownedPage(block, page, payload[:], cut)",
        "return device.ProgramUnownedPage(block, page, payload[:], ftlnandrelocation.Cut{Kind: cut.Kind + 1})",
    ),
    (
        "replace-encoded-payload",
        "TestProgramMetadataSlotForwardsExactCutAndPayload",
        "selected page byte/state=",
        "return device.ProgramUnownedPage(block, page, payload[:], cut)",
        "copy(payload[:], erasedMetadataPayload())\n\treturn device.ProgramUnownedPage(block, page, payload[:], cut)",
    ),
    (
        "drop-metadata-page-mask",
        "TestWriteDataDelegatesEveryCutAndPreservesMetadataMedia",
        "wrapper=(receipt",
        "if !excluded {",
        "if excluded {",
    ),
    (
        "ignore-device-block-count",
        "TestCompositionAndDeviceErrorPrecedence",
        "device geometry must precede operation validation",
        "geometry.PagesPerBlock != fences.PagesPerBlock || len(geometry.Blocks) != len(fences.DataExcluded)",
        "geometry.PagesPerBlock != fences.PagesPerBlock",
    ),
    (
        "replace-device-on-write-refusal",
        "TestNoSpaceAndDelegatedRefusalsPreserveInput",
        "device snapshots differ",
        "return device.WriteExcluding(logical, payload, cut, pageFence)",
        "next, receipt, err := device.WriteExcluding(logical, payload, cut, pageFence)\n\tif err != nil {\n\t\treturn ftlnandrelocation.Device{}, receipt, err\n\t}\n\treturn next, receipt, nil",
    ),
    (
        "discard-lower-write-receipt",
        "TestWriteDataDelegatesEveryCutAndPreservesMetadataMedia",
        "wrapper=(receipt",
        "return device.WriteExcluding(logical, payload, cut, pageFence)",
        "return device.WriteExcluding(logical, payload, ftlnandrelocation.Cut{}, pageFence)",
    ),
    (
        "omit-metadata-copy-destination-mask",
        "TestCopyNextDataMetadataBlockIsLowestFreeDestination",
        "beyond metadata block",
        "cut, fences.Metadata)",
        "cut, make([]bool, len(fences.Metadata)))",
    ),
    (
        "discard-copy-cut-result",
        "TestCopyNextDataMatchesExplicitMetadataDestinationFence",
        "device snapshots differ",
        "cut, fences.Metadata)",
        "ftlnandrelocation.Cut{}, fences.Metadata)",
    ),
    (
        "replace-device-on-copy-refusal",
        "TestCopyNextDataCompositionAndGeometryPrecedeTargetAndCut",
        "device snapshots differ",
        "return ftlretirementcontroller.CopyNextExcluding(device, ledger, block, cut, fences.Metadata)",
        "next, receipt, err := ftlretirementcontroller.CopyNextExcluding(device, ledger, block, cut, fences.Metadata)\n\tif err != nil {\n\t\treturn ftlnandrelocation.Device{}, receipt, err\n\t}\n\treturn next, receipt, nil",
    ),
    (
        "accept-live-owner-in-reserved-metadata",
        "TestObserveMetadataSlotReturnsFirstReservedBlockWithOwner",
        "first reservation owner result=",
        "if live != 0 {",
        "if live < 0 {",
    ),
    (
        "ignore-current-read-fault-profile",
        "TestObserveMetadataSlotReadsErasedSpentAndCommittedSlots",
        "erased slot=",
        "return ftlmetadataslotreader.ObserveSlot(evidence, profile, block, page)",
        "return ftlmetadataslotreader.ObserveSlot(evidence, nandinservicereadfaults.Profile{}, block, page)",
    ),
    (
        "observe-the-next-page-instead-of-selected-slot",
        "TestObserveMetadataSlotReadsErasedSpentAndCommittedSlots",
        "erased slot=",
        "return ftlmetadataslotreader.ObserveSlot(evidence, profile, block, page)",
        "return ftlmetadataslotreader.ObserveSlot(evidence, profile, block, page+1)",
    ),
    (
        "erase-committed-metadata-as-data",
        "TestEraseDataBlockProtectsCommittedMetadataBeforeRawErase",
        "metadata exclusion must precede raw checks",
        "device.go",
        "if fences.DataExcluded[int(block)] {\n\t\treturn ErrDataReclamationBlockExcluded\n\t}",
        "if false {\n\t\treturn ErrDataReclamationBlockExcluded\n\t}",
    ),
    (
        "validate-erase-cut-before-block-fence",
        "TestEraseDataBlockProtectsCommittedMetadataBeforeRawErase",
        "metadata exclusion must precede raw checks",
        "device.go",
        "if err := qualifyDataErase(device, layout, ledger, block); err != nil {\n\t\treturn device, ftlnandrelocation.EraseReceipt{}, err\n\t}",
        "if err := qualifyDataErase(device, layout, ledger, block); err != nil && block < 0 {\n\t\treturn device, ftlnandrelocation.EraseReceipt{}, err\n\t}",
    ),
    (
        "ignore-retirement-status-fence",
        "TestEraseDataBlockPrecedenceAndAllExcludedStatuses",
        "excluded ",
        "device.go",
        "if fences.DataExcluded[int(block)] {\n\t\treturn ErrDataReclamationBlockExcluded\n\t}",
        "if fences.Metadata[int(block)] {\n\t\treturn ErrDataReclamationBlockExcluded\n\t}",
    ),
    (
        "misclassify-signed-block-refusal",
        "TestEraseDataBlockPrecedenceAndAllExcludedStatuses",
        "want invalid FTL erase-block index",
        "device.go",
        "if block < 0 || block >= int64(len(fences.DataExcluded)) {\n\t\treturn ftlnandrelocation.ErrInvalidBlockIndex\n\t}",
        "if block < 0 || block >= int64(len(fences.DataExcluded)) {\n\t\treturn ErrDataReclamationBlockExcluded\n\t}",
    ),
    (
        "accept-active-data-victim-selection",
        "TestSelectDataVictimRefusalPrecedenceAndZeroValues",
        "refusal precedence mismatch: got <nil>, want an evacuation is already active",
        "data_victim.go",
        "if observation.Active {\n\t\treturn ftlerasevictim.CopyAwareVictim{}, false, ftlnandrelocation.ErrEvacuationActive\n\t}",
        "if false {\n\t\treturn ftlerasevictim.CopyAwareVictim{}, false, ftlnandrelocation.ErrEvacuationActive\n\t}",
    ),
    (
        "admit-incomplete-erase-as-copy-destination",
        "TestSelectDataVictimExcludesIncompleteDestinationExtent",
        "incomplete erase destination admitted victim",
        "data_victim.go",
        "if progress.IncompleteErase {\n\t\t\tdestinationExcluded[block] = true\n\t\t}",
        "if progress.IncompleteErase {\n\t\t\tdestinationExcluded[block] = false\n\t\t}",
    ),
    (
        "select-exhausted-erase-budget-victim",
        "TestSelectDataVictimExcludesAnExhaustedCandidate",
        "exhausted block remained a victim",
        "data_victim.go",
        "if budget[block].Eligibility != ftlerasebudget.Ready {\n\t\t\tvictimExcluded[block] = true\n\t\t}",
        "if budget[block].Eligibility != ftlerasebudget.Ready {\n\t\t\tvictimExcluded[block] = victimExcluded[block]\n\t\t}",
    ),
    (
        "drop-metadata-and-ledger-victim-fences",
        "TestSelectDataVictimCombinesMetadataAndRetirementFences",
        "ledger-excluded block remained eligible victim",
        "data_victim.go",
        "victimExcluded := append([]bool(nil), fences.DataExcluded...)",
        "victimExcluded := make([]bool, len(fences.DataExcluded))",
    ),
    (
        "accept-protected-data-evacuation-target",
        "TestProtectedDataEvacuationCompositionSourceAndTargetPrecedence",
        "begin got=",
        "protected_data_evacuation.go",
        "if dataExcluded[int(block)] {\n\t\treturn ErrDataReclamationBlockExcluded\n\t}",
        "if false {\n\t\treturn ErrDataReclamationBlockExcluded\n\t}",
    ),
    (
        "drop-protected-evacuation-copy-mask",
        "TestProtectedDataEvacuationPrefixShortageAndPolicyChange",
        "six-page prefix receipt=",
        "protected_data_evacuation.go",
        "return device.CopyNextEvacuationPageExcluding(cut, fences.DataExcluded)",
        "return device.CopyNextEvacuationPageExcluding(cut, make([]bool, len(fences.DataExcluded)))",
    ),
    (
        "copy-into-currently-protected-target",
        "TestProtectedDataEvacuationCompositionSourceAndTargetPrecedence",
        "changed source policy copy=",
        "protected_data_evacuation.go",
        "if err := validateDataEvacuationTarget(fences.DataExcluded, progress.Block); err != nil {\n\t\treturn device, ftlnandrelocation.EvacuationCopyReceipt{}, err\n\t}",
        "if progress.Block < 0 {\n\t\treturn device, ftlnandrelocation.EvacuationCopyReceipt{}, ftlnandrelocation.ErrInvalidBlockIndex\n\t}",
    ),
    (
        "finish-currently-protected-target",
        "TestProtectedDataEvacuationCompositionSourceAndTargetPrecedence",
        "changed source policy finish=",
        "protected_data_evacuation.go",
        "if err := validateDataEvacuationTarget(fences.DataExcluded, progress.Block); err != nil {\n\t\treturn device, ftlnandrelocation.EraseReceipt{}, err\n\t}",
        "if err := validateDataEvacuationTarget(fences.DataExcluded, progress.Block); err != nil && len(fences.DataExcluded) == 0 {\n\t\treturn device, ftlnandrelocation.EraseReceipt{}, err\n\t}",
    ),
    (
        "skip-erase-intent-slot-protection",
        "TestProgramEraseIntentSlotCompositionGuardPrecedesEncoding",
        "composition guard must precede erase-intent encoding",
        "erase_intent_program.go",
        "if err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, err\n\t}",
        "if false {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, ftlmetadatalayout.ErrUnconfigured\n\t}",
    ),
    (
        "commit-full-erase-intent-frame-prefix",
        "TestProgramEraseIntentSlotFullFramePrefixRemainsSpent",
        "full-frame prefix became visible",
        "erase_intent_program.go",
        "return device.ProgramUnownedPage(block, page, payload[:], cut)",
        "if cut.Kind == 1 && cut.PrefixBytes == 52 {\n\t\tcut.Kind = 2\n\t\tcut.PrefixBytes = 0\n\t}\n\treturn device.ProgramUnownedPage(block, page, payload[:], cut)",
    ),
    (
        "skip-mixed-record-slot-qualification",
        "TestObserveMetadataRecordQualificationPrecedesReadAndDecode",
        "qualification must precede mixed record read",
        "record_observation.go",
        "if err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {\n\t\treturn ftlmetadatarecordreader.Observation{}, err\n\t}",
        "if false {\n\t\treturn ftlmetadatarecordreader.Observation{}, ftlmetadatalayout.ErrUnconfigured\n\t}",
    ),
    (
        "replace-physical-generation-with-target-generation",
        "TestObserveMetadataRecordKeepsTargetGenerationSeparateAndDetachesMask",
        "physical generation and target identity collapsed",
        "record_observation.go",
        "return ftlmetadatarecordreader.ObserveSlot(evidence, profile, block, page)",
        "observation, err := ftlmetadatarecordreader.ObserveSlot(evidence, profile, block, page)\n\tif err == nil {\n\t\tobservation.CompletedErases = observation.Slot.EraseIntent.CompletedErases\n\t}\n\treturn observation, err",
    ),
    (
        "skip-selected-metadata-generation-provenance",
        "TestStartDataEraseWithIntentDetectsReplacedMetadataGeneration",
        "want metadata-generation refusal",
        "start_data_erase.go",
        "if reread.CompletedErases != selected.CompletedErases {",
        "if reread.CompletedErases == selected.CompletedErases {",
    ),
    (
        "skip-fresh-capture-comparison",
        "TestStartDataEraseWithIntentRejectsFreshCaptureDrift",
        "fresh capture drift",
        "start_data_erase.go",
        "if err := ftlprotectederaseintent.CheckCapturedIntent(reread, capture); err != nil {",
        "if false {",
    ),
    (
        "stop-at-first-erased-metadata-slot",
        "TestReadAppendWindowRejectsSpentOrCommittedAfterErased",
        "append hole window=",
        "metadata_append_window.go",
        """if !window.HasNext {
					window.Next = address
					window.HasNext = true
				}""",
        """if !window.HasNext {
					window.Next = address
					window.HasNext = true
					return window, nil
				}""",
    ),
    (
        "admit-committed-slot-after-erased-gap",
        "TestReadAppendWindowRejectsSpentOrCommittedAfterErased",
        "append hole window=",
        "metadata_append_window.go",
        """if window.HasNext {
					return MetadataAppendWindow{}, ErrMetadataSlotAfterErased
				}
				cursor, outcome, admitErr := ftlmetadatareplayorder.Admit(window.Cursor, observation.Slot)""",
        """if false {
					return MetadataAppendWindow{}, ErrMetadataSlotAfterErased
				}
				cursor, outcome, admitErr := ftlmetadatareplayorder.Admit(window.Cursor, observation.Slot)""",
    ),
    (
        "count-exact-duplicate-as-new-record",
        "TestReadAppendWindowDuplicateAcrossBlockBoundaryAndDetachedMask",
        "cross-block duplicate window=",
        "metadata_append_window.go",
        """if outcome.Kind == ftlmetadatareplayorder.Accepted {
					window.Accepted = append(window.Accepted, observation)
				}""",
        """if outcome.Kind == ftlmetadatareplayorder.Accepted || outcome.Kind == ftlmetadatareplayorder.Duplicate {
					window.Accepted = append(window.Accepted, observation)
				}""",
    ),
    (
        "reuse-intent-without-current-role-check",
        "TestPublishDataEraseIntentRejectsAmbiguousAndStaleRoles",
        "stale authority=",
        "publish_data_erase_intent.go",
        "if checkErr := ftlprotectederaseintent.CheckCapturedIntent(selection.Record, capture); checkErr != nil {",
        "if checkErr := ftlprotectederaseintent.CheckCapturedIntent(selection.Record, capture); checkErr != nil && len(capture.Stale) == 0 {",
    ),
    (
        "restart-sequence-at-one-after-mapping-prefix",
        "TestPublishDataEraseIntentUsesCurrentWindowAndSequence",
        "mapping-sequence advancement publication=",
        "publish_data_erase_intent.go",
        "sequence, err := window.Cursor.NextSequence()\n\tif err != nil {\n\t\treturn device, EraseIntentPublication{}, err\n\t}",
        "sequence := uint64(1)",
    ),
    (
        "publish-without-erased-metadata-slot",
        "TestPublishDataEraseIntentWindowFullAndCapturePrecedence",
        "full window=",
        "publish_data_erase_intent.go",
        """if !window.HasNext {
		return device, EraseIntentPublication{}, ErrMetadataWindowFull
	}""",
        """if false {
		return device, EraseIntentPublication{}, ErrMetadataWindowFull
	}""",
    ),
    (
        "append-on-ambiguous-current-authority",
        "TestPublishDataEraseIntentRejectsAmbiguousAndStaleRoles",
        "ambiguous authority=",
        "publish_data_erase_intent.go",
        """if err != ftleraseintentselector.ErrMissingIntent {
		return device, EraseIntentPublication{}, err
	}""",
        """if false {
		return device, EraseIntentPublication{}, err
	}""",
    ),
    (
        "treat-after-media-write-as-not-durable",
        "TestPublishDataEraseIntentEveryProgramCutAndRestart",
        "cut={Kind:2 PrefixBytes:0} publish=",
        "publish_data_erase_intent.go",
        "Durable:  cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete,",
        "Durable:  cut.Kind == nandpageprogramcuts.Complete,",
    ),
    (
        "skip-captured-slot-classification",
        "TestReadCapturedMetadataWindowHandlesDuplicatesIncompleteAndMalformed",
        "duplicate retry parity window=",
        "captured_metadata_window.go",
        "return ftlmetadatarecordreader.ObserveSlot(media.Blocks[int(block)], profile, block, page)",
        "return ftlmetadatarecordreader.Observation{}, nil",
    ),
    (
        "ignore-captured-read-profile",
        "TestReadCapturedMetadataWindowPreservesTailReadAndFirstError",
        "erased suffix still read:",
        "captured_metadata_window.go",
        "return ftlmetadatarecordreader.ObserveSlot(media.Blocks[int(block)], profile, block, page)",
        "return ftlmetadatarecordreader.ObserveSlot(media.Blocks[int(block)], nandinservicereadfaults.Profile{}, block, page)",
    ),
    (
        "derive-interrupted-stale-role-from-cut-marker",
        "TestPrepareCapturedRecoveryPreservesMixedRanksAndInterruptedRoles",
        "settled snapshot=",
        "settled_recovery.go",
        "roles := bindings[bindingIndex].Roles",
        "roles := bindings[bindingIndex].Roles\n\t\t\tfor pageIndex, page := range block.Pages {\n\t\t\t\tif page.Programmed { roles[pageIndex] = ftlpagemap.Stale } else { roles[pageIndex] = ftlpagemap.Free }\n\t\t\t}",
    ),
    (
        "discard-projected-logical-to-physical-map",
        "TestPrepareCapturedRecoveryPreservesMixedRanksAndInterruptedRoles",
        "prepare captured mixed history:",
        "settled_recovery.go",
        "snapshot.LogicalToPhysical[int(owner.Logical)] = owner.Physical",
        "snapshot.LogicalToPhysical[int(owner.Logical)] = -1",
    ),
    (
        "resume-without-current-data-erase-fence",
        "TestReopenCapturedPreservesGuardPrecedenceAndZeroResults",
        "metadata refusal must precede cut",
        "reopen_recovery.go",
        "if err := qualifyDataErase(device.device, device.layout, device.ledger, block); err != nil {\n\t\treturn device, ftlnandrelocation.EraseReceipt{}, err\n\t}",
        "if false {\n\t\treturn device, ftlnandrelocation.EraseReceipt{}, ErrDataReclamationBlockExcluded\n\t}",
    ),
    (
        "resume-a-completed-erase-generation",
        "TestReopenCapturedPreservesGuardPrecedenceAndZeroResults",
        "completed target refusal",
        "reopen_recovery.go",
        "if !progress.Blocks[int(block)].IncompleteErase {\n\t\treturn device, ftlnandrelocation.EraseReceipt{}, ErrNoInterruptedErase\n\t}",
        "if !progress.Blocks[int(block)].IncompleteErase && false {\n\t\treturn device, ftlnandrelocation.EraseReceipt{}, ErrNoInterruptedErase\n\t}",
    ),
    (
        "publish-before-metadata-marker",
        "TestDurableWriteEveryMappingCutReopensExactPublication",
        "uncommitted cut exposed record",
        "durable_write.go",
        "metadataAddress.Block, metadataAddress.Page, record, cut.Mapping,",
        "metadataAddress.Block, metadataAddress.Page, record, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia},",
    ),
    (
        "use-wrong-prior-publication-rank",
        "TestDurableWriteUsesPriorPublicationFromMixedWindow",
        "equal-byte write receipt=",
        "durable_write.go",
        "return accepted.Slot.Mapping.Sequence",
        "return accepted.Slot.Mapping.Sequence - 1",
    ),
    (
        "sequence-exhaustion-after-data-write",
        "TestDurableWriteRestoredSequencePreflightBeforeData",
        "max-rank write must refuse before data mutation",
        "durable_write.go",
        "	sequence, err := window.Cursor.NextSequence()\n	if err != nil {\n		return device.device, DurableWriteReceipt{}, err\n	}\n	metadataAddress := window.Next\n	dataDevice, dataReceipt, err := WriteData(device.device, device.layout, device.ledger, logical, payload, cut.Data)\n	if err != nil {\n		return device.device, DurableWriteReceipt{}, err\n	}",
        "	metadataAddress := window.Next\n	dataDevice, dataReceipt, err := WriteData(device.device, device.layout, device.ledger, logical, payload, cut.Data)\n	if err != nil {\n		return device.device, DurableWriteReceipt{}, err\n	}\n	sequence, err := window.Cursor.NextSequence()\n	if err != nil {\n		return dataDevice, DurableWriteReceipt{}, err\n	}",
    ),
    (
        "check-exhaustion-before-intent-reuse",
        "TestPublishDataEraseIntentRestoredSequencePreflightAndReuse",
        "existing authority must be reused at maximum cursor",
        "publish_data_erase_intent.go",
        "if err == nil {\n		capture, captureErr := device.CaptureEraseIntent(block, selection.Sequence)",
        "if err == nil {\n		if _, sequenceErr := window.Cursor.NextSequence(); sequenceErr != nil {\n			return device, EraseIntentPublication{}, sequenceErr\n		}\n		capture, captureErr := device.CaptureEraseIntent(block, selection.Sequence)",
    ),
    (
        "discard-current-erase-authority-before-checkpoint",
        "TestCaptureQuietCheckpointKeepsCurrentIntentAndInterruptedEraseInWindow",
        "current generation intent must remain in old stream",
        "quiet_checkpoint.go",
        "intent.Block == int64(blockIndex) && intent.CompletedErases == block.CompletedErases",
        "intent.Block == int64(blockIndex) && false && intent.CompletedErases == block.CompletedErases",
    ),
    (
        "select-last-mapping-instead-of-last-mixed-record",
        "TestCaptureQuietCheckpointPreservesLowerOwnerAndIntentRefusals",
        "obsolete intent should remain as watermark",
        "quiet_checkpoint.go",
        "last := prepared.Window.Accepted[len(prepared.Window.Accepted)-1].Slot",
        "last := ftlmetadatarecordslot.Observation{}\n\tfor index := len(prepared.Window.Accepted) - 1; index >= 0; index-- {\n\t\tcandidate := prepared.Window.Accepted[index].Slot\n\t\tif candidate.Family == ftlmetadatarecordslot.Mapping {\n\t\t\tlast = candidate\n\t\t\tbreak\n\t\t}\n\t}",
    ),
    (
        "skip-checkpoint-reserved-owner-fence",
        "TestCleanProgramCheckpointSlotUsesOwnerFenceControl",
        "checkpoint program accepted live reserved metadata owner",
        "checkpoint_program.go",
        "if err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, err\n\t}",
        "if false {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, ftlmetadatalayout.ErrUnconfigured\n\t}",
    ),
    (
        "ignore-checkpoint-protected-read-error",
        "TestCleanProgramCheckpointSlotChecksProtectedReadControl",
        "protected read must precede checkpoint marker",
        "checkpoint_program.go",
        "if err := profile.CheckRead(int(block), int(page)); err != nil {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, err\n\t}",
        "if false {\n\t\treturn device, ftlnandrelocation.UnownedProgramReceipt{}, nandinservicereadfaults.ErrBlockUnavailable\n\t}",
    ),
)


def replace_one(path: Path, old: str, new: str) -> None:
    source = path.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise RuntimeError(f"expected exactly one mutation anchor in {path.name}: {old!r}")
    path.write_text(source.replace(old, new, 1), encoding="utf-8")


def copy_module(source: Path, destination: Path) -> None:
    if not destination.exists():
        shutil.copytree(source, destination, ignore=shutil.ignore_patterns(".git", "_build", "target"))


def materialize(destination: Path) -> Path:
    destination.mkdir(parents=True)
    for name in FILES:
        shutil.copy2(PACKAGE / name, destination / name)
    source_root = PACKAGE.parent
    for name in DEPENDENCIES:
        copy_module(source_root / name, destination.parent / name)
    return destination


def run(go: str, directory: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command.extend(("-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(command, cwd=directory, env=environment, text=True, capture_output=True, check=False)


def main() -> int:
    go = os.environ.get("GO", "go")
    selected = os.environ.get("MUTATION_FILTER")
    mutations = MUTATIONS
    if selected:
        names = set(selected.split(","))
        unknown = names - {mutation[0] for mutation in MUTATIONS}
        if unknown:
            raise RuntimeError(f"unknown mutation names: {', '.join(sorted(unknown))}")
        mutations = tuple(mutation for mutation in MUTATIONS if mutation[0] in names)
    with tempfile.TemporaryDirectory(prefix="ftl-metadata-device-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError("clean control failed:\n" + baseline.stdout + baseline.stderr)
        print("clean control passed")
        shutil.rmtree(clean)
        for mutation in mutations:
            if len(mutation) == 5:
                name, test, witness, old, new = mutation
                relative_file = "device.go"
            else:
                name, test, witness, relative_file, old, new = mutation
            variant = materialize(root / name)
            replace_one(variant / relative_file, old, new)
            result = run(go, variant, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} missed its intended assertion:\n{output}")
            print(f"killed {name}: {witness}")
            shutil.rmtree(variant)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

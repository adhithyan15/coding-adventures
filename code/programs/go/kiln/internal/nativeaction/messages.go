package nativeaction

// messages.go -- every sentence the nativeaction package writes, in one place.
//
// KILN18 §3.5.1 keeps kiln off the fmt package (issue #21842). Every error
// here was fmt.Errorf of a constant with no verbs, which writes the
// constant unchanged, so errors.New(msgX) writes the same bytes: neither
// carries a cause, and neither unwraps.  The one number this package
// writes (writer.integer) uses strconv.FormatInt, which is what %d writes
// for an int64.
//
// TestMessagesMatchTheFmtOutput checks every constant against the fmt call
// it replaced.  Keeping the sentences here is also where a translation
// would start.

// The words.  A message names what failed, never a value from the input.
const (
	msgEncodedLengthOverflow        = "encoded length overflow"
	msgInvalidUTF8                  = "invalid UTF-8"
	msgNegativeInteger              = "negative integer"
	msgUnjoinedSourceInput          = "unjoined source input"
	msgSnapshotEligibility          = "snapshot eligibility"
	msgSnapshotIdentity             = "snapshot identity"
	msgPhaseStructure               = "phase structure"
	msgBuildProducts                = "build products"
	msgStepEligibility              = "step eligibility"
	msgSourceInputMode              = "source input mode"
	msgSourceInputJoin              = "source input join"
	msgProductInput                 = "product input"
	msgRecipeSize                   = "recipe size"
	msgPreimageSizeOverflow         = "preimage size overflow"
	msgPreimageSize                 = "preimage size"
	msgRecipeEncoding               = "recipe encoding"
	msgInvalidPhase                 = "invalid phase"
	msgNilPrepared                  = "nil prepared"
	msgExpectedIdentityBounds       = "expected identity bounds"
	msgExpectedRunnerMode           = "expected runner mode"
	msgExpectedSourceCount          = "expected source count"
	msgExpectedSourceBounds         = "expected source bounds"
	msgExpectedSourceOrder          = "expected source order"
	msgExpectedStepCount            = "expected step count"
	msgExpectedStepBounds           = "expected step bounds"
	msgExpectedProductCount         = "expected product count"
	msgExpectedProductBounds        = "expected product bounds"
	msgExpectedProductTotal         = "expected product total"
	msgRequestIdentity              = "request identity"
	msgSourceRows                   = "source rows"
	msgSourceMismatch               = "source mismatch"
	msgSourceIdentity               = "source identity"
	msgStepRows                     = "step rows"
	msgStepMismatch                 = "step mismatch"
	msgProductRows                  = "product rows"
	msgProductMismatch              = "product mismatch"
	msgExpectedSharedSourceIdentity = "expected shared source identity"
	msgExpectedSourceUnionBounds    = "expected source union bounds"
	msgReceiptEncoding              = "receipt encoding"
	msgReceiptSize                  = "receipt size"
)

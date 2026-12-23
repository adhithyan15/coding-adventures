package recmerge

// # Stable tokens: the manifest reasons
//
// A reason is a machine token, not a message: it lands in Outcome.Reasons,
// `kiln record-merge` counts it in its reason histogram, and intraActionKind
// reads its kind (the text before the first ':'; here "manifest-invalid"
// and "manifest-too-large", both matched by the "manifest-" prefix).  These
// are never translated, and changing one is a change to the report's
// format.
//
// Only the reasons emit adds live here, because they are the ones that
// carry words after the kind.  The other reason tokens of this package
// (reads-product:, trace-incomplete:recipe-mismatch, ForeignRead) are
// single words and stay where they are used.
const (
	// reasonManifestInvalid is the kind of every invalid-manifest reason;
	// an error's sanitised text, or one of the details below, follows it.
	reasonManifestInvalid = "manifest-invalid:"
	// reasonManifestTooLarge: too many entries, or an entry name too long.
	reasonManifestTooLarge = "manifest-too-large"

	reasonManifestNoRecord   = reasonManifestInvalid + "no record in the assigned shard"
	reasonManifestNoOwnEntry = reasonManifestInvalid + "no pkg entry for the action itself"
	reasonManifestWeakKey    = reasonManifestInvalid + "weak key"
	// reasonManifestStrongKey is followed by the Keys error's sanitised text.
	reasonManifestStrongKey = reasonManifestInvalid + "strong key: "
)

package diagnostics

// # Stable tokens
//
// Every fixed string a machine reads lives here. These are a log format, not
// messages: they are never translated, and changing one is a breaking
// change for whoever reads the records.

// UnknownCode spells a problem that has no code, or no sentence.
const UnknownCode = "unknown"

// The names RenderEvent itself writes. A Field may not use them as its
// key (see reservedKey): a log reader that keeps the last value of a
// repeated key would otherwise read a field's value as the problem, the
// index or the cause.
const (
	nameProblem = "problem"
	nameIndex   = "index"
	nameCause   = "cause"
	invalidKey  = "invalid-key"
)

// Keys RenderEvent writes, built from the names above.
const (
	keyProblem = nameProblem + "="
	keyIndex   = nameIndex + "="
	keyCause   = nameCause + "=yes"
)

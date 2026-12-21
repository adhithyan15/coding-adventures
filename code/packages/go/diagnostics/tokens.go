package diagnostics

// # Stable tokens
//
// Every fixed string a machine reads lives here. These are a log format, not
// messages: they are never translated, and changing one is a breaking
// change for whoever reads the records.

// UnknownCode spells a problem that has no code, or no sentence.
const UnknownCode = "unknown"

// Keys RenderEvent writes.
const (
	keyProblem = "problem="
	keyIndex   = "index="
	keyCause   = "cause=yes"
	invalidKey = "invalid-key"
)

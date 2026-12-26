package diagnostics

// # Catalogs: every sentence a person reads
//
// Each adopting package keeps every human sentence in one file, its
// messages.go, as a function returning a catalog:
//
//	func English() Messages {          // type Messages = diagnostics.Messages[Problem]
//		return Messages{
//			Prefix: "policyfix: ",
//			Problems: []string{
//				ProblemNone:       "no problem",
//				ProblemReadFailed: "the policy file could not be read",
//			},
//		}
//	}
//
// English builds a fresh slice on every call, so a composer can copy it and
// change entries without changing English for everyone else. A translation
// is the same shape:
//
//	func French() Messages {
//		m := English()
//		m.Problems[ProblemReadFailed] = "le fichier de règles n'a pas pu être lu"
//		return m
//	}
//
// This package has no sentences of its own, so it has no English(). Its
// only fixed strings are tokens (tokens.go).

// Messages is a catalog of sentences for the problems of one package,
// indexed by P. Prefix goes before every sentence, to say where it came
// from.
type Messages[P Problem] struct {
	Prefix   string
	Problems []string
}

// Problem returns the sentence for p, with the catalog's prefix. When p has
// no sentence (outside the catalog, or an empty entry) it returns the prefix
// and UnknownCode, so an Error() is never empty.
func (m Messages[P]) Problem(p P) string {
	if i := int(p); i < len(m.Problems) && m.Problems[i] != "" {
		return m.Prefix + m.Problems[i]
	}
	return m.Prefix + UnknownCode
}

// MessagesComplete reports whether m has exactly one non-empty sentence per
// problem from 0 up to (not including) end. A package's tests call it on
// English(); a composer can call it on any translation it loads.
//
// "Exactly" matters both ways: a missing sentence would show a person
// "unknown", and an extra one means the catalog and the enum disagree
// about how many problems there are.
func MessagesComplete[P Problem](m Messages[P], end P) bool {
	if len(m.Problems) != int(end) {
		return false
	}
	for _, s := range m.Problems {
		if s == "" {
			return false
		}
	}
	return true
}

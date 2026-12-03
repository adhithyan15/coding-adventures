// ============================================================================
// BootstrapFailureIds.swift -- Closed 15-ID failure vocabulary (TF01 §5.3)
// ============================================================================
//
// Every failure emitted at the TAP serialization boundary must carry one of
// the 15 registered failure IDs across L0 (6), L2 Property (4), and L3 Fuzz (5).
// Any unregistered ID is a protocol violation and triggers `Bail out! invalid failure id`.

/// Closed protocol failure-ID vocabulary across L0, L2 (VER05), and L3 (VER06).
public enum BootstrapFailureIds: Sendable {
    // MARK: L0 Core & Runner (6 IDs)
    public static let notDeepEqual = "not-deep-equal"
    public static let noError = "no-error"
    public static let wrongError = "wrong-error"
    public static let panic = "panic"
    public static let corpusMismatch = "corpus-mismatch"
    public static let corpusMalformed = "corpus-malformed"

    /// The six Level 0 failure IDs (TF01 §5.3).
    public static let l0All: [String] = [
        notDeepEqual,
        noError,
        wrongError,
        panic,
        corpusMismatch,
        corpusMalformed,
    ]

    /// The four Level 2 property-engine failure IDs (VER05 §5.1).
    public static let pbtAll: [String] = FailureIds.all

    /// The five Level 3 fuzz-engine failure IDs (VER06 §6).
    public static let fuzzAll: [String] = FuzzFailureIds.all

    /// Complete 15-ID closed vocabulary in canonical order.
    public static let all: [String] = l0All + pbtAll + fuzzAll

    /// Returns `true` iff `candidate` matches one of the 15 registered IDs byte-for-byte.
    public static func isRegistered(_ candidate: String?) -> Bool {
        guard let candidate else { return false }
        return all.contains { $0.utf8.elementsEqual(candidate.utf8) }
    }
}

/// Returns `true` iff `id` belongs to the closed 15-ID TF01 failure vocabulary.
public func isRegisteredFailureId(_ id: String?) -> Bool {
    BootstrapFailureIds.isRegistered(id)
}

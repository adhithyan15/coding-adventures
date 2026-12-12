// ============================================================================
// SelfCorpus.swift -- Pure 85-case test-bootstrap-v1 evaluator (TF01 §4)
// ============================================================================
//
// Evaluates every record in `code/specs/fixtures/test-bootstrap-v1/cases.tfv`
// through `Harness.Ctx`, `SplitMix64`, `fnv1a64`, `shuffleOrder`, `subSeed`,
// `isRegisteredFailureId`, and `Tfv.parseFile`. Performs zero file I/O.

/// Pure evaluator for the shared `test-bootstrap-v1` TF01 conformance corpus.
public enum SelfCorpus: Sendable {
    /// Expected record count in `code/specs/fixtures/test-bootstrap-v1/cases.tfv`.
    public static let expectedCaseCount = 85

    /// Converts parsed TFV records into a `Harness.Suite` where each record is
    /// registered under its `record.id`.
    public static func buildSuite(_ records: [TfvRecord]) -> Harness.Suite {
        let suite = Harness.Suite()
        for record in records {
            suite.add(record.id) { ctx in
                checkRecord(ctx, record)
            }
        }
        return suite
    }

    /// Evaluates a single `test-bootstrap-v1` corpus record.
    public static func checkRecord(_ ctx: Harness.Ctx, _ record: TfvRecord) -> Harness.Verdict {
        do {
            let op = try textField(record, "op")
            switch op {
            case "deep_equal":
                let actual = try requireField(record, "actual")
                let expected = try requireField(record, "expected")
                let got = ctx.deepEqual(actual, expected)
                return try expectVerdict(record, got)

            case "error_is":
                let raisedVal = try requireField(record, "raised")
                let raised: String?
                switch raisedVal {
                case .null:
                    raised = nil
                case .text(let s):
                    raised = s
                default:
                    throw MalformedRecord("raised must be null or text")
                }
                let expected = try textField(record, "expected")
                let got = ctx.errorIs(raised, expected)
                return try expectVerdict(record, got)

            case "failure_id_valid":
                let input = try textField(record, "input")
                let validVal = try requireField(record, "valid")
                guard case .bool(let want) = validVal else {
                    throw MalformedRecord("valid must be bool")
                }
                let got = isRegisteredFailureId(input)
                return agree(got == want, "failure-ID membership disagrees for \(input)")

            case "splitmix64":
                let seed = try uint64Field(record, "seed")
                let want = try uint64ListField(record, "outputs")
                var rng = SplitMix64(seed: seed)
                var got: [UInt64] = []
                got.reserveCapacity(want.count)
                for _ in 0..<want.count {
                    got.append(rng.nextU64())
                }
                return agree(got == want, "SplitMix64 outputs \(got) != \(want)")

            case "fnv1a64":
                let input = try bytesField(record, "input")
                let want = try uint64Field(record, "hash")
                let got = TestBootstrap.fnv1a64(input)
                return agree(got == want, "FNV-1a hash \(got) != \(want)")

            case "shuffle":
                let seed = try uint64Field(record, "seed")
                let ids = try textListField(record, "ids")
                let want = try textListField(record, "order")
                let got = shuffleOrder(seed, ids)
                let match = got.count == want.count
                    && zip(got, want).allSatisfy { $0.utf8.elementsEqual($1.utf8) }
                return agree(match, "shuffle order \(got) != \(want)")

            case "sub_seed":
                let seed = try uint64Field(record, "seed")
                let testId = try textField(record, "test_id")
                let want = try uint64Field(record, "sub_seed")
                let got = subSeed(seed, testId)
                return agree(got == want, "sub_seed \(got) != \(want)")

            case "tfv_reject":
                let text = try textField(record, "text")
                do {
                    _ = try Tfv.parseFile(text)
                    return .fail(
                        failureId: BootstrapFailureIds.corpusMismatch,
                        message: "the strict TFV parser accepted a text it must reject"
                    )
                } catch is TfvError {
                    return .pass
                }

            default:
                throw MalformedRecord("unknown op \"\(op)\"")
            }
        } catch let e as MalformedRecord {
            return .fail(failureId: BootstrapFailureIds.corpusMalformed, message: e.message)
        } catch {
            return .fail(failureId: BootstrapFailureIds.corpusMalformed, message: "unexpected record evaluation error")
        }
    }

    private struct MalformedRecord: Error {
        let message: String
        init(_ message: String) { self.message = message }
    }

    private static func expectVerdict(_ record: TfvRecord, _ got: Harness.Verdict) throws -> Harness.Verdict {
        let want = try textField(record, "verdict")
        switch (got, want) {
        case (.pass, "pass"):
            return .pass
        case (.fail(let failureId, _), "fail"):
            let expectedId = try textField(record, "failure_id")
            let ok = failureId.utf8.elementsEqual(expectedId.utf8)
            return agree(ok, "corpus expects fail(\(expectedId)), core said fail(\(failureId))")
        case (_, "pass"), (_, "fail"):
            let said: String
            switch got {
            case .pass: said = "pass"
            case .fail(let fid, _): said = "fail(\(fid))"
            }
            return .fail(
                failureId: BootstrapFailureIds.corpusMismatch,
                message: "disagrees with the corpus: corpus expects \(want), the core said \(said)"
            )
        default:
            throw MalformedRecord("verdict must be pass or fail, got \"\(want)\"")
        }
    }

    private static func agree(_ ok: Bool, _ detail: String) -> Harness.Verdict {
        ok ? .pass : .fail(failureId: BootstrapFailureIds.corpusMismatch, message: "disagrees with the corpus: \(detail)")
    }

    private static func requireField(_ record: TfvRecord, _ name: String) throws -> TfvValue {
        guard let v = record.field(name) else {
            throw MalformedRecord("missing field \"\(name)\"")
        }
        return v
    }

    private static func textField(_ record: TfvRecord, _ name: String) throws -> String {
        guard let s = try requireField(record, name).asText else {
            throw MalformedRecord("\(name) must be text")
        }
        return s
    }

    private static func bytesField(_ record: TfvRecord, _ name: String) throws -> [UInt8] {
        guard let b = try requireField(record, name).asBytes else {
            throw MalformedRecord("\(name) must be bytes")
        }
        return b
    }

    private static func uint64Field(_ record: TfvRecord, _ name: String) throws -> UInt64 {
        guard let u = try requireField(record, name).asUInt64 else {
            throw MalformedRecord("\(name) must be a u64")
        }
        return u
    }

    private static func uint64ListField(_ record: TfvRecord, _ name: String) throws -> [UInt64] {
        guard let items = try requireField(record, name).asList else {
            throw MalformedRecord("\(name) must be a list")
        }
        return try items.map { item in
            guard let u = item.asUInt64 else {
                throw MalformedRecord("\(name) items must be u64")
            }
            return u
        }
    }

    private static func textListField(_ record: TfvRecord, _ name: String) throws -> [String] {
        guard let items = try requireField(record, name).asList else {
            throw MalformedRecord("\(name) must be a list")
        }
        return try items.map { item in
            guard let s = item.asText else {
                throw MalformedRecord("\(name) items must be text")
            }
            return s
        }
    }
}

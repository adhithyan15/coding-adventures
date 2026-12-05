import Foundation
import XCTest
@testable import TestBootstrap

final class SelfCorpusTests: XCTestCase {
    private func loadCorpusRecords() throws -> [TfvRecord] {
        let url = Support.fixtureURL()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("test-bootstrap-v1/cases.tfv")
        let text = try String(contentsOf: url, encoding: .utf8)
        return try Tfv.parseFile(text)
    }

    func testSelfCorpusReplaysAll85CasesAndPasses() throws {
        let records = try loadCorpusRecords()
        XCTAssertEqual(records.count, SelfCorpus.expectedCaseCount)

        let suite = SelfCorpus.buildSuite(records)
        let sink = BufferTapSink()
        let summary = try suite.runRecorded(options: RunOptions(seed: 0, sabotage: false), out: sink)

        XCTAssertEqual(summary.exitCode, 0)
        XCTAssertEqual(summary.total, 85)
        XCTAssertEqual(summary.passed, 85)
        XCTAssertEqual(summary.failed, 0)
        XCTAssertFalse(summary.bailed)
        XCTAssertTrue(sink.text.hasPrefix("TAP version 14\n# tf-lane: swift\n# tf-seed: 0\n1..85\n"))
    }

    func testSabotageAlwaysPassFailsExactlyExpectedFailCoreCases() throws {
        let records = try loadCorpusRecords()
        let expectedFails = Set(records.compactMap { rec -> String? in
            guard let op = rec.field("op")?.asText,
                  op == "deep_equal" || op == "error_is",
                  rec.field("verdict")?.asText == "fail" else {
                return nil
            }
            return rec.id
        })
        XCTAssertFalse(expectedFails.isEmpty)

        let suite = SelfCorpus.buildSuite(records)
        let sink = BufferTapSink()
        let summary = try suite.runRecorded(options: RunOptions(seed: 42, sabotage: true), out: sink)

        XCTAssertEqual(summary.exitCode, 1)
        XCTAssertFalse(summary.bailed)
        XCTAssertEqual(summary.total, 85)
        XCTAssertEqual(summary.failed, expectedFails.count)
        XCTAssertEqual(summary.passed, 85 - expectedFails.count)

        let actualFails = Set(summary.outcomes.compactMap { outcome -> String? in
            if case .fail(let fid, _) = outcome.verdict {
                XCTAssertEqual(fid, BootstrapFailureIds.corpusMismatch)
                return outcome.id
            }
            return nil
        })
        XCTAssertEqual(actualFails, expectedFails)
    }

    func testMalformedAndMismatchedRecordsFailWithExpectedIds() {
        let ctx = Ctx(seed: 0, sabotage: false)

        let unknownOp = TfvRecord(id: "bad-op", fields: [("op", .text("nope"))])
        if case .fail(let id, _) = SelfCorpus.checkRecord(ctx, unknownOp) {
            XCTAssertEqual(id, BootstrapFailureIds.corpusMalformed)
        } else {
            XCTFail("expected corpus-malformed")
        }

        let missingField = TfvRecord(id: "missing", fields: [("op", .text("splitmix64"))])
        if case .fail(let id, _) = SelfCorpus.checkRecord(ctx, missingField) {
            XCTAssertEqual(id, BootstrapFailureIds.corpusMalformed)
        } else {
            XCTFail("expected corpus-malformed")
        }

        let badVerdict = TfvRecord(id: "bad-verdict", fields: [
            ("op", .text("deep_equal")),
            ("actual", .null),
            ("expected", .null),
            ("verdict", .text("maybe")),
        ])
        if case .fail(let id, _) = SelfCorpus.checkRecord(ctx, badVerdict) {
            XCTAssertEqual(id, BootstrapFailureIds.corpusMalformed)
        } else {
            XCTFail("expected corpus-malformed")
        }

        let acceptedBadTfv = TfvRecord(id: "reject-miss", fields: [
            ("op", .text("tfv_reject")),
            ("text", .text("tfv 1\n")),
        ])
        if case .fail(let id, _) = SelfCorpus.checkRecord(ctx, acceptedBadTfv) {
            XCTAssertEqual(id, BootstrapFailureIds.corpusMismatch)
        } else {
            XCTFail("expected corpus-mismatch")
        }

        let expectedPassButFailed = TfvRecord(id: "pass-miss", fields: [
            ("op", .text("deep_equal")),
            ("actual", .int("1")),
            ("expected", .int("2")),
            ("verdict", .text("pass")),
        ])
        if case .fail(let id, _) = SelfCorpus.checkRecord(ctx, expectedPassButFailed) {
            XCTAssertEqual(id, BootstrapFailureIds.corpusMismatch)
        } else {
            XCTFail("expected corpus-mismatch")
        }

        let malformedCases: [TfvRecord] = [
            TfvRecord(id: "bad-raised", fields: [("op", .text("error_is")), ("raised", .int("1")), ("expected", .text("E")), ("verdict", .text("fail")), ("failure_id", .text("wrong-error"))]),
            TfvRecord(id: "bad-valid", fields: [("op", .text("failure_id_valid")), ("input", .text("panic")), ("valid", .text("true"))]),
            TfvRecord(id: "bad-hash-in", fields: [("op", .text("fnv1a64")), ("input", .text("abc")), ("hash", .int("0"))]),
            TfvRecord(id: "bad-u64", fields: [("op", .text("fnv1a64")), ("input", .bytes([])), ("hash", .int("-1"))]),
            TfvRecord(id: "bad-list", fields: [("op", .text("splitmix64")), ("seed", .int("0")), ("outputs", .int("0"))]),
            TfvRecord(id: "bad-list-item", fields: [("op", .text("splitmix64")), ("seed", .int("0")), ("outputs", .list([.text("0")]))]),
            TfvRecord(id: "bad-text-list", fields: [("op", .text("shuffle")), ("seed", .int("0")), ("ids", .int("0")), ("order", .list([]))]),
            TfvRecord(id: "bad-text-item", fields: [("op", .text("shuffle")), ("seed", .int("0")), ("ids", .list([.int("1")])), ("order", .list([]))]),
        ]
        for rec in malformedCases {
            if case .fail(let id, _) = SelfCorpus.checkRecord(ctx, rec) {
                XCTAssertEqual(id, BootstrapFailureIds.corpusMalformed, rec.id)
            } else {
                XCTFail("expected corpus-malformed for \(rec.id)")
            }
        }
    }
}

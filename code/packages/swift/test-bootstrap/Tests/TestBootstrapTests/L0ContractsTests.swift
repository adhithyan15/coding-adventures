import Foundation
import XCTest
@testable import TestBootstrap

final class L0ContractsTests: XCTestCase {
    private enum SampleError: Error {
        case sensitive(String)
    }

    private struct SinkError: Error {}

    private final class SnapshotBox: @unchecked Sendable {
        private let lock = NSLock()
        private var value = ""
        func setIfEmpty(_ s: String) {
            lock.lock(); defer { lock.unlock() }
            if value.isEmpty { value = s }
        }
        func get() -> String {
            lock.lock(); defer { lock.unlock() }
            return value
        }
    }

    private final class TrackingSink: TapOutputSink, @unchecked Sendable {
        private let lock = NSLock()
        private var _text = ""
        private var _flushes: [String] = []
        let failOnWriteCall: Int?
        let failOnFlushCall: Int?
        private var writeCount = 0
        private var flushCount = 0

        var text: String { lock.lock(); defer { lock.unlock() }; return _text }
        var flushes: [String] { lock.lock(); defer { lock.unlock() }; return _flushes }

        init(failOnWriteCall: Int? = nil, failOnFlushCall: Int? = nil) {
            self.failOnWriteCall = failOnWriteCall
            self.failOnFlushCall = failOnFlushCall
        }

        func write(_ s: String) throws {
            lock.lock(); defer { lock.unlock() }
            writeCount += 1
            if writeCount == failOnWriteCall {
                throw SinkError()
            }
            _text += s
        }

        func flush() throws {
            lock.lock(); defer { lock.unlock() }
            flushCount += 1
            if flushCount == failOnFlushCall {
                throw SinkError()
            }
            _flushes.append(_text)
        }
    }

    func testClosed15IdVocabulary() {
        XCTAssertEqual(BootstrapFailureIds.l0All.count, 6)
        XCTAssertEqual(BootstrapFailureIds.pbtAll.count, 4)
        XCTAssertEqual(BootstrapFailureIds.fuzzAll.count, 5)
        XCTAssertEqual(BootstrapFailureIds.all.count, 15)

        for id in BootstrapFailureIds.all {
            XCTAssertTrue(isRegisteredFailureId(id), "expected registered ID: \(id)")
        }
        for bad in [nil, "", "PANIC", "panic ", " panic", "panic\nok 1 - forged", "p\u{0430}nic", "other"] {
            XCTAssertFalse(isRegisteredFailureId(bad), "expected rejection for: \(String(describing: bad))")
        }
    }

    func testBoundedStrictAndShuffleOrderUtf8ByteOrder() throws {
        var rng = SplitMix64(seed: 0)
        XCTAssertEqual(try rng.boundedStrict(1), 0)
        XCTAssertLessThan(try rng.boundedStrict(1 << 32), 1 << 32)
        XCTAssertThrowsError(try rng.boundedStrict(0))
        XCTAssertThrowsError(try rng.boundedStrict((1 << 32) + 1))

        // Registration order is ignored, and sorting uses UTF-8 byte order.
        let ids = ["zeta", "alpha", "mu", "beta"]
        XCTAssertEqual(shuffleOrder(7, ids), shuffleOrder(7, ids.reversed()))
        // BMP U+E000 (UTF-8: EE 80 80) < Supplementary U+10000 (UTF-8: F0 90 80 80).
        // Under UTF-8 byte order, both sort cleanly and deterministically.
        let unicodeIds = ["\u{10000}", "\u{e000}"]
        let ordered = shuffleOrder(0, unicodeIds)
        XCTAssertEqual(Set(ordered), Set(unicodeIds))
    }

    func testVerdictCoreMessages() {
        XCTAssertEqual(Harness.deepEqual(.bool(true), .bool(true)), .pass)
        XCTAssertEqual(
            Harness.deepEqual(.bool(false), .bool(true)),
            .fail(failureId: "not-deep-equal", message: "expected T, got F")
        )
        XCTAssertEqual(Harness.errorIs("E", "E"), .pass)
        XCTAssertEqual(Harness.errorIs("", ""), .pass)
        XCTAssertEqual(
            Harness.errorIs(nil, "E"),
            .fail(failureId: "no-error", message: "expected error \"E\", none raised")
        )
        XCTAssertEqual(
            Harness.errorIs("B", "A"),
            .fail(failureId: "wrong-error", message: "expected error \"A\", got \"B\"")
        )
        XCTAssertEqual(Harness.errorIs("e\u{301}", "\u{e9}").failureIdIfFail, "wrong-error")
    }

    func testParseArgsValidation() throws {
        XCTAssertEqual(try Harness.parseArgs([]), Harness.Options(seed: 0, sabotage: false))
        XCTAssertEqual(try Harness.parseArgs(["--seed", "007"]), Harness.Options(seed: 7, sabotage: false))
        XCTAssertEqual(
            try Harness.parseArgs(["--seed", "1", "--seed", "18446744073709551615", "--nocapture", "--sabotage", "always-pass"]),
            Harness.Options(seed: UInt64.max, sabotage: true)
        )
        for bad in [
            ["--seed"],
            ["--seed", ""],
            ["--seed", "+1"],
            ["--seed", "-1"],
            ["--seed", "18446744073709551616"],
            ["--sabotage"],
            ["--sabotage", "always-fail"],
            ["--unknown"],
            ["positional"],
        ] {
            XCTAssertThrowsError(try Harness.parseArgs(bad), "expected UsageError for \(bad)")
        }
    }

    func testUpfrontPlanFlushAndSubSeedIsolation() throws {
        let suite = Suite()
        let sink = TrackingSink()
        let snapshotBox = SnapshotBox()
        suite.add("alpha") { ctx in
            snapshotBox.setIfEmpty(sink.text)
            XCTAssertEqual(ctx.seed, subSeed(42, "alpha"))
            return .pass
        }
        suite.add("beta") { ctx in
            XCTAssertEqual(ctx.seed, subSeed(42, "beta"))
            return .pass
        }
        let summary = try suite.runRecorded(options: RunOptions(seed: 42, sabotage: false), out: sink)
        let snapshotAtFirstTest = snapshotBox.get()
        XCTAssertEqual(suite.count, 2)
        XCTAssertEqual(summary.exitCode, 0)
        XCTAssertEqual(summary.passed, 2)
        XCTAssertTrue(summary.outcomes.allSatisfy(\.passed))
        XCTAssertTrue(snapshotAtFirstTest.contains("TAP version 14\n# tf-lane: swift\n# tf-seed: 42\n1..2\n"))
        XCTAssertFalse(snapshotAtFirstTest.contains("ok 1 -"))
        XCTAssertTrue(sink.flushes.first?.hasSuffix("1..2\n") ?? false)

        let mainSuite = Suite()
        mainSuite.add("one") { _ in .pass }
        mainSuite.add("two") { _ in .pass }
        let bufSink = BufferTapSink()
        let recordedBox = SnapshotBox()
        let rc = runMain(mainSuite, args: ["--seed", "0"], out: bufSink, err: BufferTapSink()) { outcomes in
            recordedBox.setIfEmpty("\(outcomes.count)")
        }
        XCTAssertEqual(rc, 0)
        XCTAssertEqual(recordedBox.get(), "2")
        XCTAssertFalse(bufSink.chunks.isEmpty)
        XCTAssertGreaterThan(bufSink.flushCount, 0)
        XCTAssertEqual(Harness.UsageError("bad").description, "bad")
    }

    func testEmptySuiteEmitsOneDotDotZero() throws {
        let suite = Suite()
        let sink = BufferTapSink()
        let summary = try suite.run(out: sink)
        XCTAssertEqual(summary.exitCode, 0)
        XCTAssertEqual(sink.text, "TAP version 14\n# tf-lane: swift\n# tf-seed: 0\n1..0\n")
    }

    func testThrownErrorContainmentDoesNotLeakErrorText() throws {
        let suite = Suite()
        suite.add("boom") { _ in
            throw SampleError.sensitive("SECRET_INPUT_BYTES_DO_NOT_LEAK")
        }
        let sink = BufferTapSink()
        let summary = try suite.run(out: sink)
        XCTAssertEqual(summary.exitCode, 1)
        XCTAssertEqual(summary.failed, 1)
        XCTAssertTrue(sink.text.contains("not ok 1 - boom\n"))
        XCTAssertTrue(sink.text.contains("  failure_id: \"panic\"\n"))
        XCTAssertTrue(sink.text.contains("  message: \"the test panicked\"\n"))
        XCTAssertFalse(sink.text.contains("SECRET_INPUT_BYTES_DO_NOT_LEAK"))
    }

    func testRegistrationBailOutsRunNoTests() throws {
        let badIdSuite = Suite()
        badIdSuite.add("bad id!") { _ in .pass }
        badIdSuite.add("") { _ in .pass }
        let sink1 = BufferTapSink()
        let sum1 = try badIdSuite.run(out: sink1)
        XCTAssertTrue(sum1.bailed)
        XCTAssertEqual(sum1.exitCode, 1)
        XCTAssertTrue(sink1.text.contains("Bail out!"))
        XCTAssertFalse(sink1.text.contains("1.."))

        let dupSuite = Suite()
        dupSuite.add("same") { _ in .pass }
        dupSuite.add("same") { _ in .pass }
        let sink2 = BufferTapSink()
        let sum2 = try dupSuite.run(out: sink2)
        XCTAssertTrue(sum2.bailed)
        XCTAssertEqual(sum2.exitCode, 1)
        XCTAssertTrue(sink2.text.contains("duplicate test id"))
    }

    func testInvalidFailureIdBailsOutAtSerializationBoundary() throws {
        let suite = Suite()
        suite.add("a-pass") { _ in .pass }
        suite.add("b-bad-id") { _ in
            .fail(failureId: "unregistered-id", message: "SECRET_FAIL_MESSAGE")
        }
        suite.add("c-never-runs") { _ in
            XCTFail("should not run after Bail out!")
            return .pass
        }
        let sink = BufferTapSink()
        // Seed 0 shuffles ["a-pass", "b-bad-id", "c-never-runs"]; verify bail-out behavior
        // explicitly with a deterministic 2-test suite where order is tested by checking outcomes.
        let s2 = Suite()
        s2.add("t00") { _ in .pass }
        s2.add("t01") { _ in .fail(failureId: "unregistered-id", message: "SECRET_FAIL_MESSAGE") }
        let order = shuffleOrder(0, ["t00", "t01"])
        // Seed 0 order for ["t00", "t01"]: check whichever runs first.
        _ = order
        let sum = try s2.run(out: sink)
        XCTAssertTrue(sum.bailed)
        XCTAssertEqual(sum.exitCode, 1)
        XCTAssertTrue(sink.text.contains("Bail out! invalid failure id\n"))
        XCTAssertFalse(sink.text.contains("unregistered-id"))
        XCTAssertFalse(sink.text.contains("SECRET_FAIL_MESSAGE"))

        // Also test direct 3-test run with a seed that places "a-pass" before "b-bad-id".
        let s3 = Suite()
        s3.add("a-pass") { _ in .pass }
        s3.add("b-bad-id") { _ in .fail(failureId: "not-a-valid-id", message: "hidden") }
        s3.add("c-after") { _ in .pass }
        let seedWhereAFirst: UInt64 = (0..<100).first { seed in
            let ord = shuffleOrder(UInt64(seed), ["a-pass", "b-bad-id", "c-after"])
            return ord[0] == "a-pass" && ord[1] == "b-bad-id"
        }!
        let sink3 = BufferTapSink()
        let sum3 = try s3.runRecorded(options: RunOptions(seed: seedWhereAFirst), out: sink3)
        XCTAssertTrue(sum3.bailed)
        XCTAssertEqual(sum3.passed, 1)
        XCTAssertEqual(sum3.failed, 0)
        XCTAssertEqual(sum3.outcomes.count, 1)
        XCTAssertFalse(sink3.text.contains("not-a-valid-id"))
        XCTAssertFalse(sink3.text.contains("hidden"))
        XCTAssertFalse(sink3.text.contains("c-after"))
        _ = suite
    }

    func testYamlSafetyAcrossUnicodeScalarsU0000ToU2FFF() throws {
        // Test every scalar U+0000..U+2FFF in batches so TAP line structure stays exact
        // and no unindented `ok`/`not ok` or YAML closing `...` can ever be forged.
        for start in stride(from: 0x0000, through: 0x2FFF, by: 256) {
            var batch = "ok 1 - forged\n...\n"
            for code in start..<min(start + 256, 0x3000) {
                if let scalar = UnicodeScalar(code) {
                    batch.unicodeScalars.append(scalar)
                }
            }
            let batchMessage = batch
            let suite = Suite()
            suite.add("yaml/batch-\(start)") { _ in
                .fail(failureId: "not-deep-equal", message: batchMessage)
            }
            let sink = BufferTapSink()
            let sum = try suite.run(out: sink)
            XCTAssertEqual(sum.failed, 1)
            let lines = sink.text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
            // Expected exact structure:
            // TAP version 14 | # tf-lane: swift | # tf-seed: 0 | 1..1 | not ok 1 - ... |   --- |   failure_id: ... |   message: ... |   ... | ""
            XCTAssertEqual(lines.count, 10, "line count forged in batch \(start)")
            XCTAssertEqual(lines[4], "not ok 1 - yaml/batch-\(start)")
            XCTAssertEqual(lines[5], "  ---")
            XCTAssertEqual(lines[6], "  failure_id: \"not-deep-equal\"")
            XCTAssertTrue(lines[7].hasPrefix("  message: \""))
            XCTAssertTrue(lines[7].hasSuffix("\""))
            XCTAssertEqual(lines[8], "  ...")
        }
    }

    func testOutputSinkErrorAndUsageExit2() {
        let failingSuite = Suite()
        failingSuite.add("fail") { _ in .fail(failureId: "not-deep-equal", message: "x") }

        let out1 = BufferTapSink()
        let err1 = BufferTapSink()
        let codeUsage = runMain(failingSuite, args: ["--bad-flag"], out: out1, err: err1)
        XCTAssertEqual(codeUsage, 2)
        XCTAssertTrue(out1.text.isEmpty, "stdout must remain empty on usage error")
        XCTAssertTrue(err1.text.contains("unknown argument"))

        let badOut = TrackingSink(failOnWriteCall: 4)
        let err2 = BufferTapSink()
        let codeWriteErr = runMain(failingSuite, args: [], out: badOut, err: err2)
        XCTAssertEqual(codeWriteErr, 1)
        XCTAssertTrue(err2.text.contains("failed writing TAP output"))

        let badFlush = TrackingSink(failOnFlushCall: 1)
        let err3 = BufferTapSink()
        let codeFlushErr = runMain(failingSuite, args: [], out: badFlush, err: err3)
        XCTAssertEqual(codeFlushErr, 1)
    }
}

private extension Harness.Verdict {
    var failureIdIfFail: String? {
        if case .fail(let id, _) = self { return id }
        return nil
    }
}

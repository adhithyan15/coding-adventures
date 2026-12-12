// ============================================================================
// Harness.swift -- Level 0 test runner, CLI parser, panic containment, TAP v14
// (TF01 sections 3, 5, 6, 8.3; TF01l sections 6, 7)
// ============================================================================
//
//   ids ──sort UTF-8──► shuffle SplitMix64(runSeed) ──► run each:
//        Ctx(seed: subSeed(runSeed, id), sabotage) -> body(ctx) -> Verdict
//        thrown Error caught via do/catch -> Fail("panic", "the test panicked")
//   ──► TAP v14 on stdout with upfront flushed 1..N; exit 0, 1, or 2

import Foundation

/// Streaming output sink used by `Harness.Suite` to emit TAP v14 lines and flush
/// the `1..N` plan before executing any test.
public protocol TapOutputSink {
    func write(_ text: String) throws
    func flush() throws
}

/// In-memory TAP buffer that also records flush boundaries for contract tests.
public final class BufferTapSink: TapOutputSink, @unchecked Sendable {
    private let lock = NSLock()
    private var _text: String = ""
    private var _chunks: [String] = []
    private var _flushCount: Int = 0

    public var text: String { lock.lock(); defer { lock.unlock() }; return _text }
    public var chunks: [String] { lock.lock(); defer { lock.unlock() }; return _chunks }
    public var flushCount: Int { lock.lock(); defer { lock.unlock() }; return _flushCount }

    public init() {}

    public func write(_ s: String) throws {
        lock.lock()
        defer { lock.unlock() }
        _text += s
        _chunks.append(s)
    }

    public func flush() throws {
        lock.lock()
        defer { lock.unlock() }
        _flushCount += 1
    }
}

private final class FileHandleTapSink: TapOutputSink {
    private let handle: FileHandle

    init(_ handle: FileHandle) {
        self.handle = handle
    }

    func write(_ text: String) throws {
        let data = Data(text.utf8)
        #if os(Linux) || os(Windows)
        try handle.write(contentsOf: data)
        #else
        if #available(macOS 10.15.4, iOS 13.4, tvOS 13.4, watchOS 6.4, *) {
            try handle.write(contentsOf: data)
        } else {
            handle.write(data)
        }
        #endif
    }

    func flush() throws {}
}

/// Level 0 bootstrap harness (`# tf-lane: swift`).
public enum Harness: Sendable {
    /// Lane identifier emitted in `# tf-lane:`.
    public static let lane = "swift"

    /// Exit code returned when CLI flags cannot be parsed (`stdout` stays empty).
    public static let usageExit: Int32 = 2

    public typealias FailureIds = BootstrapFailureIds

    /// Error raised by `parseArgs` on malformed or unknown CLI arguments.
    public struct UsageError: Error, Equatable, Sendable, CustomStringConvertible {
        public let message: String
        public init(_ message: String) { self.message = message }
        public var description: String { message }
    }

    /// Verdict returned by a Level 0 test body or pure core check.
    ///
    /// Functions returning `Verdict` omit `@discardableResult` so Swift warns if a
    /// verdict is computed and silently dropped.
    public enum Verdict: Equatable, Sendable {
        case pass
        case fail(failureId: String, message: String)
    }

    /// Parsed CLI options for the Level 0 runner.
    public struct Options: Equatable, Sendable {
        public var seed: UInt64
        public var sabotage: Bool

        public init(seed: UInt64 = 0, sabotage: Bool = false) {
            self.seed = seed
            self.sabotage = sabotage
        }
    }

    /// Per-test execution context providing an isolated sub-seed and sabotage-aware core.
    public struct Ctx: Sendable {
        public let seed: UInt64
        public let sabotage: Bool

        public init(seed: UInt64, sabotage: Bool) {
            self.seed = seed
            self.sabotage = sabotage
        }

        /// Evaluates `Harness.deepEqual`, or returns `.pass` when `--sabotage always-pass` is active.
        public func deepEqual(_ actual: TfvValue, _ expected: TfvValue) -> Verdict {
            if sabotage { return .pass }
            return Harness.deepEqual(actual, expected)
        }

        /// Evaluates `Harness.errorIs`, or returns `.pass` when `--sabotage always-pass` is active.
        public func errorIs(_ raised: String?, _ expectedId: String) -> Verdict {
            if sabotage { return .pass }
            return Harness.errorIs(raised, expectedId)
        }
    }

    /// Recorded verdict for one executed test.
    public struct Outcome: Equatable, Sendable {
        public let id: String
        public let verdict: Verdict

        public init(id: String, verdict: Verdict) {
            self.id = id
            self.verdict = verdict
        }

        public var passed: Bool { verdict == .pass }
    }

    /// Aggregate summary of a `Suite` execution.
    public struct Summary: Equatable, Sendable {
        public let total: Int
        public let passed: Int
        public let failed: Int
        public let bailed: Bool
        public let outcomes: [Outcome]

        public init(total: Int, passed: Int, failed: Int, bailed: Bool, outcomes: [Outcome]) {
            self.total = total
            self.passed = passed
            self.failed = failed
            self.bailed = bailed
            self.outcomes = outcomes
        }

        /// Process exit code: `0` when all tests passed without bailing, else `1`.
        public var exitCode: Int32 {
            (bailed || failed > 0) ? 1 : 0
        }
    }

    /// Test body closure executed inside `do { ... } catch` containment.
    public typealias TestBody = @Sendable (Ctx) throws -> Verdict

    /// A set of uniquely named Level 0 tests executed under the TF01 §5 run protocol.
    public final class Suite {
        private var tests: [String: TestBody] = [:]
        private var ids: [String] = []
        private var problems: [String] = []

        public init() {}

        /// Number of validly registered tests.
        public var count: Int { ids.count }

        /// Registers a test named `id` (`[A-Za-z0-9._/-]+`, unique).
        public func add(_ id: String, _ body: @escaping TestBody) {
            if !Harness.isValidTestId(id) {
                problems.append("invalid test id \(Harness.yamlQuote(id))")
                return
            }
            if tests[id] != nil {
                problems.append("duplicate test id \(Harness.yamlQuote(id))")
                return
            }
            tests[id] = body
            ids.append(id)
        }

        /// Runs the suite with default options (`seed = 0, sabotage = false`).
        public func run(out: TapOutputSink) throws -> Summary {
            try runRecorded(options: Options(), out: out)
        }

        /// Runs the suite in deterministic shuffled order, streaming TAP v14 to `out`
        /// and flushing `1..N` before executing any test.
        public func runRecorded(options: Options, out: TapOutputSink) throws -> Summary {
            try out.write("TAP version 14\n")
            try out.write("# tf-lane: \(Harness.lane)\n")
            try out.write("# tf-seed: \(options.seed)\n")

            if !problems.isEmpty {
                try out.write("Bail out! \(problems.joined(separator: "; "))\n")
                try out.flush()
                return Summary(total: 0, passed: 0, failed: 0, bailed: true, outcomes: [])
            }

            let order = shuffleOrder(options.seed, ids)
            // Flush the plan before running any test so a mid-run exit/crash leaves
            // `1..N` on the stream for external supervisors (TF01 §6, §8.3).
            try out.write("1..\(order.count)\n")
            try out.flush()

            var outcomes: [Outcome] = []
            outcomes.reserveCapacity(order.count)
            var passed = 0
            var failed = 0

            for (index, id) in order.enumerated() {
                let number = index + 1
                let body = tests[id]!
                let ctx = Ctx(seed: subSeed(options.seed, id), sabotage: options.sabotage)

                let verdict: Verdict
                do {
                    verdict = try body(ctx)
                } catch {
                    // Never copy thrown error text into TAP (VER00 §7.3, TF01 §5.2).
                    verdict = .fail(failureId: FailureIds.panic, message: "the test panicked")
                }

                switch verdict {
                case .pass:
                    outcomes.append(Outcome(id: id, verdict: verdict))
                    passed += 1
                    try out.write("ok \(number) - \(id)\n")
                    try out.flush()
                case .fail(let failureId, let message):
                    // Validate the closed vocabulary at the TAP serialization boundary.
                    if !isRegisteredFailureId(failureId) {
                        try out.write("Bail out! invalid failure id\n")
                        try out.flush()
                        return Summary(
                            total: order.count,
                            passed: passed,
                            failed: failed,
                            bailed: true,
                            outcomes: outcomes
                        )
                    }
                    outcomes.append(Outcome(id: id, verdict: verdict))
                    failed += 1
                    try out.write("not ok \(number) - \(id)\n")
                    try out.write("  ---\n")
                    try out.write("  failure_id: \(Harness.yamlQuote(failureId))\n")
                    try out.write("  message: \(Harness.yamlQuote(message))\n")
                    try out.write("  ...\n")
                    try out.flush()
                }
            }

            return Summary(
                total: order.count,
                passed: passed,
                failed: failed,
                bailed: false,
                outcomes: outcomes
            )
        }
    }

    // MARK: - Pure Verdict Core -----------------------------------------------

    /// Pure TF01 §3.1 deep equality verdict.
    public static func deepEqual(_ actual: TfvValue, _ expected: TfvValue) -> Verdict {
        if Tfv.valuesEqual(actual, expected) {
            return .pass
        }
        return .fail(
            failureId: FailureIds.notDeepEqual,
            message: "expected \(Tfv.encodeValue(expected)), got \(Tfv.encodeValue(actual))"
        )
    }

    /// Pure TF01 §3.2 expected-error verdict.
    public static func errorIs(_ raised: String?, _ expectedId: String) -> Verdict {
        guard let raised else {
            return .fail(
                failureId: FailureIds.noError,
                message: "expected error \(yamlQuote(expectedId)), none raised"
            )
        }
        if raised.utf8.elementsEqual(expectedId.utf8) {
            return .pass
        }
        return .fail(
            failureId: FailureIds.wrongError,
            message: "expected error \(yamlQuote(expectedId)), got \(yamlQuote(raised))"
        )
    }

    // MARK: - Validation, CLI & Escaping --------------------------------------

    /// True iff `id` is non-empty and every byte is in `[A-Za-z0-9._/-]`.
    public static func isValidTestId(_ id: String) -> Bool {
        let bytes = Array(id.utf8)
        if bytes.isEmpty { return false }
        return bytes.allSatisfy { b in
            (b >= 0x61 && b <= 0x7A)
                || (b >= 0x41 && b <= 0x5A)
                || (b >= 0x30 && b <= 0x39)
                || b == UInt8(ascii: ".")
                || b == UInt8(ascii: "_")
                || b == UInt8(ascii: "/")
                || b == UInt8(ascii: "-")
        }
    }

    /// Parses CLI arguments per TF01 §5.3 and §8.3 item 7.
    public static func parseArgs(_ args: [String]) throws -> Options {
        var options = Options()
        var i = 0
        while i < args.count {
            let arg = args[i]
            switch arg {
            case "--seed":
                i += 1
                guard i < args.count else {
                    throw UsageError("--seed needs a value")
                }
                let raw = args[i]
                let bytes = Array(raw.utf8)
                guard !bytes.isEmpty, bytes.allSatisfy({ $0 >= 0x30 && $0 <= 0x39 }) else {
                    throw UsageError("--seed needs a decimal u64, got \(yamlQuote(raw))")
                }
                guard let parsed = UInt64(raw) else {
                    throw UsageError("--seed \(yamlQuote(raw)) does not fit in a u64")
                }
                options.seed = parsed
            case "--sabotage":
                i += 1
                guard i < args.count, args[i] == "always-pass" else {
                    throw UsageError("--sabotage needs the mode always-pass")
                }
                options.sabotage = true
            case "--nocapture":
                break
            default:
                throw UsageError("unknown argument \(yamlQuote(arg))")
            }
            i += 1
        }
        return options
    }

    /// Formats `text` as a YAML double-quoted scalar, escaping quotes, backslashes,
    /// C0/DEL/C1 controls, `U+2028`, `U+2029`, and `U+FEFF`.
    public static func yamlQuote(_ text: String) -> String {
        var out = "\""
        out.reserveCapacity(text.utf8.count + 2)
        for scalar in text.unicodeScalars {
            switch scalar.value {
            case 0x22: out += "\\\""
            case 0x5C: out += "\\\\"
            case 0x0A: out += "\\n"
            case 0x09: out += "\\t"
            case 0x0D: out += "\\r"
            case 0x00...0x1F, 0x7F...0x9F, 0x2028, 0x2029, 0xFEFF:
                let hex = String(scalar.value, radix: 16, uppercase: false)
                let padded = hex.count < 4 ? String(repeating: "0", count: 4 - hex.count) + hex : hex
                out += "\\u" + padded
            default:
                out.unicodeScalars.append(scalar)
            }
        }
        out += "\""
        return out
    }

    // MARK: - Process Runner --------------------------------------------------

    /// Parses `args` (defaulting to `CommandLine.arguments.dropFirst()`), runs
    /// `suite` writing UTF-8 TAP v14 to `out` (defaulting to `stdout`), writes
    /// usage/I/O errors to `err` (defaulting to `stderr`), and returns exit code
    /// `0`, `1`, or `2`.
    public static func runMain(
        _ suite: Suite,
        args: [String] = Array(CommandLine.arguments.dropFirst()),
        out: TapOutputSink? = nil,
        err: TapOutputSink? = nil,
        finish: (([Outcome]) -> Void)? = nil
    ) -> Int32 {
        let stdoutSink = out ?? FileHandleTapSink(.standardOutput)
        let stderrSink = err ?? FileHandleTapSink(.standardError)

        let options: Options
        do {
            options = try parseArgs(args)
        } catch let e as UsageError {
            try? stderrSink.write("test-bootstrap: \(e.message)\n")
            try? stderrSink.write("usage: <test runner> [--seed <u64>] [--sabotage always-pass]\n")
            try? stderrSink.flush()
            return usageExit
        } catch {
            try? stderrSink.write("test-bootstrap: invalid arguments\n")
            try? stderrSink.flush()
            return usageExit
        }

        return runWithOptions(suite, options: options, out: stdoutSink, err: stderrSink, finish: finish)
    }

    /// Executes `suite` with pre-parsed `options` against `out` and `err`.
    public static func runWithOptions(
        _ suite: Suite,
        options: Options,
        out: TapOutputSink? = nil,
        err: TapOutputSink? = nil,
        finish: (([Outcome]) -> Void)? = nil
    ) -> Int32 {
        let stdoutSink = out ?? FileHandleTapSink(.standardOutput)
        let stderrSink = err ?? FileHandleTapSink(.standardError)
        do {
            let summary = try suite.runRecorded(options: options, out: stdoutSink)
            try stdoutSink.flush()
            finish?(summary.outcomes)
            return summary.exitCode
        } catch {
            try? stderrSink.write("test-bootstrap: failed writing TAP output\n")
            try? stderrSink.flush()
            return 1
        }
    }
}

// MARK: - Non-Colliding Top-Level Convenience Aliases -------------------------

public typealias L0Verdict = Harness.Verdict
public typealias Ctx = Harness.Ctx
public typealias Suite = Harness.Suite
public typealias RunOptions = Harness.Options
public typealias RunOutcome = Harness.Outcome
public typealias RunSummary = Harness.Summary

/// Convenience forwarding to `Harness.runMain`.
public func runMain(
    _ suite: Suite,
    args: [String] = Array(CommandLine.arguments.dropFirst()),
    out: TapOutputSink? = nil,
    err: TapOutputSink? = nil,
    finish: (([RunOutcome]) -> Void)? = nil
) -> Int32 {
    Harness.runMain(suite, args: args, out: out, err: err, finish: finish)
}

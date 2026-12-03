// ============================================================================
// main.swift -- Standalone TF01 self-corpus CLI runner (`self-corpus-runner`)
// ============================================================================
//
// Replays all 85 cases in `code/specs/fixtures/test-bootstrap-v1/cases.tfv`
// through `Harness`, emitting TAP v14 to stdout and supporting `--seed <u64>`
// and `--sabotage always-pass`.

import Foundation
import TestBootstrap

private func writeStderr(_ message: String) {
    let data = Data((message + "\n").utf8)
    #if os(Linux) || os(Windows)
    try? FileHandle.standardError.write(contentsOf: data)
    #else
    if #available(macOS 10.15.4, iOS 13.4, tvOS 13.4, watchOS 6.4, *) {
        try? FileHandle.standardError.write(contentsOf: data)
    } else {
        FileHandle.standardError.write(data)
    }
    #endif
}

private func locateCorpusFile() -> URL? {
    let relative = "code/specs/fixtures/test-bootstrap-v1/cases.tfv"
    let fm = FileManager.default
    let startPoints = [
        URL(fileURLWithPath: fm.currentDirectoryPath, isDirectory: true),
        URL(fileURLWithPath: #filePath).deletingLastPathComponent(),
    ]
    for start in startPoints {
        var dir = start
        for _ in 0..<12 {
            let candidate = dir.appendingPathComponent(relative)
            if fm.fileExists(atPath: candidate.path) {
                return candidate
            }
            let parent = dir.deletingLastPathComponent()
            if parent.path == dir.path { break }
            dir = parent
        }
    }
    return nil
}

let args = Array(CommandLine.arguments.dropFirst())
let options: Harness.Options
do {
    options = try Harness.parseArgs(args)
} catch let e as Harness.UsageError {
    writeStderr("test-bootstrap: \(e.message)")
    writeStderr("usage: self-corpus-runner [--seed <u64>] [--sabotage always-pass]")
    exit(Harness.usageExit)
} catch {
    writeStderr("test-bootstrap: invalid arguments")
    exit(Harness.usageExit)
}

guard let corpusURL = locateCorpusFile() else {
    writeStderr("test-bootstrap: could not locate code/specs/fixtures/test-bootstrap-v1/cases.tfv")
    exit(1)
}

let rawData: Data
do {
    rawData = try Data(contentsOf: corpusURL)
} catch {
    writeStderr("test-bootstrap: failed to read cases.tfv: \(error)")
    exit(1)
}

let bytes = Array(rawData)
guard StrictJson.isValidUTF8(bytes) else {
    writeStderr("test-bootstrap: cases.tfv is not valid UTF-8")
    exit(1)
}

let text = String(decoding: bytes, as: UTF8.self)
let records: [TfvRecord]
do {
    records = try Tfv.parseFile(text)
} catch {
    writeStderr("test-bootstrap: cases.tfv failed to parse: \(error)")
    exit(1)
}

let suite = SelfCorpus.buildSuite(records)
exit(Harness.runWithOptions(suite, options: options))

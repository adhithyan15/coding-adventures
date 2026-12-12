import Foundation

func fail(_ message: String) -> Never {
  fputs("coverage gate: \(message)\n", stderr)
  exit(1)
}

guard
  CommandLine.arguments.count == 2
    || (CommandLine.arguments.count == 3 && CommandLine.arguments[1] == "--negative-control")
else {
  fail("expected a SwiftPM coverage path receipt, optionally with --negative-control")
}
let package = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
  .deletingLastPathComponent().standardizedFileURL
let sourceRoot =
  package.appendingPathComponent("Sources/HistoricalWeb", isDirectory: true).standardizedFileURL
  .path + "/"
func lineCounts(_ modules: [[String: Any]], under sourceRoot: String) -> (covered: Int, total: Int)
{
  var total = 0
  var covered = 0
  for module in modules {
    guard let files = module["files"] as? [[String: Any]] else { continue }
    for file in files {
      guard let filename = file["filename"] as? String else { continue }
      let sourcePath = URL(fileURLWithPath: filename).standardizedFileURL.path
      guard sourcePath.hasPrefix(sourceRoot),
        let summary = file["summary"] as? [String: Any],
        let lines = summary["lines"] as? [String: Any],
        let count = lines["count"] as? Int,
        let hit = lines["covered"] as? Int
      else { continue }
      total += count
      covered += hit
    }
  }
  return (covered, total)
}

func meetsFloor(_ counts: (covered: Int, total: Int), percent: Int) -> Bool {
  counts.total > 0 && counts.covered * 100 >= counts.total * percent
}

if CommandLine.arguments.count == 3 {
  let pathFile = URL(fileURLWithPath: CommandLine.arguments[2])
  guard let rawPath = try? String(contentsOf: pathFile, encoding: .utf8),
    let line = rawPath.split(whereSeparator: \.isNewline).last,
    !line.isEmpty
  else { fail("negative control cannot read the active coverage path") }
  let coverageURL = URL(fileURLWithPath: String(line)).standardizedFileURL
  guard let data = try? Data(contentsOf: coverageURL),
    let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
    let modules = root["data"] as? [[String: Any]]
  else { fail("negative control cannot read active LLVM coverage JSON") }
  let measured = lineCounts(modules, under: sourceRoot)
  guard !meetsFloor(measured, percent: 101) else {
    fail("101% threshold did not reject the measured production coverage data")
  }
  let sourceFile = URL(fileURLWithPath: sourceRoot).appendingPathComponent("HistoricalWeb.swift")
    .path
  let failingExport: [[String: Any]] = [
    ["files": [["filename": sourceFile, "summary": ["lines": ["count": 100, "covered": 94]]]]]
  ]
  let absentExport: [[String: Any]] = [
    [
      "files": [
        [
          "filename": "/outside/Production.swift",
          "summary": ["lines": ["count": 100, "covered": 100]],
        ]
      ]
    ]
  ]
  let failing = lineCounts(failingExport, under: sourceRoot)
  let absent = lineCounts(absentExport, under: sourceRoot)
  guard failing.total == 100, failing.covered == 94,
    !meetsFloor(failing, percent: 95), !meetsFloor(absent, percent: 95)
  else {
    fail("negative controls did not prove under-threshold and empty-data rejection")
  }
  print(
    "coverage gate negative controls passed: 101% rejected measured coverage (\(measured.covered)/\(measured.total)); 94% and empty-scope controls rejected"
  )
  exit(0)
}
let pathFile = URL(fileURLWithPath: CommandLine.arguments[1])
guard let rawPath = try? String(contentsOf: pathFile, encoding: .utf8),
  let line = rawPath.split(whereSeparator: \.isNewline).last,
  !line.isEmpty
else { fail("SwiftPM did not report the active coverage JSON path") }
let coverageURL = URL(fileURLWithPath: String(line)).standardizedFileURL
guard FileManager.default.fileExists(atPath: coverageURL.path),
  let data = try? Data(contentsOf: coverageURL),
  let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
  let modules = root["data"] as? [[String: Any]]
else { fail("active LLVM coverage JSON is missing or invalid") }

let counts = lineCounts(modules, under: sourceRoot)
guard counts.total > 0 else { fail("no executable HistoricalWeb production lines found") }
let percentage = counts.covered * 100 / counts.total
print("coverage gate: HistoricalWeb lines \(counts.covered)/\(counts.total) (\(percentage)%)")
guard meetsFloor(counts, percent: 95) else {
  fail("expected at least 95% native production line coverage")
}

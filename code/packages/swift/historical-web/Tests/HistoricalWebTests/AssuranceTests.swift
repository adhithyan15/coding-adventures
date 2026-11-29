import Foundation
import TestBootstrap
import XCTest

@testable import HistoricalWeb

/// Independent wire and flat-tree checks for HWEB00, HWEB18 §10, and HWEB19.
final class AssuranceTests: XCTestCase {
  private enum ModelError: Error, Equatable {
    case invalidAddress(Int?)
    case invalidRequest(Int?)
    case invalidResponse(Int?)
  }

  private indirect enum Tree: Equatable {
    case text(String)
    case element(String, [(String, String?)], [Tree])

    static func == (lhs: Tree, rhs: Tree) -> Bool {
      switch (lhs, rhs) {
      case (.text(let a), .text(let b)): return a == b
      case (.element(let at, let aa, let ac), .element(let bt, let ba, let bc)):
        return at == bt && aa.elementsEqual(ba, by: ==) && ac == bc
      default: return false
      }
    }
  }

  private func modelAddress(_ address: [UInt8]) -> Result<[UInt8], ModelError> {
    guard !address.isEmpty else { return .failure(.invalidAddress(nil)) }
    if let i = address.firstIndex(where: { $0 < 0x21 || $0 > 0x7e }) {
      return .failure(.invalidAddress(i))
    }
    return .success([71, 69, 84, 32] + address + [13, 10])
  }

  /// This byte oracle is deliberately written as framing rules, not as a port
  /// of the implementation's scanner.
  private func modelRequest(_ wire: [UInt8]) -> Result<[UInt8], ModelError> {
    let prefix: [UInt8] = [71, 69, 84, 32]
    for i in prefix.indices where i >= wire.count || wire[i] != prefix[i] {
      return .failure(.invalidRequest(i < wire.count ? i : wire.count))
    }
    guard wire.last == 10 else { return .failure(.invalidRequest(wire.count)) }
    var end = wire.count - 1
    if end > prefix.count && wire[end - 1] == 13 { end -= 1 }
    guard end > prefix.count else { return .failure(.invalidRequest(prefix.count)) }
    let address = Array(wire[prefix.count..<end])
    guard let bad = address.firstIndex(where: { $0 < 0x21 || $0 > 0x7e }) else {
      return .success(address)
    }
    return .failure(.invalidRequest(prefix.count + bad))
  }

  private func modelResponse(_ bytes: [UInt8]) -> Result<String, ModelError> {
    if let i = bytes.firstIndex(where: { $0 > 0x7f }) {
      return .failure(.invalidResponse(i))
    }
    return .success(String(String.UnicodeScalarView(bytes.map { UnicodeScalar($0) })))
  }

  private func requestMatchesOracle(_ wire: [UInt8]) -> Bool {
    switch modelRequest(wire) {
    case .success(let expected): return (try? parseHttp09Request(wire)) == expected
    case .failure(.invalidRequest(let offset)):
      do {
        _ = try parseHttp09Request(wire)
        return false
      } catch let error as HistoricalWebError {
        return error.kind == .invalidRequest && error.offset == offset
      } catch {
        return false
      }
    default: return false
    }
  }

  private func assertRequest(_ wire: [UInt8], file: StaticString = #filePath, line: UInt = #line) {
    switch (modelRequest(wire), Result { try parseHttp09Request(wire) }) {
    case (.success(let expected), .success(let actual)):
      XCTAssertEqual(actual, expected, file: file, line: line)
      XCTAssertEqual(Array(actual), expected, file: file, line: line)
    case (.failure(let model), .failure(let error)):
      guard let error = error as? HistoricalWebError else {
        XCTFail("unexpected request error type", file: file, line: line)
        return
      }
      switch (model, error.kind) {
      case (.invalidRequest(let offset), .invalidRequest):
        XCTAssertEqual(error.offset, offset, file: file, line: line)
      default: XCTFail("request error kind differs from byte oracle", file: file, line: line)
      }
    default: XCTFail("request result differs from byte oracle for \(wire)", file: file, line: line)
    }
  }

  private func assertResponse(_ bytes: [UInt8], file: StaticString = #filePath, line: UInt = #line)
  {
    switch (modelResponse(bytes), Result { try decodeHttp09Response(bytes) }) {
    case (.success(let expected), .success(let actual)):
      XCTAssertEqual(Array(actual.utf8), Array(expected.utf8), file: file, line: line)
    case (.failure(.invalidResponse(let offset)), .failure(let rawError)):
      guard let error = rawError as? HistoricalWebError else {
        XCTFail("unexpected response error type", file: file, line: line)
        return
      }
      XCTAssertEqual(error.kind, .invalidResponse, file: file, line: line)
      XCTAssertEqual(error.offset, offset, file: file, line: line)
    default:
      XCTFail("response result differs from byte oracle for \(bytes)", file: file, line: line)
    }
  }

  func testPortableFixtureAndFullTreeSnapshots() throws {
    let fixture = try loadFixture()
    let http = try XCTUnwrap(fixture["http-0.9"] as? [String: Any])
    for row in try XCTUnwrap(http["requests"] as? [[String: Any]]) {
      let address = Array(try XCTUnwrap(row["address"] as? String).utf8)
      let fixtureWire = try hex(row, "wire_hex")
      XCTAssertEqual(try encodeHttp09Request(address), [71, 69, 84, 32] + address + [13, 10])
      XCTAssertEqual(try parseHttp09Request(fixtureWire), address)
    }
    for row in try XCTUnwrap(http["responses"] as? [[String: Any]]) {
      let wire = try hex(row, "wire_hex")
      let expected = try XCTUnwrap(row["body"] as? String)
      XCTAssertEqual(Array(try decodeHttp09Response(wire).utf8), Array(expected.utf8))
    }
    for row in try XCTUnwrap(fixture["html-tags-1992"] as? [[String: Any]]) {
      let source = try XCTUnwrap(row["source"] as? String)
      let document = parseHtmlTags1992(source)
      XCTAssertEqual(
        try tree(document), try expectedTree(row["tree"]), "fixture \(row["id"] ?? "?")")
      try validateArena(document)
    }
    for row in try XCTUnwrap(fixture["exchanges"] as? [[String: Any]]) {
      let address = Array(try XCTUnwrap(row["address"] as? String).utf8)
      XCTAssertEqual(try encodeHttp09Request(address), try hex(row, "request_hex"))
      let response = try hex(row, "response_hex")
      XCTAssertEqual(
        Array(try decodeHttp09Response(response).utf8),
        Array(String(decoding: response, as: UTF8.self).utf8))
      let source = String(decoding: response, as: UTF8.self)
      XCTAssertEqual(try tree(parseHtmlTags1992(source)), try expectedTree(row["tree"]))
    }
  }

  func testExhaustiveShortWireDomainsAndEveryOctet() throws {
    var addresses = [[UInt8]](arrayLiteral: [])
    addresses += (0...255).map { [UInt8($0)] }
    for a in 0...255 { for b in 0...255 { addresses.append([UInt8(a), UInt8(b)]) } }
    XCTAssertEqual(addresses.count * 2, 131_586)
    for address in addresses {
      for ending in [[UInt8(10)], [13, 10]] {
        assertRequest([71, 69, 84, 32] + address + ending)
      }
    }
    for bytes in addresses { assertResponse(bytes) }
    for octet in 0...255 {
      let byte = UInt8(octet)
      let encode = modelAddress([byte])
      switch (encode, Result { try encodeHttp09Request([byte]) }) {
      case (.success(let expected), .success(let actual)): XCTAssertEqual(actual, expected)
      case (.failure(.invalidAddress(let offset)), .failure(let rawError)):
        let error = try XCTUnwrap(rawError as? HistoricalWebError)
        XCTAssertEqual(error.kind, .invalidAddress)
        XCTAssertEqual(error.offset, offset)
      default: XCTFail("encoder octet oracle mismatch: \(octet)")
      }
      assertResponse([byte])
    }
    let malformed: [[UInt8]] = [
      [], [71], [71, 69, 84], [71, 69, 84, 32, 47],
      [71, 69, 84, 32, 10], [71, 69, 84, 32, 47, 32, 10],
      [71, 69, 84, 32, 47, 10, 88, 10],
    ]
    for wire in malformed { assertRequest(wire) }
  }

  func testAllUnicodeScalarsPreserveUtf8AndDetachedSnapshot() throws {
    var scalars = String.UnicodeScalarView()
    for value in 0...0x10ffff where !(0xd800...0xdfff).contains(value) && value != 10 {
      scalars.append(UnicodeScalar(value)!)
    }
    scalars.append(UnicodeScalar(10)!)
    let source = String(scalars)
    let document = parseHtmlTags1992(source)
    let text = try XCTUnwrap(document.node(at: 0)?.text)
    XCTAssertEqual(Array(text.utf8), Array(source.utf8))
    XCTAssertEqual(document.rootCount, 1)
    XCTAssertNil(document.node(at: -1))
    XCTAssertNil(document.node(at: document.nodes.count))
    XCTAssertNil(document.attribute(at: -1))
    XCTAssertNil(document.attribute(at: document.attributes.count))

    // The returned value owns an immutable snapshot; mutating the caller's
    // String variable cannot change any field already stored in the arena.
    var mutableSource = "<a href='original'>text</a>"
    let detached = parseHtmlTags1992(mutableSource)
    mutableSource = "replacement"
    XCTAssertEqual(detached.node(at: 0)?.tag, "a")
    XCTAssertEqual(detached.attribute(at: 0)?.value, "original")
    XCTAssertEqual(detached.node(at: 1)?.text, "text")

    var requestBytes: [UInt8] = [71, 69, 84, 32, 47, 120, 13, 10]
    let returnedAddress = try parseHttp09Request(requestBytes)
    requestBytes[5] = 0x79
    XCTAssertEqual(returnedAddress, [47, 120])
    var responseBytes: [UInt8] = [65, 66]
    let decodedResponse = try decodeHttp09Response(responseBytes)
    responseBytes[0] = 0x5a
    XCTAssertEqual(Array(decodedResponse.utf8), [65, 66])
  }

  func testDeepAndWideInputsProduceValidFlatArenas() throws {
    let deepSource =
      String(repeating: "<a>", count: 12_000) + "x" + String(repeating: "</a>", count: 12_000)
    let deep = parseHtmlTags1992(deepSource)
    try validateArena(deep)
    XCTAssertEqual(deep.nodes.count, 12_001)
    let flat = parseHtmlTags1992("<ul>" + String(repeating: "<li>x", count: 12_000) + "</ul>")
    try validateArena(flat)
    XCTAssertEqual(flat.rootCount, 1)
    let roots = parseHtmlTags1992(String(repeating: "<li>x", count: 12_000))
    try validateArena(roots)
    XCTAssertEqual(roots.rootCount, 12_000)

    let badParent = HtmlDocument(
      nodes: [HtmlNode(kind: .element, parentIndex: -2)], attributes: [], rootCount: 1, firstRoot: 0
    )
    let badChild = HtmlDocument(
      nodes: [HtmlNode(kind: .element, parentIndex: -1, firstChildIndex: -2)],
      attributes: [], rootCount: 1, firstRoot: 0)
    let badSibling = HtmlDocument(
      nodes: [HtmlNode(kind: .element, parentIndex: -1, nextSiblingIndex: -2)],
      attributes: [], rootCount: 1, firstRoot: 0)
    let badEmptyRoot = HtmlDocument(nodes: [], attributes: [], rootCount: 0, firstRoot: -2)
    XCTAssertFalse(arenaLinkShapeIsValid(badParent))
    XCTAssertFalse(arenaLinkShapeIsValid(badChild))
    XCTAssertFalse(arenaLinkShapeIsValid(badSibling))
    XCTAssertFalse(arenaLinkShapeIsValid(badEmptyRoot))
  }

  func testNativePropertiesExerciseRealExports() throws {
    let arbitraryBytes = try Gens.bytes(0, 32)
    var wireCases = 0
    let wireProperty = try Runner.check(
      seed: 0x4857_4542_3139, gen: arbitraryBytes,
      options: Options(numTests: 900, ci: .on)
    ) { input in
      wireCases += 1
      let ending: [UInt8] = input.count.isMultiple(of: 2) ? [10] : [13, 10]
      let framed = [71, 69, 84, 32] + input + ending
      return self.requestMatchesOracle(input) && self.requestMatchesOracle(framed)
    }
    XCTAssertTrue(wireProperty.passed, wireProperty.message ?? "wire property failed")

    let textBytes = try Gens.bytes(0, 80)
    var htmlCases = 0
    let htmlProperty = try Runner.check(
      seed: 0x4857_4542_3139 + 1, gen: textBytes,
      options: Options(numTests: 900, ci: .on)
    ) { bytes in
      htmlCases += 1
      let source = String(decoding: bytes, as: UTF8.self)
      let document = parseHtmlTags1992(source)
      return (try? self.validateArena(document)) != nil
    }
    XCTAssertTrue(htmlProperty.passed, htmlProperty.message ?? "HTML property failed")
    XCTAssertEqual(wireCases, 900)
    XCTAssertEqual(htmlCases, 900)
    let validAddresses = Gens.map(try Gens.bytes(1, 32)) { bytes in bytes.map { ($0 % 94) + 33 } }
    var roundTripCases = 0
    let roundTrips = try Runner.check(
      seed: 0x4857_4542_3139 + 2, gen: validAddresses,
      options: Options(numTests: 900, ci: .on)
    ) { address in
      roundTripCases += 1
      let wire = try encodeHttp09Request(address)
      let exactWire: [UInt8] = [71, 69, 84, 32] + address + [13, 10]
      guard wire == exactWire else { return false }
      return try parseHttp09Request(wire) == address
    }
    XCTAssertTrue(roundTrips.passed, roundTrips.message ?? "request round-trip property failed")
    XCTAssertEqual(roundTripCases, 900)
  }

  func testPropertyHarnessNegativeControlIsObserved() throws {
    let control = try Runner.check(
      seed: 1, gen: Gens.constant(7),
      options: Options(numTests: 1, ci: .on)
    ) { _ in false }
    XCTAssertFalse(control.passed)
    XCTAssertEqual(control.failureId, FailureIds.counterexample)
  }

  func testDemonstratedFuzzCampaignActuallyRunsAndReportsEdges() throws {
    let options = FuzzOptions(maxIterations: 2_750, seed: 0x4857_4542_3139, maxInputLen: 512)
    let report = try FuzzEngine.run(
      corpus: [[71, 69, 84, 32, 47, 13, 10], [60, 97, 62, 120, 60, 47, 97, 62]], options: options
    ) { bytes, handle in
      handle.edge(Handle.edgeId("http.request"))
      _ = try? parseHttp09Request(bytes)
      handle.edge(Handle.edgeId("http.response"))
      _ = try? decodeHttp09Response(bytes)
      handle.edge(Handle.edgeId("html.arena"))
      let document = parseHtmlTags1992(String(decoding: bytes, as: UTF8.self))
      try self.validateArena(document)
    }
    XCTAssertEqual(report.iterations, 2_750)
    XCTAssertTrue(report.totalEdges > 0)
    XCTAssertEqual(report.coverageTier, FuzzReport.tierReported)
    XCTAssertTrue(report.isClean, report.description)
  }

  private func validateArena(_ document: HtmlDocument) throws {
    XCTAssertTrue(arenaLinkShapeIsValid(document), "arena links use only -1 or valid indexes")
    guard arenaLinkShapeIsValid(document) else { return }
    var reached = Set<Int>()
    var roots: [Int] = []
    var index = document.firstRoot
    while index != -1 {
      XCTAssertLessThan(index, document.nodes.count)
      guard reached.insert(index).inserted else {
        XCTFail("cycle or multiply owned root")
        break
      }
      let node = try XCTUnwrap(document.node(at: index))
      XCTAssertEqual(node.parentIndex, -1)
      roots.append(index)
      index = node.nextSiblingIndex
    }
    XCTAssertEqual(roots.count, document.rootCount)
    var work = roots
    while let parent = work.popLast() {
      let node = try XCTUnwrap(document.node(at: parent))
      if node.attributeCount > 0 {
        XCTAssertGreaterThanOrEqual(node.firstAttributeIndex, 0)
        XCTAssertLessThanOrEqual(
          node.firstAttributeIndex + node.attributeCount, document.attributes.count)
      } else {
        XCTAssertEqual(node.firstAttributeIndex, -1)
      }
      var child = node.firstChildIndex
      while child != -1 {
        XCTAssertLessThan(child, document.nodes.count)
        guard reached.insert(child).inserted else {
          XCTFail("cycle or multiply owned child")
          break
        }
        let item = try XCTUnwrap(document.node(at: child))
        XCTAssertEqual(item.parentIndex, parent)
        if item.kind == .element { work.append(child) }
        child = item.nextSiblingIndex
      }
    }
    XCTAssertEqual(reached.count, document.nodes.count)
  }

  private func arenaLinkShapeIsValid(_ document: HtmlDocument) -> Bool {
    func isLink(_ index: Int) -> Bool { index == -1 || (0..<document.nodes.count).contains(index) }

    guard document.rootCount >= 0,
      document.rootCount == 0
        ? document.firstRoot == -1 : isLink(document.firstRoot) && document.firstRoot >= 0
    else { return false }
    for node in document.nodes {
      guard isLink(node.parentIndex), isLink(node.firstChildIndex), isLink(node.nextSiblingIndex),
        node.attributeCount >= 0
      else { return false }
      if node.attributeCount == 0 {
        guard node.firstAttributeIndex == -1 else { return false }
      } else if node.firstAttributeIndex < 0
        || node.firstAttributeIndex + node.attributeCount > document.attributes.count
      {
        return false
      }
    }
    return true
  }

  private func tree(_ document: HtmlDocument) throws -> [Tree] {
    func siblings(_ first: Int, parent: Int) throws -> [Tree] {
      var output: [Tree] = []
      var index = first
      while index >= 0 {
        let node = try XCTUnwrap(document.node(at: index))
        XCTAssertEqual(node.parentIndex, parent)
        if node.kind == .text {
          output.append(.text(try XCTUnwrap(node.text)))
        } else {
          let attrs = (0..<node.attributeCount).map { offset -> (String, String?) in
            let attr = document.attribute(at: node.firstAttributeIndex + offset)!
            return (attr.name, attr.value)
          }.sorted { $0.0 < $1.0 }
          output.append(
            .element(
              try XCTUnwrap(node.tag), attrs, try siblings(node.firstChildIndex, parent: index)))
        }
        index = node.nextSiblingIndex
      }
      return output
    }
    return try siblings(document.firstRoot, parent: -1)
  }

  private func expectedTree(_ json: Any?) throws -> [Tree] {
    let values = try XCTUnwrap(json as? [Any])
    return try values.map { item in
      if let text = item as? String { return .text(text) }
      let object = try XCTUnwrap(item as? [String: Any])
      let tag = try XCTUnwrap(object["tag"] as? String)
      let rawAttributes = try XCTUnwrap(object["attributes"] as? [String: Any])
      let attributes = rawAttributes.keys.sorted().map { key -> (String, String?) in
        (key, rawAttributes[key] is NSNull ? nil : rawAttributes[key] as? String)
      }
      return .element(tag, attributes, try expectedTree(object["children"]))
    }
  }

  private func loadFixture() throws -> [String: Any] {
    var directory = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
    for _ in 0..<12 {
      let candidate = directory.appendingPathComponent(
        "../../../../specs/fixtures/historical-web-v1/vectors.json"
      ).standardizedFileURL
      if FileManager.default.fileExists(atPath: candidate.path) {
        return try XCTUnwrap(
          JSONSerialization.jsonObject(with: Data(contentsOf: candidate)) as? [String: Any])
      }
      directory.deleteLastPathComponent()
    }
    throw NSError(
      domain: "AssuranceTests", code: 1,
      userInfo: [NSLocalizedDescriptionKey: "historical-web fixture not found"])
  }

  private func hex(_ object: [String: Any], _ key: String) throws -> [UInt8] {
    let value = try XCTUnwrap(object[key] as? String)
    XCTAssertEqual(value.count % 2, 0)
    return stride(from: 0, to: value.count, by: 2).map { offset in
      let start = value.index(value.startIndex, offsetBy: offset)
      let end = value.index(start, offsetBy: 2)
      return UInt8(value[start..<end], radix: 16)!
    }
  }
}

// HistoricalWeb.swift
//
// Two deliberately small historical profiles. HTTP stays at the byte boundary;
// HTML is scanned as Unicode scalars and frozen into an indexed arena instead
// of recursively allocating a tree.

public enum HistoricalWebErrorKind: Equatable, Sendable {
  case invalidAddress, invalidRequest, invalidResponse
}

public struct HistoricalWebError: Error, Equatable, Sendable {
  public let kind: HistoricalWebErrorKind
  public let offset: Int?
  public init(kind: HistoricalWebErrorKind, offset: Int? = nil) {
    self.kind = kind
    self.offset = offset
  }
}

public enum HtmlNodeKind: Equatable, Sendable { case text, element }

public struct HtmlNode: Equatable, Sendable {
  public let kind: HtmlNodeKind
  public let parentIndex, firstChildIndex, nextSiblingIndex: Int
  public let tag, text: String?
  public let firstAttributeIndex, attributeCount: Int
  public init(
    kind: HtmlNodeKind, parentIndex: Int, firstChildIndex: Int = -1,
    nextSiblingIndex: Int = -1, tag: String? = nil, text: String? = nil,
    firstAttributeIndex: Int = -1, attributeCount: Int = 0
  ) {
    self.kind = kind
    self.parentIndex = parentIndex
    self.firstChildIndex = firstChildIndex
    self.nextSiblingIndex = nextSiblingIndex
    self.tag = tag
    self.text = text
    self.firstAttributeIndex = firstAttributeIndex
    self.attributeCount = attributeCount
  }
}

public struct HtmlAttribute: Equatable, Sendable {
  public let name: String
  public let value: String?
  public init(name: String, value: String?) {
    self.name = name
    self.value = value
  }
}

public struct HtmlDocument: Sendable {
  public let nodes: [HtmlNode]
  public let attributes: [HtmlAttribute]
  public let rootCount: Int
  public let firstRoot: Int
  public init(nodes: [HtmlNode], attributes: [HtmlAttribute], rootCount: Int, firstRoot: Int) {
    self.nodes = nodes
    self.attributes = attributes
    self.rootCount = rootCount
    self.firstRoot = firstRoot
  }
  public func node(at index: Int) -> HtmlNode? {
    guard index >= 0 && index < nodes.count else { return nil }
    return nodes[index]
  }
  public func attribute(at index: Int) -> HtmlAttribute? {
    guard index >= 0 && index < attributes.count else { return nil }
    return attributes[index]
  }
}

/// Build exactly `GET SP address CRLF`; offsets are zero-based input octets.
public func encodeHttp09Request(_ address: [UInt8]) throws -> [UInt8] {
  guard !address.isEmpty else { throw HistoricalWebError(kind: .invalidAddress) }
  if let i = address.firstIndex(where: { $0 < 0x21 || $0 > 0x7e }) {
    throw HistoricalWebError(kind: .invalidAddress, offset: i)
  }
  return [71, 69, 84, 32] + address + [13, 10]
}

/// Parse one request line, accepting LF and CRLF but no additional lines.
public func parseHttp09Request(_ wire: [UInt8]) throws -> [UInt8] {
  let prefix: [UInt8] = [71, 69, 84, 32]
  for i in 0..<min(4, wire.count) where wire[i] != prefix[i] {
    throw HistoricalWebError(kind: .invalidRequest, offset: i)
  }
  guard wire.count >= 4 else { throw HistoricalWebError(kind: .invalidRequest, offset: wire.count) }
  guard wire.last == 10 else { throw HistoricalWebError(kind: .invalidRequest, offset: wire.count) }
  let ending = wire.count >= 2 && wire[wire.count - 2] == 13 ? 2 : 1
  let end = wire.count - ending
  guard end > 4 else { throw HistoricalWebError(kind: .invalidRequest, offset: 4) }
  for i in 4..<end where wire[i] < 0x21 || wire[i] > 0x7e {
    throw HistoricalWebError(kind: .invalidRequest, offset: i)
  }
  return Array(wire[4..<end])
}

/// Decode an ASCII response body while preserving all accepted line endings.
public func decodeHttp09Response(_ body: [UInt8]) throws -> String {
  if let i = body.firstIndex(where: { $0 > 0x7f }) {
    throw HistoricalWebError(kind: .invalidResponse, offset: i)
  }
  return String(String.UnicodeScalarView(body.map { Unicode.Scalar($0) }))
}

private func lowerASCII(_ scalar: Unicode.Scalar) -> Unicode.Scalar {
  if scalar.value >= 65 && scalar.value <= 90 { return Unicode.Scalar(scalar.value + 32)! }
  return scalar
}
private func isSpace(_ c: Unicode.Scalar) -> Bool { [32, 9, 10, 13, 12].contains(c.value) }
private func isLetter(_ c: Unicode.Scalar) -> Bool {
  (65...90).contains(c.value) || (97...122).contains(c.value)
}
private func isName(_ c: Unicode.Scalar) -> Bool {
  isLetter(c) || (48...57).contains(c.value) || c.value == 45
}
private func string(_ scalars: ArraySlice<Unicode.Scalar>) -> String {
  String(String.UnicodeScalarView(scalars))
}
private let commentStart = Array("<!--".unicodeScalars)
private let commentEnd = Array("-->".unicodeScalars)
private let endTagStart = Array("</".unicodeScalars)
private func lowerString(_ value: String) -> String {
  String(String.UnicodeScalarView(value.unicodeScalars.map(lowerASCII)))
}
private func decodeEntities(_ input: String) -> String {
  let a = Array(input.unicodeScalars)
  var out = String.UnicodeScalarView()
  var i = 0
  while i < a.count {
    if i + 4 <= a.count, a[i] == "&", a[i + 1] == "l", a[i + 2] == "t", a[i + 3] == ";" {
      out.append("<")
      i += 4
    } else if i + 4 <= a.count, a[i] == "&", a[i + 1] == "g", a[i + 2] == "t", a[i + 3] == ";" {
      out.append(">")
      i += 4
    } else if i + 5 <= a.count, a[i] == "&", a[i + 1] == "a", a[i + 2] == "m", a[i + 3] == "p",
      a[i + 4] == ";"
    {
      out.append("&")
      i += 5
    } else {
      out.append(a[i])
      i += 1
    }
  }
  return String(out)
}

private struct Token {
  let closing: Bool
  let name: String
  let raw: String
  let end: Int
}
private struct Frame {
  let tag: String
  let index: Int
}
private final class HTMLBuilder {
  let source: [Unicode.Scalar]
  var position = 0
  var nodes: [HtmlNode] = []
  var attributes: [HtmlAttribute] = []
  var stack: [Frame] = []
  var positions: [String: [Int]] = [:]
  var lastChild: [Int: Int] = [:]
  var roots = 0
  var firstRoot = -1
  var lastRoot = -1
  var pending: [String] = []
  var pendingParent = -2

  init(_ source: String) {
    let raw = Array(source.unicodeScalars)
    var normalized: [Unicode.Scalar] = []
    normalized.reserveCapacity(raw.count)
    var i = 0
    while i < raw.count {
      if raw[i] == "\r" && i + 1 < raw.count && raw[i + 1] == "\n" {
        normalized.append("\n")
        i += 2
      } else {
        normalized.append(raw[i])
        i += 1
      }
    }
    self.source = normalized
  }
  var parent: Int { stack.last?.index ?? -1 }
  func has(_ i: Int, _ pattern: [Unicode.Scalar]) -> Bool {
    guard i >= 0 && i <= source.count else { return false }
    let remaining = source.count - i
    guard pattern.count <= remaining else { return false }
    return source[i..<(i + pattern.count)].elementsEqual(pattern)
  }
  func slice(_ a: Int, _ b: Int) -> String {
    guard a < b else { return "" }
    return string(source[a..<min(b, source.count)])
  }
  func text(_ value: String) {
    guard !value.isEmpty else { return }
    if pending.isEmpty || pendingParent == parent {
      pending.append(value)
      pendingParent = parent
    } else {
      flush()
      pending.append(value)
      pendingParent = parent
    }
  }
  func flush() {
    guard !pending.isEmpty else { return }
    let combined = pending.joined()
    pending.removeAll(keepingCapacity: true)
    pendingParent = -2
    _ = add(kind: .text, tag: nil, text: combined, attrs: [])
  }
  func add(kind: HtmlNodeKind, tag: String?, text: String?, attrs: [HtmlAttribute]) -> Int {
    let index = nodes.count
    let p = parent
    let attrStart = attrs.isEmpty ? -1 : attributes.count
    nodes.append(
      HtmlNode(
        kind: kind, parentIndex: p, tag: tag, text: text,
        firstAttributeIndex: attrStart, attributeCount: attrs.count))
    attributes.append(contentsOf: attrs)
    if p < 0 {
      if roots == 0 {
        roots = 1
        firstRoot = index
        lastRoot = index
      } else {
        nodes[lastRoot] = replacingSibling(nodes[lastRoot], index)
        roots += 1
        lastRoot = index
      }
    } else if let prev = lastChild[p] {
      nodes[prev] = replacingSibling(nodes[prev], index)
      lastChild[p] = index
    } else {
      nodes[p] = replacingChild(nodes[p], index)
      lastChild[p] = index
    }
    if kind == .element && tag != "p" && tag != "isindex", let tag {
      let depth = stack.count
      stack.append(Frame(tag: tag, index: index))
      positions[tag, default: []].append(depth)
    }
    return index
  }
  func close(_ depth: Int) {
    while stack.count > depth {
      let frame = stack.removeLast()
      positions[frame.tag]?.removeLast()
      if positions[frame.tag]?.isEmpty == true {
        positions.removeValue(forKey: frame.tag)
      }
    }
  }
  func latest(_ names: [String], boundaries: [String] = []) -> Int? {
    let match = names.compactMap { positions[$0]?.last }.max()
    let boundary = boundaries.compactMap { positions[$0]?.last }.max()
    guard let match, boundary == nil || match > boundary! else { return nil }
    return match
  }
  func scan() -> HtmlDocument {
    while position < source.count {
      var next = position
      while next < source.count && source[next] != "<" { next += 1 }
      text(decodeEntities(slice(position, next)))
      position = next
      if position >= source.count { break }
      if has(position, commentStart) {
        var end = position + commentStart.count
        while end <= source.count && has(end, commentEnd) == false {
          if commentEnd.count > source.count - end { break }
          end += 1
        }
        position =
          end <= source.count && has(end, commentEnd) ? end + commentEnd.count : source.count
        continue
      }
      guard let token = parseTag(at: position) else {
        text("<")
        position += 1
        continue
      }
      position = token.end
      let known = [
        "title", "address", "a", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "menu", "dir", "li",
        "dl", "dt", "dd", "p", "isindex", "xmp", "listing", "plaintext",
      ].contains(token.name)
      guard known, !(token.closing && ["p", "isindex"].contains(token.name)) else { continue }
      var target: Int?
      if token.closing {
        target = latest([token.name])
      } else if token.name == "li" {
        target = latest(["li"], boundaries: ["ul", "menu", "dir"])
      } else if token.name == "dt" || token.name == "dd" {
        target = latest(["dt", "dd"], boundaries: ["dl"])
      } else if ["h1", "h2", "h3", "h4", "h5", "h6"].contains(token.name) {
        target = latest(["h1", "h2", "h3", "h4", "h5", "h6"])
      }
      if token.closing && target == nil { continue }
      flush()
      if let target { close(target) }
      if token.closing { continue }
      _ = add(
        kind: .element, tag: token.name, text: nil,
        attrs: token.name == "a" ? parseAttributes(token.raw) : [])
      if token.name == "plaintext" {
        text(slice(position, source.count))
        position = source.count
        break
      }
      if token.name == "xmp" || token.name == "listing" {
        rawScan(token.name)
        continue
      }
    }
    flush()
    return HtmlDocument(
      nodes: nodes, attributes: attributes, rootCount: roots, firstRoot: firstRoot)
  }
  func parseTag(at start: Int) -> Token? {
    let closing = has(start, endTagStart)
    let nameStart = start + (closing ? endTagStart.count : 1)
    guard nameStart < source.count, isLetter(source[nameStart]) else { return nil }
    var end = nameStart + 1
    while end < source.count && isName(source[end]) { end += 1 }
    let name = lowerString(string(source[nameStart..<end]))
    if end < source.count && source[end] == ">" {
      return Token(closing: closing, name: name, raw: "", end: end + 1)
    }
    guard end < source.count, isSpace(source[end]) else { return nil }
    var i = end
    var quote: Unicode.Scalar? = nil
    while i < source.count {
      let c = source[i]
      if let q = quote {
        if c == "<" { return nil }
        if c == q { quote = nil }
      } else if c == ">" {
        return Token(closing: closing, name: name, raw: slice(end, i), end: i + 1)
      } else if c == "<" {
        return nil
      } else if c == "\"" || c == "'" {
        quote = c
      }
      i += 1
    }
    return nil
  }
  func parseAttributes(_ raw: String) -> [HtmlAttribute] {
    let a = Array(raw.unicodeScalars)
    let n = a.count
    var i = 0
    var seen = Set<String>()
    var out: [HtmlAttribute] = []
    func skip(_ p: inout Int) { while p < n && isSpace(a[p]) { p += 1 } }
    while i < n {
      let before = i
      skip(&i)
      if i == before || i >= n || !isLetter(a[i]) { break }
      let start = i
      i += 1
      while i < n && isName(a[i]) { i += 1 }
      let name = lowerString(string(a[start..<i]))
      let nameEnd = i
      var probe = i
      skip(&probe)
      var value: String? = nil
      if probe < n && a[probe] == "=" {
        probe += 1
        skip(&probe)
        if probe < n && (a[probe] == "'" || a[probe] == "\"") {
          let q = a[probe]
          probe += 1
          let vstart = probe
          while probe < n && a[probe] != q && a[probe] != "<" { probe += 1 }
          if probe >= n || a[probe] != q { break }
          value = decodeEntities(string(a[vstart..<probe]))
          i = probe + 1
        } else {
          let vstart = probe
          while probe < n && !isSpace(a[probe]) && ![39, 34, 61, 60, 62].contains(a[probe].value) {
            probe += 1
          }
          if probe == vstart {
            // The historical parser keeps a recognized attribute as
            // valueless when `=` is followed by a delimiter.
            i = nameEnd
          } else {
            value = decodeEntities(string(a[vstart..<probe]))
            i = probe
          }
        }
      } else {
        i = nameEnd
      }
      if ["name", "href", "type"].contains(name) && !seen.contains(name) {
        seen.insert(name)
        out.append(HtmlAttribute(name: name, value: value))
      }
    }
    return out
  }
  func rawScan(_ name: String) {
    let tagScalars = Array(name.unicodeScalars)
    let n = tagScalars.count
    var i = position
    while i <= source.count && n + 3 <= source.count - i {
      if source[i] == "<" && source[i + 1] == "/"
        && (0..<n).allSatisfy({ lowerASCII(source[i + 2 + $0]) == tagScalars[$0] })
        && source[i + 2 + n] == ">"
      {
        text(slice(position, i))
        flush()
        position = i + n + 3
        close(max(0, stack.count - 1))
        return
      }
      i += 1
    }
    text(slice(position, source.count))
    position = source.count
  }
}

private func replacingSibling(_ node: HtmlNode, _ index: Int) -> HtmlNode {
  HtmlNode(
    kind: node.kind, parentIndex: node.parentIndex, firstChildIndex: node.firstChildIndex,
    nextSiblingIndex: index, tag: node.tag, text: node.text,
    firstAttributeIndex: node.firstAttributeIndex, attributeCount: node.attributeCount)
}
private func replacingChild(_ node: HtmlNode, _ index: Int) -> HtmlNode {
  HtmlNode(
    kind: node.kind, parentIndex: node.parentIndex, firstChildIndex: index,
    nextSiblingIndex: node.nextSiblingIndex, tag: node.tag, text: node.text,
    firstAttributeIndex: node.firstAttributeIndex, attributeCount: node.attributeCount)
}

/// Parse the HWEB00 HTML Tags 1992 subset into a flat immutable arena.
public func parseHtmlTags1992(_ input: String) -> HtmlDocument { HTMLBuilder(input).scan() }

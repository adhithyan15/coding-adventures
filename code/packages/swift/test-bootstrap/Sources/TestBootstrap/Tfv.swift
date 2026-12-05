// ============================================================================
// Tfv.swift -- TFV v1 typed AST, strict parser, encoder, and deep equality
// (TF01 sections 2, 3, 8.1; TF01l sections 3, 4)
// ============================================================================
//
// Corpora are written as JSON for people to review, then compiled into TFV v1
// for every lane's L0 bootstrap harness to read without third-party parsers.
//
// FORMAT (one record per line, single ASCII space-separated tokens):
//
//     tfv 1                                    header, exactly this
//     <id> R<n> K<name> <value> ...            a record of n named fields
//
// Values use prefix notation:
//   N            null
//   T / F        boolean true / false
//   I<int>       canonical decimal integer (up to 1000 digits, never -0 or 007)
//   D<16 hex>    64-bit IEEE-754 float bits, lowercase big-endian hex
//   X<hex>       bytes, lowercase even-length hex (`X` for empty)
//   S<hex>       strict UTF-8 text as lowercase hex (`S` for empty)
//   L<n> v...    ordered list of n values
//   M<n> k v...  ordered map of n key/value pairs (keys distinct under valuesEqual)
//
// Blank lines and `#` comment lines are skipped whole. Nesting depth is capped
// at 64 (outermost container is depth 1; depth 65 is rejected).

import Foundation

/// Error raised when a TFV v1 document or value violates TF01 §2 / §8.1.
public struct TfvError: Error, Equatable, Sendable, CustomStringConvertible {
    public let message: String
    public let line: Int?

    public init(_ m: String) {
        self.message = "invalid TFV: " + m
        self.line = nil
    }

    public init(line: Int, _ m: String) {
        self.message = "invalid TFV: line \(line): " + m
        self.line = line
    }

    public var description: String { message }
}

/// Typed AST node for a TFV v1 value (TF01 §2.2).
///
/// `TfvValue` deliberately omits synthesized `Equatable` so callers always use
/// `Tfv.valuesEqual`, which implements TF01 §3.1 semantics (NaN equivalence,
/// `-0.0 != +0.0`, byte-exact UTF-8 text equality, and order-insensitive maps).
public indirect enum TfvValue: Sendable {
    case null
    case bool(Bool)
    case int(String)
    case f64(UInt64)
    case bytes([UInt8])
    case text(String)
    case list([TfvValue])
    case map([(TfvValue, TfvValue)])

    /// Validates and constructs an integer value from canonical decimal text.
    public static func intValue(_ text: String) throws -> TfvValue {
        try Tfv.validateIntBytes(Array(text.utf8))
        return .int(text)
    }

    public static func fromInt(_ value: Int) -> TfvValue { .int(String(value)) }
    public static func fromUInt64(_ value: UInt64) -> TfvValue { .int(String(value)) }
    public static func fromBigInt(_ value: BigInt) -> TfvValue { .int(value.description) }
    public static func fromDouble(_ value: Double) -> TfvValue { .f64(value.bitPattern) }

    public var asUInt64: UInt64? {
        guard case .int(let text) = self, !text.hasPrefix("-") else { return nil }
        return UInt64(text)
    }

    public var asInt: Int? {
        guard case .int(let text) = self else { return nil }
        return Int(text)
    }

    public var asText: String? {
        guard case .text(let s) = self else { return nil }
        return s
    }

    public var asBytes: [UInt8]? {
        guard case .bytes(let b) = self else { return nil }
        return b
    }

    public var asList: [TfvValue]? {
        guard case .list(let items) = self else { return nil }
        return items
    }

    public var asMap: [(TfvValue, TfvValue)]? {
        guard case .map(let entries) = self else { return nil }
        return entries
    }
}

/// One parsed TFV v1 record line: an identifier and ordered named fields.
public struct TfvRecord: Sendable {
    public let id: String
    public let fields: [(String, TfvValue)]

    public init(id: String, fields: [(String, TfvValue)]) {
        self.id = id
        self.fields = fields
    }

    /// Returns the value of field `name` (compared byte-exact), or `nil` if absent.
    public func field(_ name: String) -> TfvValue? {
        fields.first { $0.0.utf8.elementsEqual(name.utf8) }?.1
    }
}

public enum Tfv: Sendable {
    public static let header = "tfv 1"
    public static let maxDepth = 64
    public static let maxIntDigits = 1000
    public static let maxInput = 1 << 20

    private static let hexDigits: [UInt8] = Array("0123456789abcdef".utf8)
    private static let canonicalQuietNaNBits: UInt64 = 0x7ff8_0000_0000_0000

    private static func q(_ s: String) -> String {
        let shown = s.count > 64 ? String(s.prefix(64)) + "..." : s
        return "\"" + shown.replacingAscii("\\", with: "\\\\").replacingAscii("\"", with: "\\\"") + "\""
    }

    // MARK: - Validation & Parsing --------------------------------------------

    /// True when `text` is a valid TFV v1 document.
    public static func isValid(_ text: String) -> Bool {
        (try? validate(text)) != nil
    }

    /// Validates a TFV v1 document, throwing `TfvError` on any grammar or limit violation.
    public static func validate(_ text: String) throws {
        _ = try parseFile(text)
    }

    /// Parses a TFV v1 document into typed `TfvRecord` values, throwing `TfvError`
    /// with 1-based line numbers on any violation of TF01 §2 and §8.1.
    public static func parseFile(_ text: String) throws -> [TfvRecord] {
        let bytes = Array(text.utf8)
        if bytes.count > maxInput {
            throw TfvError("input of \(bytes.count) bytes exceeds \(maxInput)")
        }
        if !StrictJson.isValidUTF8(bytes) {
            throw TfvError("document is not valid UTF-8")
        }
        var lines = bytes.split(separator: 0x0A, omittingEmptySubsequences: false).map { Array($0) }
        if let last = lines.last, last.isEmpty { lines.removeLast() }
        guard let first = lines.first, String(decoding: first, as: UTF8.self) == header else {
            throw TfvError(line: 1, "the first line must be exactly \(q(header))")
        }
        var records: [TfvRecord] = []
        var seenIds = Set<String>()
        for n in 1..<lines.count {
            let lineNumber = n + 1
            let line = lines[n]
            if line.isEmpty || line[0] == UInt8(ascii: "#") { continue }
            let record: TfvRecord
            do {
                record = try parseRecord(line)
            } catch let e as TfvError {
                let raw = e.message.hasPrefix("invalid TFV: ")
                    ? String(e.message.dropFirst("invalid TFV: ".count))
                    : e.message
                throw TfvError(line: lineNumber, raw)
            }
            if !seenIds.insert(record.id).inserted {
                throw TfvError(line: lineNumber, "duplicate record id \(q(record.id))")
            }
            records.append(record)
        }
        return records
    }

    // MARK: - Canonical Encoder -----------------------------------------------

    /// Serializes a single `TfvValue` into canonical TFV v1 token notation.
    public static func encodeValue(_ value: TfvValue) -> String {
        switch value {
        case .null:
            return "N"
        case .bool(let b):
            return b ? "T" : "F"
        case .int(let s):
            return "I" + s
        case .f64(let bits):
            return "D" + hexUInt64(bits)
        case .bytes(let b):
            return "X" + hexEncode(b)
        case .text(let s):
            return "S" + hexEncode(Array(s.utf8))
        case .list(let items):
            if items.isEmpty { return "L0" }
            return "L\(items.count) " + items.map(encodeValue).joined(separator: " ")
        case .map(let entries):
            if entries.isEmpty { return "M0" }
            let rendered = entries.map { "\(encodeValue($0.0)) \(encodeValue($0.1))" }
            return "M\(entries.count) " + rendered.joined(separator: " ")
        }
    }

    /// Serializes a `TfvRecord` into its canonical TFV v1 line (without trailing `\n`).
    public static func encodeRecord(_ record: TfvRecord) -> String {
        var parts: [String] = []
        parts.reserveCapacity(2 + record.fields.count * 2)
        parts.append(record.id)
        parts.append("R\(record.fields.count)")
        for (name, val) in record.fields {
            parts.append("K" + name)
            parts.append(encodeValue(val))
        }
        return parts.joined(separator: " ")
    }

    /// Serializes a list of `TfvRecord` values into a complete TFV v1 document.
    public static func encodeFile(_ records: [TfvRecord]) -> String {
        if records.isEmpty { return header + "\n" }
        var lines = [header]
        lines.reserveCapacity(1 + records.count)
        for r in records { lines.append(encodeRecord(r)) }
        return lines.joined(separator: "\n") + "\n"
    }

    // MARK: - IEEE-754 Float64 Big-Endian Bit Ops -----------------------------

    /// Converts a Swift `Double` into its raw 64-bit IEEE-754 bit pattern.
    public static func doubleToF64Bits(_ value: Double) -> UInt64 {
        value.bitPattern
    }

    /// Reconstructs a Swift `Double` from its raw 64-bit IEEE-754 bit pattern.
    public static func f64BitsToDouble(_ bits: UInt64) -> Double {
        Double(bitPattern: bits)
    }

    /// Encodes a 64-bit IEEE-754 bit pattern into 8 big-endian bytes.
    public static func f64BitsToBigEndianBytes(_ bits: UInt64) -> [UInt8] {
        var out = [UInt8](repeating: 0, count: 8)
        for i in 0..<8 {
            out[i] = UInt8(truncatingIfNeeded: bits >> UInt64((7 - i) * 8))
        }
        return out
    }

    /// Decodes 8 big-endian bytes into a 64-bit IEEE-754 bit pattern.
    public static func bigEndianBytesToF64Bits(_ bytes: [UInt8]) -> UInt64? {
        guard bytes.count == 8 else { return nil }
        var bits: UInt64 = 0
        for b in bytes {
            bits = (bits << 8) | UInt64(b)
        }
        return bits
    }

    /// Canonicalizes any IEEE-754 NaN payload to `0x7ff8000000000000` while
    /// keeping `-0.0` (`0x8000000000000000`) distinct from `+0.0` (`0x0000000000000000`).
    public static func canonicalF64(_ bits: UInt64) -> UInt64 {
        let expMask: UInt64 = 0x7ff0_0000_0000_0000
        let mantMask: UInt64 = 0x000f_ffff_ffff_ffff
        if (bits & expMask) == expMask && (bits & mantMask) != 0 {
            return canonicalQuietNaNBits
        }
        return bits
    }

    /// Bit-exact IEEE-754 equality (every NaN equals every NaN; `-0.0 != +0.0`).
    public static func f64Equals(_ a: Double, _ b: Double) -> Bool {
        canonicalF64(a.bitPattern) == canonicalF64(b.bitPattern)
    }

    // MARK: - Deep Equality & Swift Value Conversion --------------------------

    /// TF01 §3.1 bit-exact deep equality over `TfvValue` ASTs.
    public static func valuesEqual(_ a: TfvValue, _ b: TfvValue) -> Bool {
        switch (a, b) {
        case (.null, .null):
            return true
        case (.bool(let x), .bool(let y)):
            return x == y
        case (.int(let x), .int(let y)):
            return x == y
        case (.f64(let x), .f64(let y)):
            return canonicalF64(x) == canonicalF64(y)
        case (.bytes(let x), .bytes(let y)):
            return x == y
        case (.text(let x), .text(let y)):
            // Byte-exact comparison: "\u{e9}" != "e\u{301}".
            return x.utf8.elementsEqual(y.utf8)
        case (.list(let xs), .list(let ys)):
            guard xs.count == ys.count else { return false }
            for i in 0..<xs.count where !valuesEqual(xs[i], ys[i]) {
                return false
            }
            return true
        case (.map(let xs), .map(let ys)):
            guard xs.count == ys.count else { return false }
            var matched = [Bool](repeating: false, count: ys.count)
            for (kx, vx) in xs {
                var found = false
                for j in 0..<ys.count where !matched[j] {
                    if valuesEqual(kx, ys[j].0) {
                        if !valuesEqual(vx, ys[j].1) { return false }
                        matched[j] = true
                        found = true
                        break
                    }
                }
                if !found { return false }
            }
            return true
        default:
            return false
        }
    }

    /// Converts common Swift values into `TfvValue` for Level 1 `expect(...)` matchers.
    public static func toValue(_ value: Any?) throws -> TfvValue {
        guard let unwrapped = unwrapOptional(value) else {
            return .null
        }
        if let v = unwrapped as? TfvValue { return v }
        if let b = unwrapped as? Bool { return .bool(b) }
        if let i = unwrapped as? Int { return .int(String(i)) }
        if let i = unwrapped as? Int8 { return .int(String(i)) }
        if let i = unwrapped as? Int16 { return .int(String(i)) }
        if let i = unwrapped as? Int32 { return .int(String(i)) }
        if let i = unwrapped as? Int64 { return .int(String(i)) }
        if let u = unwrapped as? UInt { return .int(String(u)) }
        if let u = unwrapped as? UInt8 { return .int(String(u)) }
        if let u = unwrapped as? UInt16 { return .int(String(u)) }
        if let u = unwrapped as? UInt32 { return .int(String(u)) }
        if let u = unwrapped as? UInt64 { return .int(String(u)) }
        if let bi = unwrapped as? BigInt { return .int(bi.description) }
        if let d = unwrapped as? Double { return .f64(d.bitPattern) }
        if let f = unwrapped as? Float { return .f64(Double(f).bitPattern) }
        // Check byte buffers before generic arrays so `[UInt8]` becomes `.bytes`, not `.list`.
        if let bytes = unwrapped as? [UInt8] { return .bytes(bytes) }
        if let data = unwrapped as? Data { return .bytes(Array(data)) }
        if let s = unwrapped as? String { return .text(s) }
        if let pairs = unwrapped as? [(TfvValue, TfvValue)] {
            var seen = Set<String>()
            for (k, _) in pairs {
                let ck = canonicalKey(k)
                if !seen.insert(ck).inserted {
                    throw TfvError("duplicate map key")
                }
            }
            return .map(pairs)
        }
        if let arr = unwrapped as? [Any?] {
            return .list(try arr.map { try toValue($0) })
        }
        if let dict = unwrapped as? [AnyHashable: Any] {
            var entries: [(key: String, pair: (TfvValue, TfvValue))] = []
            entries.reserveCapacity(dict.count)
            var seen = Set<String>()
            for (k, v) in dict {
                let tk = try toValue(k.base)
                let ck = canonicalKey(tk)
                if !seen.insert(ck).inserted {
                    throw TfvError("duplicate map key")
                }
                let tv = try toValue(v)
                entries.append((ck, (tk, tv)))
            }
            entries.sort { $0.key.utf8.lexicographicallyPrecedes($1.key.utf8) }
            return .map(entries.map(\.pair))
        }
        throw TfvError("unsupported value type \(type(of: unwrapped))")
    }

    // MARK: - Internal Helpers ------------------------------------------------

    private static func canonicalKey(_ v: TfvValue) -> String {
        switch v {
        case .null: return "N"
        case .bool(let b): return b ? "T" : "F"
        case .int(let s): return "I" + s
        case .f64(let bits): return "D" + hexUInt64(canonicalF64(bits))
        case .bytes(let b): return "X" + hexEncode(b)
        case .text(let s): return "S" + hexEncode(Array(s.utf8))
        case .list(let items):
            return "L[" + items.map(canonicalKey).joined(separator: ",") + "]"
        case .map(let entries):
            let parts = entries.map { "\(canonicalKey($0.0)):\(canonicalKey($0.1))" }.sorted {
                $0.utf8.lexicographicallyPrecedes($1.utf8)
            }
            return "M{" + parts.joined(separator: ",") + "}"
        }
    }

    private static func isIdChar(_ c: UInt8) -> Bool {
        (c >= 0x61 && c <= 0x7A) || (c >= 0x41 && c <= 0x5A) || (c >= 0x30 && c <= 0x39)
            || c == UInt8(ascii: ".") || c == UInt8(ascii: "_") || c == UInt8(ascii: "/") || c == UInt8(ascii: "-")
    }

    private static func validFieldName(_ s: [UInt8]) -> Bool {
        guard let f = s.first, f >= 0x61, f <= 0x7A else { return false }
        return s.dropFirst().allSatisfy {
            ($0 >= 0x61 && $0 <= 0x7A) || ($0 >= 0x30 && $0 <= 0x39) || $0 == UInt8(ascii: "_")
        }
    }

    private struct Reader {
        let tokens: [[UInt8]]
        var pos: Int

        mutating func next() throws -> [UInt8] {
            if pos >= tokens.count { throw TfvError("record ends early") }
            pos += 1
            return tokens[pos - 1]
        }

        mutating func value(_ depth: Int) throws -> (value: TfvValue, canonicalKey: String) {
            let tok = try next()
            let tag = tok[0]
            let body = Array(tok.dropFirst())
            let tokText = String(decoding: tok, as: UTF8.self)
            switch tag {
            case UInt8(ascii: "N"):
                if !body.isEmpty { throw TfvError("unexpected body in \(q(tokText))") }
                return (.null, "N")
            case UInt8(ascii: "T"):
                if !body.isEmpty { throw TfvError("unexpected body in \(q(tokText))") }
                return (.bool(true), "T")
            case UInt8(ascii: "F"):
                if !body.isEmpty { throw TfvError("unexpected body in \(q(tokText))") }
                return (.bool(false), "F")
            case UInt8(ascii: "I"):
                try validateIntBytes(body)
                let intStr = String(decoding: body, as: UTF8.self)
                return (.int(intStr), "I" + intStr)
            case UInt8(ascii: "D"):
                guard body.count == 16, let raw = lowerHexBytes(body),
                      let bits = bigEndianBytesToF64Bits(raw) else {
                    throw TfvError("float needs exactly 16 lowercase hex digits: \(q(tokText))")
                }
                return (.f64(bits), "D" + hexUInt64(canonicalF64(bits)))
            case UInt8(ascii: "X"):
                guard let raw = lowerHexBytes(body) else {
                    throw TfvError("bytes need even-length lowercase hex: \(q(tokText))")
                }
                return (.bytes(raw), tokText)
            case UInt8(ascii: "S"):
                guard let raw = lowerHexBytes(body) else {
                    throw TfvError("text needs even-length lowercase hex: \(q(tokText))")
                }
                if !StrictJson.isValidUTF8(raw) {
                    throw TfvError("text is not strict UTF-8: \(q(tokText))")
                }
                return (.text(String(decoding: raw, as: UTF8.self)), tokText)
            case UInt8(ascii: "L"), UInt8(ascii: "M"):
                return try container(tag, body, depth)
            default:
                throw TfvError("unknown tag in \(q(tokText))")
            }
        }

        mutating func container(_ tag: UInt8, _ body: [UInt8], _ depth: Int) throws -> (value: TfvValue, canonicalKey: String) {
            if depth + 1 > Tfv.maxDepth {
                throw TfvError("nesting deeper than \(Tfv.maxDepth)")
            }
            let count = try canonicalNat(body)
            if tag == UInt8(ascii: "L") {
                var items: [TfvValue] = []
                var keyParts: [String] = []
                for _ in 0..<count {
                    let item = try value(depth + 1)
                    items.append(item.value)
                    keyParts.append(item.canonicalKey)
                }
                return (.list(items), "L[" + keyParts.joined(separator: ",") + "]")
            }
            var keys = Set<String>()
            var entries: [(TfvValue, TfvValue)] = []
            var keyParts: [String] = []
            for _ in 0..<count {
                let k = try value(depth + 1)
                let v = try value(depth + 1)
                if !keys.insert(k.canonicalKey).inserted {
                    throw TfvError("duplicate map key")
                }
                entries.append((k.value, v.value))
                keyParts.append("\(k.canonicalKey):\(v.canonicalKey)")
            }
            let sortedParts = keyParts.sorted { $0.utf8.lexicographicallyPrecedes($1.utf8) }
            return (.map(entries), "M{" + sortedParts.joined(separator: ",") + "}")
        }
    }

    private static func parseRecord(_ line: [UInt8]) throws -> TfvRecord {
        if line.contains(0x0D) { throw TfvError("carriage return in a record line") }
        let tokens = line.split(separator: 0x20, omittingEmptySubsequences: false).map { Array($0) }
        for t in tokens where t.isEmpty { throw TfvError("leading, trailing or doubled space") }
        if tokens.count < 2 { throw TfvError("a record needs an id and R<n>") }
        let id = tokens[0]
        if !id.allSatisfy(isIdChar) {
            throw TfvError("bad record id \(q(String(decoding: id, as: UTF8.self)))")
        }
        if tokens[1][0] != UInt8(ascii: "R") {
            throw TfvError("expected R<n>, got \(q(String(decoding: tokens[1], as: UTF8.self)))")
        }
        let count = try canonicalNat(Array(tokens[1].dropFirst()))
        var r = Reader(tokens: tokens, pos: 2)
        var seen = Set<[UInt8]>()
        var fields: [(String, TfvValue)] = []
        for _ in 0..<count {
            let keyTok = try r.next()
            let fieldBytes = Array(keyTok.dropFirst())
            if keyTok[0] != UInt8(ascii: "K") || !validFieldName(fieldBytes) {
                throw TfvError("bad field key \(q(String(decoding: keyTok, as: UTF8.self)))")
            }
            if !seen.insert(keyTok).inserted {
                throw TfvError("duplicate field \(q(String(decoding: fieldBytes, as: UTF8.self)))")
            }
            let val = try r.value(0)
            fields.append((String(decoding: fieldBytes, as: UTF8.self), val.value))
        }
        if r.pos != tokens.count { throw TfvError("trailing tokens after the last field") }
        return TfvRecord(id: String(decoding: id, as: UTF8.self), fields: fields)
    }

    /// 0 or digits without a leading zero. No allocation depends on the parsed count.
    private static func canonicalNat(_ s: [UInt8]) throws -> Int {
        let text = String(decoding: s, as: UTF8.self)
        if s.isEmpty { throw TfvError("empty count") }
        if !s.allSatisfy({ $0 >= 0x30 && $0 <= 0x39 }) { throw TfvError("non-digit in count \(q(text))") }
        if s.count > 1 && s[0] == 0x30 { throw TfvError("leading zero in count \(q(text))") }
        if s.count > 9 { throw TfvError("count \(q(text)) too large") }
        return Int(text)!
    }

    private static func lowerHexBytes(_ s: [UInt8]) -> [UInt8]? {
        if s.count % 2 != 0 { return nil }
        var out: [UInt8] = []
        out.reserveCapacity(s.count / 2)
        var i = 0
        while i < s.count {
            guard let hi = hexVal(s[i]), let lo = hexVal(s[i + 1]) else { return nil }
            out.append((hi << 4) | lo)
            i += 2
        }
        return out
    }

    private static func hexVal(_ c: UInt8) -> UInt8? {
        if c >= 0x30 && c <= 0x39 { return c - 0x30 }
        if c >= 0x61 && c <= 0x66 { return c - 0x61 + 10 }
        return nil
    }

    private static func hexEncode(_ bytes: [UInt8]) -> String {
        var out: [UInt8] = []
        out.reserveCapacity(bytes.count * 2)
        for b in bytes {
            out.append(hexDigits[Int(b >> 4)])
            out.append(hexDigits[Int(b & 0x0f)])
        }
        return String(decoding: out, as: UTF8.self)
    }

    private static func hexUInt64(_ bits: UInt64) -> String {
        hexEncode(f64BitsToBigEndianBytes(bits))
    }

    static func validateIntBytes(_ body: [UInt8]) throws {
        let neg = body.first == UInt8(ascii: "-")
        let digits = neg ? Array(body.dropFirst()) : body
        let text = String(decoding: body, as: UTF8.self)
        if digits.isEmpty { throw TfvError("empty integer") }
        if !digits.allSatisfy({ $0 >= 0x30 && $0 <= 0x39 }) { throw TfvError("non-digit in integer \(q(text))") }
        if digits[0] == 0x30 && (digits.count > 1 || neg) { throw TfvError("non-canonical integer \(q(text))") }
        if digits.count > maxIntDigits { throw TfvError("integer of \(digits.count) digits exceeds \(maxIntDigits)") }
    }
}

private protocol _AnyOptional {
    var _unwrapped: Any? { get }
}

extension Optional: _AnyOptional {
    var _unwrapped: Any? {
        switch self {
        case .none: return nil
        case .some(let wrapped): return wrapped
        }
    }
}

func unwrapOptional(_ value: Any?) -> Any? {
    var current: Any? = value
    while let some = current {
        if let opt = some as? _AnyOptional {
            current = opt._unwrapped
        } else {
            return some
        }
    }
    return nil
}

private extension String {
    func replacingAscii(_ target: Character, with replacement: String) -> String {
        var out = ""
        for ch in self {
            if ch == target { out += replacement } else { out.append(ch) }
        }
        return out
    }
}

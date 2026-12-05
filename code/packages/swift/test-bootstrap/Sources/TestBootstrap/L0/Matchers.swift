// ============================================================================
// Matchers.swift -- Level 1 assertion matchers built on TF01 deep equality
// (TF00, TF01l section 8)
// ============================================================================
//
// `expect(actual)` wraps any value in an `Expectation<T>` supporting `.not`
// negation and throwing `BootstrapAssertionError` on mismatch.

import Foundation

/// Error thrown when a Level 1 `expect(...)` matcher fails.
public struct BootstrapAssertionError: Error, Equatable, Sendable, CustomStringConvertible {
    public let message: String
    public let operatorName: String?

    public init(_ message: String, operatorName: String? = nil) {
        self.message = message
        self.operatorName = operatorName
    }

    public var description: String { "AssertionError: \(message)" }
}

/// Entry point for Level 1 assertions (`expect(actual).toEqual(expected)`).
public func expect<T>(_ actual: T) -> Expectation<T> {
    Expectation(actual, isNot: false)
}

/// Convenience entry point wrapping any throwing expression `() throws -> R`
/// for `.toThrow(...)` assertions.
public func expectThrown<R>(_ block: @escaping () throws -> R) -> Expectation<() throws -> Void> {
    Expectation({ _ = try block() }, isNot: false)
}

/// Fluent Level 1 assertion wrapper with `.not` inversion.
public struct Expectation<T> {
    public let actual: T
    private let isNot: Bool

    public init(_ actual: T, isNot: Bool = false) {
        self.actual = actual
        self.isNot = isNot
    }

    /// Returns an inverted expectation whose next matcher requires the opposite outcome.
    public var not: Expectation<T> {
        Expectation(actual, isNot: !isNot)
    }

    private func evaluate(_ pass: Bool, _ message: String, operatorName: String) throws {
        let effective = isNot ? !pass : pass
        if !effective {
            let rendered = isNot ? "not \(message)" : message
            throw BootstrapAssertionError(rendered, operatorName: operatorName)
        }
    }

    // MARK: - Identity & Equality ---------------------------------------------

    /// Strict identity / value match: `Double`/`Float` use canonical IEEE-754 bit
    /// equality (`-0.0 != +0.0`, `NaN == NaN`); `String` uses UTF-8 byte equality;
    /// `AnyObject` uses reference identity (`===`).
    @discardableResult
    public func toBe(_ expected: Any?) throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        let e = unwrapOptional(expected)
        let pass = sameValue(a, e)
        try evaluate(pass, "expected \(describeValue(a)) to be \(describeValue(e))", operatorName: "toBe")
        return self
    }

    /// TF01 structural and bit-exact deep equality via `Tfv.toValue` and `Tfv.valuesEqual`.
    @discardableResult
    public func toEqual(_ expected: Any?) throws -> Expectation<T> {
        let aVal: TfvValue
        let eVal: TfvValue
        do {
            aVal = try Tfv.toValue(actual)
            eVal = try Tfv.toValue(expected)
        } catch {
            throw BootstrapAssertionError("toEqual conversion failed: \(error)", operatorName: "toEqual")
        }
        let pass = Tfv.valuesEqual(aVal, eVal)
        try evaluate(
            pass,
            "expected \(Tfv.encodeValue(aVal)) to equal \(Tfv.encodeValue(eVal))",
            operatorName: "toEqual"
        )
        return self
    }

    /// Structural TF01 deep equality plus recursive Swift runtime type compatibility.
    @discardableResult
    public func toStrictEqual(_ expected: Any?) throws -> Expectation<T> {
        let aVal: TfvValue
        let eVal: TfvValue
        do {
            aVal = try Tfv.toValue(actual)
            eVal = try Tfv.toValue(expected)
        } catch {
            throw BootstrapAssertionError("toStrictEqual conversion failed: \(error)", operatorName: "toStrictEqual")
        }
        let pass = Tfv.valuesEqual(aVal, eVal) && sameRuntimeShape(actual, expected)
        try evaluate(
            pass,
            "expected \(Tfv.encodeValue(aVal)) to strictly equal \(Tfv.encodeValue(eVal))",
            operatorName: "toStrictEqual"
        )
        return self
    }

    // MARK: - Boolean & Nullity -----------------------------------------------

    @discardableResult
    public func toBeTrue() throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        let pass = (a as? Bool) == true
        try evaluate(pass, "expected \(describeValue(a)) to be true", operatorName: "toBeTrue")
        return self
    }

    @discardableResult
    public func toBeFalse() throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        let pass = (a as? Bool) == false
        try evaluate(pass, "expected \(describeValue(a)) to be false", operatorName: "toBeFalse")
        return self
    }

    @discardableResult
    public func toBeTruthy() throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        try evaluate(isTruthy(a), "expected \(describeValue(a)) to be truthy", operatorName: "toBeTruthy")
        return self
    }

    @discardableResult
    public func toBeFalsy() throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        try evaluate(!isTruthy(a), "expected \(describeValue(a)) to be falsy", operatorName: "toBeFalsy")
        return self
    }

    @discardableResult
    public func toBeNull() throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        try evaluate(a == nil, "expected \(describeValue(a)) to be null", operatorName: "toBeNull")
        return self
    }

    @discardableResult
    public func toBeNotNull() throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        try evaluate(a != nil, "expected value not to be null", operatorName: "toBeNotNull")
        return self
    }

    @discardableResult
    public func toBeNaN() throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        let pass: Bool
        if let d = a as? Double {
            pass = d.isNaN
        } else if let f = a as? Float {
            pass = f.isNaN
        } else {
            pass = false
        }
        try evaluate(pass, "expected \(describeValue(a)) to be NaN", operatorName: "toBeNaN")
        return self
    }

    // MARK: - Ordering & Proximity --------------------------------------------

    @discardableResult
    public func toBeGreaterThan(_ expected: Any) throws -> Expectation<T> {
        let cmp = try requireCompare(actual, expected, operatorName: "toBeGreaterThan")
        try evaluate(cmp > 0, "expected \(describeValue(actual)) > \(describeValue(expected))", operatorName: "toBeGreaterThan")
        return self
    }

    @discardableResult
    public func toBeGreaterThanOrEqual(_ expected: Any) throws -> Expectation<T> {
        let cmp = try requireCompare(actual, expected, operatorName: "toBeGreaterThanOrEqual")
        try evaluate(cmp >= 0, "expected \(describeValue(actual)) >= \(describeValue(expected))", operatorName: "toBeGreaterThanOrEqual")
        return self
    }

    @discardableResult
    public func toBeLessThan(_ expected: Any) throws -> Expectation<T> {
        let cmp = try requireCompare(actual, expected, operatorName: "toBeLessThan")
        try evaluate(cmp < 0, "expected \(describeValue(actual)) < \(describeValue(expected))", operatorName: "toBeLessThan")
        return self
    }

    @discardableResult
    public func toBeLessThanOrEqual(_ expected: Any) throws -> Expectation<T> {
        let cmp = try requireCompare(actual, expected, operatorName: "toBeLessThanOrEqual")
        try evaluate(cmp <= 0, "expected \(describeValue(actual)) <= \(describeValue(expected))", operatorName: "toBeLessThanOrEqual")
        return self
    }

    @discardableResult
    public func toBeCloseTo(_ expected: Double, precision: Int = 2) throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        guard let num = toDouble(a) else {
            throw BootstrapAssertionError("toBeCloseTo requires a numeric value, got \(describeValue(a))", operatorName: "toBeCloseTo")
        }
        let tolerance = pow(10.0, -Double(precision)) / 2.0
        let pass = !num.isNaN && !expected.isNaN && abs(num - expected) < tolerance
        try evaluate(
            pass,
            "expected \(num) to be close to \(expected) within \(tolerance)",
            operatorName: "toBeCloseTo"
        )
        return self
    }

    // MARK: - Collections & Types ---------------------------------------------

    @discardableResult
    public func toContain(_ item: Any?) throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        let needle = unwrapOptional(item)
        var pass = false
        if let s = a as? String, let sub = needle as? String {
            pass = sub.isEmpty || s.contains(sub)
        } else if let bytes = a as? [UInt8], let byteVal = toByte(needle) {
            pass = bytes.contains(byteVal)
        } else if let data = a as? Data, let byteVal = toByte(needle) {
            pass = data.contains(byteVal)
        } else if let seq = a as? _ElementIterable {
            let targetVal = try? Tfv.toValue(needle)
            for elem in seq._elementsAsAny() {
                if let tv = targetVal, let ev = try? Tfv.toValue(elem), Tfv.valuesEqual(ev, tv) {
                    pass = true
                    break
                } else if sameValue(unwrapOptional(elem), needle) {
                    pass = true
                    break
                }
            }
        } else if let dict = a as? _DictSearchable {
            let targetVal = try? Tfv.toValue(needle)
            for key in dict._keysAsAny() {
                if let tv = targetVal, let kv = try? Tfv.toValue(key), Tfv.valuesEqual(kv, tv) {
                    pass = true
                    break
                } else if sameValue(unwrapOptional(key), needle) {
                    pass = true
                    break
                }
            }
        } else {
            throw BootstrapAssertionError("toContain is not supported for \(describeValue(a))", operatorName: "toContain")
        }
        try evaluate(pass, "expected \(describeValue(a)) to contain \(describeValue(needle))", operatorName: "toContain")
        return self
    }

    @discardableResult
    public func toHaveLength(_ expectedLength: Int) throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        guard let measurable = a as? _LengthMeasurable else {
            throw BootstrapAssertionError("toHaveLength requires String or Collection, got \(describeValue(a))", operatorName: "toHaveLength")
        }
        let len = measurable._tfLength
        try evaluate(len == expectedLength, "expected length \(expectedLength), got \(len)", operatorName: "toHaveLength")
        return self
    }

    @discardableResult
    public func toBeInstanceOf<E>(_ expectedType: E.Type) throws -> Expectation<T> {
        let a = unwrapOptional(actual)
        let pass = a is E
        try evaluate(pass, "expected \(describeValue(a)) to be instance of \(expectedType)", operatorName: "toBeInstanceOf")
        return self
    }
}

// MARK: - Throwing Matchers ---------------------------------------------------

public extension Expectation {
    @discardableResult
    func toThrow<R>() throws -> Expectation<T> where T == (() throws -> R) {
        try toThrowImpl(actual, expectedSubstring: nil, matchesType: nil)
    }

    @discardableResult
    func toThrow<R>(substring: String) throws -> Expectation<T> where T == (() throws -> R) {
        try toThrowImpl(actual, expectedSubstring: substring, matchesType: nil)
    }

    @discardableResult
    func toThrow<R, E: Error>(_ errorType: E.Type) throws -> Expectation<T> where T == (() throws -> R) {
        try toThrowImpl(actual, expectedSubstring: nil, matchesType: { $0 is E })
    }

    private func toThrowImpl<R>(
        _ block: () throws -> R,
        expectedSubstring: String?,
        matchesType: ((Error) -> Bool)?
    ) throws -> Expectation<T> {
        var caught: Error?
        do {
            _ = try block()
        } catch {
            caught = error
        }
        guard let error = caught else {
            try evaluate(false, "expected action to throw, but it returned normally", operatorName: "toThrow")
            return self
        }
        if let matchesType {
            let ok = matchesType(error)
            try evaluate(ok, "expected thrown error to match expected type, got \(type(of: error))", operatorName: "toThrow")
            return self
        }
        if let expectedSubstring {
            let desc = String(describing: error)
            let ok = desc.contains(expectedSubstring)
            try evaluate(
                ok,
                "expected error description \"\(desc)\" to contain \"\(expectedSubstring)\"",
                operatorName: "toThrow"
            )
            return self
        }
        try evaluate(true, "action threw \(type(of: error))", operatorName: "toThrow")
        return self
    }
}

// MARK: - Private Matcher Helpers ---------------------------------------------

private protocol _LengthMeasurable {
    var _tfLength: Int { get }
}

private protocol _ElementIterable {
    func _elementsAsAny() -> [Any]
}

private protocol _DictSearchable {
    func _keysAsAny() -> [Any]
}

extension String: _LengthMeasurable { var _tfLength: Int { count } }
extension Data: _LengthMeasurable { var _tfLength: Int { count } }
extension Array: _LengthMeasurable, _ElementIterable {
    var _tfLength: Int { count }
    func _elementsAsAny() -> [Any] { map { $0 as Any } }
}
extension ArraySlice: _LengthMeasurable, _ElementIterable {
    var _tfLength: Int { count }
    func _elementsAsAny() -> [Any] { map { $0 as Any } }
}
extension Set: _LengthMeasurable, _ElementIterable {
    var _tfLength: Int { count }
    func _elementsAsAny() -> [Any] { map { $0 as Any } }
}
extension Dictionary: _LengthMeasurable, _DictSearchable {
    var _tfLength: Int { count }
    func _keysAsAny() -> [Any] { keys.map { $0 as Any } }
}

private func sameValue(_ a: Any?, _ b: Any?) -> Bool {
    guard let a else { return b == nil }
    guard let b else { return false }
    if let x = a as? Double, let y = b as? Double { return Tfv.f64Equals(x, y) }
    if let x = a as? Float, let y = b as? Float { return Tfv.f64Equals(Double(x), Double(y)) }
    if let x = a as? String, let y = b as? String { return x.utf8.elementsEqual(y.utf8) }
    if let x = a as? Bool, let y = b as? Bool { return x == y }
    if let x = a as? BigInt, let y = b as? BigInt { return x == y }
    if let x = a as? Int, let y = b as? Int { return x == y }
    if let x = a as? Int64, let y = b as? Int64 { return x == y }
    if let x = a as? UInt64, let y = b as? UInt64 { return x == y }
    if let x = a as? UInt8, let y = b as? UInt8 { return x == y }
    if let x = a as? [UInt8], let y = b as? [UInt8] { return x == y }
    if let x = a as? Data, let y = b as? Data { return x == y }
    if let x = a as? TfvValue, let y = b as? TfvValue { return Tfv.valuesEqual(x, y) }
    let objA = a as AnyObject
    let objB = b as AnyObject
    if type(of: a) is AnyClass && type(of: b) is AnyClass {
        return objA === objB
    }
    return false
}

private func sameRuntimeShape(_ a: Any?, _ b: Any?) -> Bool {
    let ua = unwrapOptional(a)
    let ub = unwrapOptional(b)
    if ua == nil || ub == nil { return ua == nil && ub == nil }
    guard let x = ua, let y = ub else { return false }
    if type(of: x) != type(of: y) { return false }
    if let xs = x as? [Any?], let ys = y as? [Any?] {
        guard xs.count == ys.count else { return false }
        for i in 0..<xs.count where !sameRuntimeShape(xs[i], ys[i]) {
            return false
        }
    }
    return true
}

private func isTruthy(_ value: Any?) -> Bool {
    guard let v = value else { return false }
    if let b = v as? Bool { return b }
    if let i = v as? Int { return i != 0 }
    if let i = v as? Int64 { return i != 0 }
    if let u = v as? UInt64 { return u != 0 }
    if let bi = v as? BigInt { return !bi.isZero }
    if let d = v as? Double { return d != 0.0 && !d.isNaN }
    if let f = v as? Float { return f != 0.0 && !f.isNaN }
    if let s = v as? String { return !s.isEmpty }
    if let m = v as? _LengthMeasurable { return m._tfLength > 0 }
    return true
}

private func toDouble(_ value: Any?) -> Double? {
    guard let v = value else { return nil }
    if let d = v as? Double { return d }
    if let f = v as? Float { return Double(f) }
    if let i = v as? Int { return Double(i) }
    if let i = v as? Int64 { return Double(i) }
    if let u = v as? UInt64 { return Double(u) }
    if let u = v as? UInt8 { return Double(u) }
    return nil
}

private func toByte(_ value: Any?) -> UInt8? {
    guard let v = value else { return nil }
    if let u = v as? UInt8 { return u }
    if let i = v as? Int, i >= 0, i <= 255 { return UInt8(i) }
    return nil
}

private func toBigInt(_ value: Any?) -> BigInt? {
    guard let v = value else { return nil }
    if let bi = v as? BigInt { return bi }
    if let i = v as? Int { return BigInt(i) }
    if let i = v as? Int8 { return BigInt(Int(i)) }
    if let i = v as? Int16 { return BigInt(Int(i)) }
    if let i = v as? Int32 { return BigInt(Int(i)) }
    if let i = v as? Int64 { return try? BigInt.parse(String(i)) }
    if let u = v as? UInt8 { return BigInt(Int(u)) }
    if let u = v as? UInt16 { return BigInt(Int(u)) }
    if let u = v as? UInt32 { return BigInt(UInt64(u)) }
    if let u = v as? UInt64 { return BigInt(u) }
    return nil
}

private func requireCompare(_ a: Any?, _ b: Any?, operatorName: String) throws -> Int {
    let ua = unwrapOptional(a)
    let ub = unwrapOptional(b)
    if let s1 = ua as? String, let s2 = ub as? String {
        if s1 == s2 { return 0 }
        return s1 < s2 ? -1 : 1
    }
    if let da = ua as? Double, da.isNaN {
        throw BootstrapAssertionError("cannot order NaN", operatorName: operatorName)
    }
    if let db = ub as? Double, db.isNaN {
        throw BootstrapAssertionError("cannot order NaN", operatorName: operatorName)
    }
    if let fa = ua as? Float, fa.isNaN {
        throw BootstrapAssertionError("cannot order NaN", operatorName: operatorName)
    }
    if let fb = ub as? Float, fb.isNaN {
        throw BootstrapAssertionError("cannot order NaN", operatorName: operatorName)
    }
    if let bi1 = toBigInt(ua), let bi2 = toBigInt(ub) {
        return BigInt.compare(bi1, bi2)
    }
    if let d1 = toDouble(ua), let d2 = toDouble(ub) {
        if d1 < d2 { return -1 }
        if d1 > d2 { return 1 }
        return 0
    }
    throw BootstrapAssertionError(
        "values \(describeValue(ua)) and \(describeValue(ub)) are not comparable",
        operatorName: operatorName
    )
}

private func describeValue(_ value: Any?) -> String {
    guard let v = unwrapOptional(value) else { return "nil" }
    return Canon.render(v)
}

import Foundation
import XCTest
@testable import TestBootstrap

final class MatchersTests: XCTestCase {
    private final class BoxObj {
        let v: Int
        init(_ v: Int) { self.v = v }
    }

    private enum SampleErr: Error, CustomStringConvertible {
        case boom(String)
        case other
        var description: String {
            switch self {
            case .boom(let s): return "boom: \(s)"
            case .other: return "other"
            }
        }
    }

    func testToBeAndNotToBe() throws {
        try expect(42).toBe(42)
        try expect(42).not.toBe(43)
        try expect(Double.nan).toBe(Double.nan)
        try expect(-0.0).not.toBe(0.0)
        try expect(Float(-0.0)).not.toBe(Float(0.0))
        try expect("\u{e9}").not.toBe("e\u{301}")
        try expect("\u{e9}").toBe("\u{e9}")
        try expect(BigInt(123)).toBe(BigInt(123))
        try expect(true).toBe(true)
        try expect([UInt8]([1, 2])).toBe([UInt8]([1, 2]))
        try expect(Data([1, 2])).toBe(Data([1, 2]))
        let nilInt: Int? = nil
        try expect(nilInt).toBe(nil)
        let boxA = BoxObj(1)
        let boxB = BoxObj(1)
        try expect(boxA).toBe(boxA)
        try expect(boxA).not.toBe(boxB)
        try expect(Int64(9)).toBe(Int64(9))
        try expect(UInt64(9)).toBe(UInt64(9))
        try expect(UInt8(9)).toBe(UInt8(9))
        try expect(TfvValue.null).toBe(TfvValue.null)
        try expect(1).not.toBe(nil)
        XCTAssertThrowsError(try expect(1).toBe(2)) { err in
            let bae = err as! BootstrapAssertionError
            XCTAssertTrue(bae.description.hasPrefix("AssertionError: "))
        }
        XCTAssertThrowsError(try expect(1).not.toBe(1))
    }

    func testToEqualAndToStrictEqual() throws {
        try expect(["b": 2, "a": 1]).toEqual(["a": 1, "b": 2])
        try expect([1, 2, 3]).toEqual([1, 2, 3])
        try expect([UInt8]([0x61])).not.toEqual("a")
        try expect(1).not.toEqual(1.0)
        try expect(-0.0).not.toEqual(0.0)
        try expect(Double.nan).toEqual(Double.nan)

        try expect([1, 2]).toStrictEqual([1, 2])
        try expect(Int(5)).not.toStrictEqual(Int64(5))
        try expect(Float(1.0)).not.toStrictEqual(Double(1.0))
        try expect([UInt8]([1])).not.toStrictEqual([1])
        let nilA: Int? = nil
        let nilB: String? = nil
        try expect(nilA).toStrictEqual(nilB)

        struct Bad {}
        XCTAssertThrowsError(try expect(Bad()).toEqual(1))
        XCTAssertThrowsError(try expect(Bad()).toStrictEqual(1))
    }

    func testBooleansNullityAndNaN() throws {
        try expect(true).toBeTrue()
        try expect(false).toBeFalse()
        try expect(1).not.toBeTrue()
        try expect(0).not.toBeFalse()

        try expect(true).toBeTruthy()
        try expect(1).toBeTruthy()
        try expect("hi").toBeTruthy()
        try expect([1]).toBeTruthy()
        try expect(BigInt(1)).toBeTruthy()

        try expect(false).toBeFalsy()
        try expect(0).toBeFalsy()
        try expect("").toBeFalsy()
        try expect([Int]()).toBeFalsy()
        try expect(Double.nan).toBeFalsy()
        let nilStr: String? = nil
        try expect(nilStr).toBeFalsy()

        try expect(nilStr).toBeNull()
        try expect("ok").toBeNotNull()
        try expect(Double.nan).toBeNaN()
        try expect(Float.nan).toBeNaN()
        try expect(1.0).not.toBeNaN()
        try expect("not-a-number").not.toBeNaN()
        try expect(Float(2.5)).toBeTruthy()
        try expect(Int64(2)).toBeTruthy()
        try expect(UInt64(2)).toBeTruthy()
        try expect(boxTruthyDummy()).toBeTruthy()
    }

    func testOrderingAndProximity() throws {
        try expect(10).toBeGreaterThan(5)
        try expect(10).toBeGreaterThanOrEqual(10)
        try expect(5).toBeLessThan(10)
        try expect(5).toBeLessThanOrEqual(5)
        try expect(BigInt(100)).toBeGreaterThan(BigInt(99))
        try expect("b").toBeGreaterThan("a")
        try expect(Int8(5)).toBeGreaterThan(Int8(4))
        try expect(Int16(5)).toBeGreaterThan(Int16(4))
        try expect(Int32(5)).toBeGreaterThan(Int32(4))
        try expect(Int64(5)).toBeGreaterThan(Int64(4))
        try expect(UInt8(5)).toBeGreaterThan(UInt8(4))
        try expect(UInt16(5)).toBeGreaterThan(UInt16(4))
        try expect(UInt32(5)).toBeGreaterThan(UInt32(4))
        try expect(UInt64(5)).toBeGreaterThan(UInt64(4))
        try expect(Float(2.5)).toBeGreaterThan(Float(1.5))
        try expect(3.14159).toBeCloseTo(3.14, precision: 2)
        try expect(3.14159).not.toBeCloseTo(3.14, precision: 4)
        XCTAssertThrowsError(try expect(Double.nan).toBeGreaterThan(0.0))
        XCTAssertThrowsError(try expect(0.0).toBeGreaterThan(Double.nan))
        XCTAssertThrowsError(try expect(Float.nan).toBeGreaterThan(Float(0)))
        XCTAssertThrowsError(try expect(Float(0)).toBeGreaterThan(Float.nan))
        XCTAssertThrowsError(try expect(BoxObj(1)).toBeGreaterThan(BoxObj(2)))
        XCTAssertThrowsError(try expect("not-num").toBeCloseTo(1.0))
    }

    func testContainLengthInstanceOfAndThrow() throws {
        try expect("hello world").toContain("world")
        try expect("hello").not.toContain("bye")
        try expect([1, 2, 3]).toContain(2)
        try expect([UInt8]([10, 20])).toContain(20)
        try expect(Data([10, 20])).toContain(UInt8(10))
        try expect(Set(["a", "b"])).toContain("a")
        try expect(["k": 1]).toContain("k")
        try expect(["k": 1]).not.toContain("missing")

        try expect("abc").toHaveLength(3)
        try expect([1, 2]).toHaveLength(2)
        try expect([1, 2, 3][1...2]).toHaveLength(2)
        try expect([1, 2, 3][1...2]).toContain(2)
        try expect(Data([1, 2, 3, 4])).toHaveLength(4)
        try expect(["a": 1]).toHaveLength(1)
        try expect(Set([1, 2])).toHaveLength(2)
        XCTAssertThrowsError(try expect(42).toHaveLength(1))
        XCTAssertThrowsError(try expect(42).toContain(1))

        let box = BoxObj(9)
        try expect(box).toBeInstanceOf(BoxObj.self)
        try expect("str").not.toBeInstanceOf(BoxObj.self)

        try expect { throw SampleErr.boom("bad token") }.toThrow()
        try expect { throw SampleErr.boom("bad token") }.toThrow(substring: "bad token")
        try expect { throw SampleErr.boom("x") }.toThrow(SampleErr.self)
        try expect { () -> Int in throw SampleErr.other }.toThrow()
        try expect { () -> Int in 42 }.not.toThrow()
        try expectThrown { _ = try Tfv.parseFile("bad") }.toThrow(TfvError.self)
        XCTAssertThrowsError(try expect { () -> Void in }.toThrow())
    }

    private func boxTruthyDummy() -> BoxObj { BoxObj(1) }
}

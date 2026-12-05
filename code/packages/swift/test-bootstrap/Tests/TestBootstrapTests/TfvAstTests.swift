import Foundation
import XCTest
@testable import TestBootstrap

final class TfvAstTests: XCTestCase {
    private func casesTfvURL() -> URL {
        Support.fixtureURL()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("test-bootstrap-v1/cases.tfv")
    }

    func testRealCorpusParsesAndRoundTripsByteForByte() throws {
        let raw = try String(contentsOf: casesTfvURL(), encoding: .utf8)
        let records = try Tfv.parseFile(raw)
        XCTAssertEqual(records.count, 85)
        let reencoded = Tfv.encodeFile(records)
        let rawLines = raw.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        let reLines = reencoded.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        XCTAssertEqual(reLines, rawLines)
    }

    func testValueFactoriesAccessorsAndRecordFieldLookup() throws {
        let i = try TfvValue.intValue("-42")
        XCTAssertEqual(i.asInt, -42)
        XCTAssertNil(i.asUInt64)
        XCTAssertEqual(TfvValue.fromUInt64(UInt64.max).asUInt64, UInt64.max)
        XCTAssertEqual(TfvValue.fromInt(7).asInt, 7)
        XCTAssertEqual(TfvValue.fromBigInt(BigInt(-99)).asInt, -99)
        XCTAssertEqual(Tfv.encodeValue(TfvValue.fromDouble(-0.0)), "D8000000000000000")
        XCTAssertEqual(TfvValue.text("hi").asText, "hi")
        XCTAssertEqual(TfvValue.bytes([1, 2]).asBytes, [1, 2])
        XCTAssertEqual(TfvValue.list([.null]).asList?.count, 1)
        XCTAssertEqual(TfvValue.map([(.text("k"), .bool(true))]).asMap?.count, 1)
        XCTAssertNil(TfvValue.null.asText)
        XCTAssertNil(TfvValue.null.asBytes)
        XCTAssertNil(TfvValue.null.asList)
        XCTAssertNil(TfvValue.null.asMap)

        XCTAssertThrowsError(try TfvValue.intValue("-0"))
        XCTAssertThrowsError(try TfvValue.intValue("007"))
        XCTAssertThrowsError(try TfvValue.intValue(String(repeating: "9", count: 1001)))

        let rec = TfvRecord(id: "r1", fields: [("\u{e9}", .int("1")), ("e\u{301}", .int("2"))])
        XCTAssertEqual(Tfv.encodeValue(rec.field("\u{e9}")!), "I1")
        XCTAssertEqual(Tfv.encodeValue(rec.field("e\u{301}")!), "I2")
        XCTAssertNil(rec.field("missing"))
    }

    func testFloat64BigEndianBitOpsAndCanonicalNaN() {
        let negZeroBits: UInt64 = 0x8000_0000_0000_0000
        let posZeroBits: UInt64 = 0x0000_0000_0000_0000
        XCTAssertEqual(Tfv.doubleToF64Bits(-0.0), negZeroBits)
        XCTAssertEqual(Tfv.doubleToF64Bits(0.0), posZeroBits)
        XCTAssertFalse(Tfv.f64Equals(-0.0, 0.0))
        XCTAssertTrue(Tfv.f64Equals(Tfv.f64BitsToDouble(negZeroBits), -0.0))

        let beBytes = Tfv.f64BitsToBigEndianBytes(0x3ff0_0000_0000_0000)
        XCTAssertEqual(beBytes, [0x3f, 0xf0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00])
        XCTAssertEqual(Tfv.bigEndianBytesToF64Bits(beBytes), 0x3ff0_0000_0000_0000)
        XCTAssertNil(Tfv.bigEndianBytesToF64Bits([0x3f]))

        let signalingNaN: UInt64 = 0x7ff0_0000_0000_0001
        let payloadNaN: UInt64 = 0xfff8_1234_5678_9abc
        XCTAssertEqual(Tfv.canonicalF64(signalingNaN), 0x7ff8_0000_0000_0000)
        XCTAssertEqual(Tfv.canonicalF64(payloadNaN), 0x7ff8_0000_0000_0000)
        XCTAssertTrue(Tfv.f64Equals(Tfv.f64BitsToDouble(signalingNaN), Tfv.f64BitsToDouble(payloadNaN)))
        XCTAssertTrue(Tfv.f64Equals(.infinity, .infinity))
        XCTAssertFalse(Tfv.f64Equals(.infinity, -.infinity))
    }

    func testParseFileAcceptsValidEdgeCasesAndRejectsAllViolations() throws {
        // Empty records file, trailing newline optional, comments including \r inside # line.
        XCTAssertEqual(try Tfv.parseFile("tfv 1").count, 0)
        XCTAssertEqual(try Tfv.parseFile("tfv 1\n\n# comment with cr \r\n").count, 0)
        XCTAssertEqual(Tfv.encodeFile([]), "tfv 1\n")

        // Depth 64 accepted, depth 65 rejected (lists, maps, and mixed).
        let depth64List = "tfv 1\nr R1 Kv " + String(repeating: "L1 ", count: 64) + "N\n"
        XCTAssertEqual(try Tfv.parseFile(depth64List).count, 1)
        let depth65List = "tfv 1\nr R1 Kv " + String(repeating: "L1 ", count: 65) + "N\n"
        XCTAssertThrowsError(try Tfv.parseFile(depth65List))

        let depth64Map = "tfv 1\nr R1 Kv " + String(repeating: "M1 I1 ", count: 64) + "N\n"
        XCTAssertEqual(try Tfv.parseFile(depth64Map).count, 1)
        let depth65Map = "tfv 1\nr R1 Kv " + String(repeating: "M1 I1 ", count: 65) + "N\n"
        XCTAssertThrowsError(try Tfv.parseFile(depth65Map))

        // 1000-digit ints accepted, 1001 rejected in both signs.
        let d1000 = String(repeating: "9", count: 1000)
        let d1001 = String(repeating: "9", count: 1001)
        XCTAssertEqual(try Tfv.parseFile("tfv 1\na R1 Kv I\(d1000)\nb R1 Kv I-\(d1000)\n").count, 2)
        XCTAssertThrowsError(try Tfv.parseFile("tfv 1\na R1 Kv I\(d1001)\n"))
        XCTAssertThrowsError(try Tfv.parseFile("tfv 1\na R1 Kv I-\(d1001)\n"))

        // Duplicate NaN map keys with distinct bit patterns rejected.
        XCTAssertThrowsError(try Tfv.parseFile("tfv 1\nr R1 Kv M2 D7ff8000000000000 I1 D7ff0000000000001 I2\n"))

        // BOM, CRLF header, empty, single newline, non-breaking space, tab, Arabic-Indic digit, UTF-8 violations.
        let rejected = [
            "",
            "\n",
            "\u{feff}tfv 1\n",
            "tfv 1\r\n",
            "tfv 1\nr R1 Kv N \n",
            "tfv 1\nr\tR1 Kv N\n",
            "tfv 1\nr\u{00a0}R1 Kv N\n",
            "tfv 1\nr R1 Kv I\u{0662}\n",
            "tfv 1\nr R1 Kv N1\n",
            "tfv 1\nr R1 Kv F0\n",
            "tfv 1\nr R1 Kv Seda080\n",
            "tfv 1\nr R1 Kv Sf4908080\n",
            "tfv 1\nr R1 Kv S80\n",
            "tfv 1\nr R1 Kv M0\nr R1 Kv M0\n",
            "tfv 1\nr R1 Kv X00\nr R1 Kv X00\n",
            "tfv 1\nr R1 Ka\n",
            "tfv 1\nr R1 Ka N extra\n",
            "tfv 1\nr R999999999 Ka N\n",
        ]
        for doc in rejected {
            XCTAssertThrowsError(try Tfv.parseFile(doc), "expected rejection for: \(doc.debugDescription)")
        }

        // Valid NUL and noncharacters U+FFFE / U+FFFF in S<hex>.
        let parsed = try Tfv.parseFile("tfv 1\nr R1 Kv S00efbfbeefbfbf\n")
        XCTAssertEqual(parsed[0].field("v")?.asText, "\u{0000}\u{fffe}\u{ffff}")
    }

    func testValuesEqualAndToValueConversions() throws {
        // Text equality is byte-exact UTF-8, not Swift canonical equivalence.
        XCTAssertFalse(Tfv.valuesEqual(.text("\u{e9}"), .text("e\u{301}")))
        XCTAssertTrue(Tfv.valuesEqual(.text("\u{e9}"), .text("\u{e9}")))

        // Map order insensitivity and bijection check.
        let m1 = TfvValue.map([(.text("a"), .int("1")), (.text("b"), .int("2"))])
        let m2 = TfvValue.map([(.text("b"), .int("2")), (.text("a"), .int("1"))])
        let m3 = TfvValue.map([(.text("a"), .int("1")), (.text("b"), .int("3"))])
        let m4 = TfvValue.map([(.text("a"), .int("1")), (.text("c"), .int("2"))])
        XCTAssertTrue(Tfv.valuesEqual(m1, m2))
        XCTAssertFalse(Tfv.valuesEqual(m1, m3))
        XCTAssertFalse(Tfv.valuesEqual(m1, m4))

        // Duplicate manual map entries do not match a distinct-key map.
        let dupMap = TfvValue.map([(.int("1"), .text("x")), (.int("1"), .text("x"))])
        let distinctMap = TfvValue.map([(.int("1"), .text("x")), (.int("2"), .text("x"))])
        XCTAssertFalse(Tfv.valuesEqual(dupMap, distinctMap))

        // Swift value conversion via toValue.
        let optNil: Int? = nil
        XCTAssertTrue(Tfv.valuesEqual(try Tfv.toValue(optNil), .null))
        XCTAssertTrue(Tfv.valuesEqual(try Tfv.toValue(true), .bool(true)))
        XCTAssertTrue(Tfv.valuesEqual(try Tfv.toValue(Int8(-3)), .int("-3")))
        XCTAssertTrue(Tfv.valuesEqual(try Tfv.toValue(UInt16(42)), .int("42")))
        XCTAssertTrue(Tfv.valuesEqual(try Tfv.toValue(Float(1.5)), .f64(Double(1.5).bitPattern)))
        XCTAssertTrue(Tfv.valuesEqual(try Tfv.toValue([UInt8]([0, 255])), .bytes([0, 255])))
        XCTAssertTrue(Tfv.valuesEqual(try Tfv.toValue(Data([1, 2])), .bytes([1, 2])))
        XCTAssertTrue(Tfv.valuesEqual(try Tfv.toValue([1, 2]), .list([.int("1"), .int("2")])))
        XCTAssertTrue(Tfv.valuesEqual(try Tfv.toValue(["k": 9]), .map([(.text("k"), .int("9"))])))

        struct Unsupported {}
        XCTAssertThrowsError(try Tfv.toValue(Unsupported()))
        XCTAssertThrowsError(try Tfv.toValue([(.f64(0x7ff8_0000_0000_0000), .null), (.f64(0x7ff0_0000_0000_0001), .null)] as [(TfvValue, TfvValue)]))
    }
}

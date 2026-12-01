// ============================================================================
// CsvParserTest.kt — Unit Tests for CsvParser
// ============================================================================
//
// Test strategy mirrors the Java implementation with idiomatic Kotlin style.
// Tests cover: basic CSV, quoted fields, ragged rows, custom delimiter,
// newline variants, edge cases, error cases, and whitespace handling.
// ============================================================================

package com.codingadventures.csvparser

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = CsvParserTest()

    add(suite, "singleRowWithHeader", t::singleRowWithHeader)
    add(suite, "multipleDataRows", t::multipleDataRows)
    add(suite, "headerOnlyReturnsEmptyList", t::headerOnlyReturnsEmptyList)
    add(suite, "emptyInputReturnsEmptyList", t::emptyInputReturnsEmptyList)
    add(suite, "singleColumnCSV", t::singleColumnCSV)

    add(suite, "quotedFieldWithComma", t::quotedFieldWithComma)
    add(suite, "quotedFieldWithNewline", t::quotedFieldWithNewline)
    add(suite, "escapedDoubleQuote", t::escapedDoubleQuote)
    add(suite, "quotedEmptyField", t::quotedEmptyField)
    add(suite, "quotedFieldAtEndOfRow", t::quotedFieldAtEndOfRow)

    add(suite, "shortRowPaddedWithEmptyStrings", t::shortRowPaddedWithEmptyStrings)
    add(suite, "longRowTruncated", t::longRowTruncated)

    add(suite, "tabDelimitedValues", t::tabDelimitedValues)
    add(suite, "pipeDelimitedValues", t::pipeDelimitedValues)
    add(suite, "semicolonDelimitedValues", t::semicolonDelimitedValues)

    add(suite, "windowsCRLFNewlines", t::windowsCRLFNewlines)
    add(suite, "oldMacCRNewlines", t::oldMacCRNewlines)
    add(suite, "noTrailingNewline", t::noTrailingNewline)

    add(suite, "emptyFieldsInMiddleOfRow", t::emptyFieldsInMiddleOfRow)
    add(suite, "emptyFieldAtStartOfRow", t::emptyFieldAtStartOfRow)
    add(suite, "emptyFieldAtEndOfRow", t::emptyFieldAtEndOfRow)
    add(suite, "whitespacePreserved", t::whitespacePreserved)
    add(suite, "multipleBlankLinesIgnored", t::multipleBlankLinesIgnored)
    add(suite, "mapKeysMatchHeaderOrder", t::mapKeysMatchHeaderOrder)

    add(suite, "unclosedQuotedFieldThrows", t::unclosedQuotedFieldThrows)
    add(suite, "unclosedQuoteInMiddleOfFileThrows", t::unclosedQuoteInMiddleOfFileThrows)

    add(suite, "numericValuesReturnedAsStrings", t::numericValuesReturnedAsStrings)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

class CsvParserTest {

    // =========================================================================
    // 1. Basic CSV
    // =========================================================================

    fun singleRowWithHeader() {
        val rows = parseCSV("name,age\nAlice,30\n")
        expect(rows.size).toBe(1)
        expect(rows[0]["name"]).toBe("Alice")
        expect(rows[0]["age"]).toBe("30")
    }

    fun multipleDataRows() {
        val rows = parseCSV("name,age\nAlice,30\nBob,25\nCarol,35\n")
        expect(rows.size).toBe(3)
        expect(rows[0]["name"]).toBe("Alice")
        expect(rows[1]["name"]).toBe("Bob")
        expect(rows[2]["name"]).toBe("Carol")
    }

    fun headerOnlyReturnsEmptyList() {
        expect(parseCSV("name,age\n").isEmpty()).toBeTrue()
    }

    fun emptyInputReturnsEmptyList() {
        expect(parseCSV("").isEmpty()).toBeTrue()
    }

    fun singleColumnCSV() {
        val rows = parseCSV("name\nAlice\nBob\n")
        expect(rows.size).toBe(2)
        expect(rows[0]["name"]).toBe("Alice")
        expect(rows[1]["name"]).toBe("Bob")
    }

    // =========================================================================
    // 2. Quoted Fields
    // =========================================================================

    fun quotedFieldWithComma() {
        val rows = parseCSV("name,address\nAlice,\"123 Main St, Suite 4\"\n")
        expect(rows[0]["address"]).toBe("123 Main St, Suite 4")
    }

    fun quotedFieldWithNewline() {
        val rows = parseCSV("name,bio\nAlice,\"Line1\nLine2\"\n")
        expect(rows[0]["bio"]).toBe("Line1\nLine2")
    }

    fun escapedDoubleQuote() {
        // "say ""hello""" → say "hello"
        val rows = parseCSV("name,greeting\nAlice,\"say \"\"hello\"\"\"\n")
        expect(rows[0]["greeting"]).toBe("say \"hello\"")
    }

    fun quotedEmptyField() {
        val rows = parseCSV("a,b\n\"\",x\n")
        expect(rows[0]["a"]).toBe("")
        expect(rows[0]["b"]).toBe("x")
    }

    fun quotedFieldAtEndOfRow() {
        val rows = parseCSV("a,b\nfoo,\"bar baz\"\n")
        expect(rows[0]["b"]).toBe("bar baz")
    }

    // =========================================================================
    // 3. Ragged Rows
    // =========================================================================

    fun shortRowPaddedWithEmptyStrings() {
        val rows = parseCSV("a,b,c\n1,2\n")
        expect(rows[0]["a"]).toBe("1")
        expect(rows[0]["b"]).toBe("2")
        expect(rows[0]["c"]).toBe("") // padded
    }

    fun longRowTruncated() {
        val rows = parseCSV("a,b\n1,2,3,4\n")
        expect(rows[0]["a"]).toBe("1")
        expect(rows[0]["b"]).toBe("2")
        expect(rows[0].containsKey("c")).toBeFalse()
    }

    // =========================================================================
    // 4. Custom Delimiter
    // =========================================================================

    fun tabDelimitedValues() {
        val rows = parseCSVWithDelimiter("name\tage\nAlice\t30\nBob\t25\n", '\t')
        expect(rows.size).toBe(2)
        expect(rows[0]["name"]).toBe("Alice")
        expect(rows[0]["age"]).toBe("30")
    }

    fun pipeDelimitedValues() {
        val rows = parseCSVWithDelimiter("a|b|c\n1|2|3\n", '|')
        expect(rows[0]["a"]).toBe("1")
        expect(rows[0]["b"]).toBe("2")
        expect(rows[0]["c"]).toBe("3")
    }

    fun semicolonDelimitedValues() {
        val rows = parseCSVWithDelimiter("city;country\nParis;France\nBerlin;Germany\n", ';')
        expect(rows[0]["city"]).toBe("Paris")
        expect(rows[0]["country"]).toBe("France")
    }

    // =========================================================================
    // 5. Newline Variants
    // =========================================================================

    fun windowsCRLFNewlines() {
        val rows = parseCSV("name,age\r\nAlice,30\r\nBob,25\r\n")
        expect(rows.size).toBe(2)
        expect(rows[0]["name"]).toBe("Alice")
        expect(rows[1]["name"]).toBe("Bob")
    }

    fun oldMacCRNewlines() {
        val rows = parseCSV("name,age\rAlice,30\rBob,25\r")
        expect(rows.size).toBe(2)
        expect(rows[0]["name"]).toBe("Alice")
    }

    fun noTrailingNewline() {
        val rows = parseCSV("name,age\nAlice,30\nBob,25")
        expect(rows.size).toBe(2)
        expect(rows[0]["name"]).toBe("Alice")
        expect(rows[1]["name"]).toBe("Bob")
    }

    // =========================================================================
    // 6. Edge Cases
    // =========================================================================

    fun emptyFieldsInMiddleOfRow() {
        val rows = parseCSV("a,b,c\n1,,3\n")
        expect(rows[0]["a"]).toBe("1")
        expect(rows[0]["b"]).toBe("")
        expect(rows[0]["c"]).toBe("3")
    }

    fun emptyFieldAtStartOfRow() {
        val rows = parseCSV("a,b,c\n,2,3\n")
        expect(rows[0]["a"]).toBe("")
        expect(rows[0]["b"]).toBe("2")
    }

    fun emptyFieldAtEndOfRow() {
        val rows = parseCSV("a,b,c\n1,2,\n")
        expect(rows[0]["a"]).toBe("1")
        expect(rows[0]["b"]).toBe("2")
        expect(rows[0]["c"]).toBe("")
    }

    fun whitespacePreserved() {
        val rows = parseCSV("name,value\n Alice , 42 \n")
        expect(rows[0]["name"]).toBe(" Alice ")
        expect(rows[0]["value"]).toBe(" 42 ")
    }

    fun multipleBlankLinesIgnored() {
        val rows = parseCSV("name,age\n\nAlice,30\n\nBob,25\n\n")
        expect(rows.size).toBe(2)
        expect(rows[0]["name"]).toBe("Alice")
        expect(rows[1]["name"]).toBe("Bob")
    }

    fun mapKeysMatchHeaderOrder() {
        // LinkedHashMap should preserve column insertion order
        val rows = parseCSV("c,b,a\n3,2,1\n")
        val keys = rows[0].keys.toList()
        expect(keys).toBe(listOf("c", "b", "a"))
    }

    // =========================================================================
    // 7. Error Case
    // =========================================================================

    fun unclosedQuotedFieldThrows() {
        expectThrown {
            parseCSV("name,age\n\"Alice,30\n")
        }.toThrow<CsvParseException>()
    }

    fun unclosedQuoteInMiddleOfFileThrows() {
        expectThrown {
            parseCSV("a,b\n\"unclosed,1\nok,2\n")
        }.toThrow<CsvParseException>()
    }

    // =========================================================================
    // 8. Numeric Values
    // =========================================================================

    fun numericValuesReturnedAsStrings() {
        val rows = parseCSV("x,y,z\n1,3.14,-7\n")
        expect(rows[0]["x"]).toBe("1")
        expect(rows[0]["y"]).toBe("3.14")
        expect(rows[0]["z"]).toBe("-7")
    }
}

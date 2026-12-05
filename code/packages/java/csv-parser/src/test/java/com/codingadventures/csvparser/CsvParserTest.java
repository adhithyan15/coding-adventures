// ============================================================================
// CsvParserTest.java — Unit Tests for CsvParser
// ============================================================================
//
// Test strategy:
//   1. Basic CSV — single row, multi-row, header only
//   2. Quoted fields — commas, newlines, escaped quotes
//   3. Ragged rows — short rows (padded), long rows (truncated)
//   4. Custom delimiter — TSV and pipe-separated
//   5. Newline variants — \n, \r\n, \r
//   6. Edge cases — empty input, empty fields, header-only, trailing newline
//   7. Error case — unclosed quoted field
//   8. Whitespace handling — spaces preserved (no trimming)
// ============================================================================

package com.codingadventures.csvparser;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Map;

public final class CsvParserTest {

    private CsvParserTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "singleRowWithHeader", CsvParserTest::singleRowWithHeader);
        test(suite, "multipleDataRows", CsvParserTest::multipleDataRows);
        test(suite, "headerOnlyReturnsEmptyList", CsvParserTest::headerOnlyReturnsEmptyList);
        test(suite, "emptyInputReturnsEmptyList", CsvParserTest::emptyInputReturnsEmptyList);
        test(suite, "singleColumnCSV", CsvParserTest::singleColumnCSV);
        test(suite, "quotedFieldWithComma", CsvParserTest::quotedFieldWithComma);
        test(suite, "quotedFieldWithNewline", CsvParserTest::quotedFieldWithNewline);
        test(suite, "escapedDoubleQuote", CsvParserTest::escapedDoubleQuote);
        test(suite, "quotedEmptyField", CsvParserTest::quotedEmptyField);
        test(suite, "quotedFieldAtEndOfRow", CsvParserTest::quotedFieldAtEndOfRow);
        test(suite, "shortRowPaddedWithEmptyStrings", CsvParserTest::shortRowPaddedWithEmptyStrings);
        test(suite, "longRowTruncated", CsvParserTest::longRowTruncated);
        test(suite, "tabDelimitedValues", CsvParserTest::tabDelimitedValues);
        test(suite, "pipeDelimitedValues", CsvParserTest::pipeDelimitedValues);
        test(suite, "semicolonDelimitedValues", CsvParserTest::semicolonDelimitedValues);
        test(suite, "windowsCRLFNewlines", CsvParserTest::windowsCRLFNewlines);
        test(suite, "oldMacCRNewlines", CsvParserTest::oldMacCRNewlines);
        test(suite, "noTrailingNewline", CsvParserTest::noTrailingNewline);
        test(suite, "emptyFieldsInMiddleOfRow", CsvParserTest::emptyFieldsInMiddleOfRow);
        test(suite, "emptyFieldAtStartOfRow", CsvParserTest::emptyFieldAtStartOfRow);
        test(suite, "emptyFieldAtEndOfRow", CsvParserTest::emptyFieldAtEndOfRow);
        test(suite, "whitespacePreserved", CsvParserTest::whitespacePreserved);
        test(suite, "multipleBlankLinesIgnored", CsvParserTest::multipleBlankLinesIgnored);
        test(suite, "mapKeysMatchHeaderOrder", CsvParserTest::mapKeysMatchHeaderOrder);
        test(suite, "unclosedQuotedFieldThrows", CsvParserTest::unclosedQuotedFieldThrows);
        test(suite, "unclosedQuoteInMiddleOfFileThrows", CsvParserTest::unclosedQuoteInMiddleOfFileThrows);
        test(suite, "numericValuesReturnedAsStrings", CsvParserTest::numericValuesReturnedAsStrings);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    // =========================================================================
    // 1. Basic CSV
    // =========================================================================

    static void singleRowWithHeader() throws Exception {
        List<Map<String, String>> rows = CsvParser.parseCSV("name,age\nAlice,30\n");
        expect(rows.size()).toBe(1);
        expect(rows.get(0).get("name")).toBe("Alice");
        expect(rows.get(0).get("age")).toBe("30");
    }

    static void multipleDataRows() throws Exception {
        String csv = "name,age\nAlice,30\nBob,25\nCarol,35\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.size()).toBe(3);
        expect(rows.get(0).get("name")).toBe("Alice");
        expect(rows.get(1).get("name")).toBe("Bob");
        expect(rows.get(2).get("name")).toBe("Carol");
    }

    static void headerOnlyReturnsEmptyList() throws Exception {
        List<Map<String, String>> rows = CsvParser.parseCSV("name,age\n");
        expect(rows.isEmpty()).toBeTrue();
    }

    static void emptyInputReturnsEmptyList() throws Exception {
        expect(CsvParser.parseCSV("").isEmpty()).toBeTrue();
    }

    static void singleColumnCSV() throws Exception {
        List<Map<String, String>> rows = CsvParser.parseCSV("name\nAlice\nBob\n");
        expect(rows.size()).toBe(2);
        expect(rows.get(0).get("name")).toBe("Alice");
        expect(rows.get(1).get("name")).toBe("Bob");
    }

    // =========================================================================
    // 2. Quoted Fields
    // =========================================================================

    static void quotedFieldWithComma() throws Exception {
        // Field value contains a comma — must be quoted
        String csv = "name,address\nAlice,\"123 Main St, Suite 4\"\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("address")).toBe("123 Main St, Suite 4");
    }

    static void quotedFieldWithNewline() throws Exception {
        // Field value contains an embedded newline
        String csv = "name,bio\nAlice,\"Line1\nLine2\"\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("bio")).toBe("Line1\nLine2");
    }

    static void escapedDoubleQuote() throws Exception {
        // "" inside a quoted field is an escaped double-quote
        // "say ""hello""" → say "hello"
        String csv = "name,greeting\nAlice,\"say \"\"hello\"\"\"\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("greeting")).toBe("say \"hello\"");
    }

    static void quotedEmptyField() throws Exception {
        // A quoted field with no content = empty string
        String csv = "a,b\n\"\",x\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("a")).toBe("");
        expect(rows.get(0).get("b")).toBe("x");
    }

    static void quotedFieldAtEndOfRow() throws Exception {
        String csv = "a,b\nfoo,\"bar baz\"\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("b")).toBe("bar baz");
    }

    // =========================================================================
    // 3. Ragged Rows
    // =========================================================================

    static void shortRowPaddedWithEmptyStrings() throws Exception {
        // Row has fewer fields than the header
        String csv = "a,b,c\n1,2\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("a")).toBe("1");
        expect(rows.get(0).get("b")).toBe("2");
        expect(rows.get(0).get("c")).toBe(""); // padded with ""
    }

    static void longRowTruncated() throws Exception {
        // Row has more fields than the header — extras are silently discarded
        String csv = "a,b\n1,2,3,4\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("a")).toBe("1");
        expect(rows.get(0).get("b")).toBe("2");
        expect(rows.get(0).containsKey("c")).toBeFalse(); // extra fields not present
    }

    // =========================================================================
    // 4. Custom Delimiter
    // =========================================================================

    static void tabDelimitedValues() throws Exception {
        String tsv = "name\tage\nAlice\t30\nBob\t25\n";
        List<Map<String, String>> rows = CsvParser.parseCSVWithDelimiter(tsv, '\t');
        expect(rows.size()).toBe(2);
        expect(rows.get(0).get("name")).toBe("Alice");
        expect(rows.get(0).get("age")).toBe("30");
    }

    static void pipeDelimitedValues() throws Exception {
        String csv = "a|b|c\n1|2|3\n";
        List<Map<String, String>> rows = CsvParser.parseCSVWithDelimiter(csv, '|');
        expect(rows.get(0).get("a")).toBe("1");
        expect(rows.get(0).get("b")).toBe("2");
        expect(rows.get(0).get("c")).toBe("3");
    }

    static void semicolonDelimitedValues() throws Exception {
        // Common in European CSV files (comma is the decimal separator there)
        String csv = "city;country\nParis;France\nBerlin;Germany\n";
        List<Map<String, String>> rows = CsvParser.parseCSVWithDelimiter(csv, ';');
        expect(rows.get(0).get("city")).toBe("Paris");
        expect(rows.get(0).get("country")).toBe("France");
    }

    // =========================================================================
    // 5. Newline Variants
    // =========================================================================

    static void windowsCRLFNewlines() throws Exception {
        // Windows-style \r\n line endings
        String csv = "name,age\r\nAlice,30\r\nBob,25\r\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.size()).toBe(2);
        expect(rows.get(0).get("name")).toBe("Alice");
        expect(rows.get(1).get("name")).toBe("Bob");
    }

    static void oldMacCRNewlines() throws Exception {
        // Old Mac-style \r line endings (pre-OS X)
        String csv = "name,age\rAlice,30\rBob,25\r";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.size()).toBe(2);
        expect(rows.get(0).get("name")).toBe("Alice");
    }

    static void noTrailingNewline() throws Exception {
        // Last row has no trailing newline — still parsed correctly
        String csv = "name,age\nAlice,30\nBob,25";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.size()).toBe(2);
        expect(rows.get(0).get("name")).toBe("Alice");
        expect(rows.get(1).get("name")).toBe("Bob");
    }

    // =========================================================================
    // 6. Edge Cases
    // =========================================================================

    static void emptyFieldsInMiddleOfRow() throws Exception {
        // Two consecutive delimiters produce an empty field
        String csv = "a,b,c\n1,,3\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("a")).toBe("1");
        expect(rows.get(0).get("b")).toBe(""); // empty middle field
        expect(rows.get(0).get("c")).toBe("3");
    }

    static void emptyFieldAtStartOfRow() throws Exception {
        String csv = "a,b,c\n,2,3\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("a")).toBe("");
        expect(rows.get(0).get("b")).toBe("2");
    }

    static void emptyFieldAtEndOfRow() throws Exception {
        // Trailing delimiter produces empty last field
        String csv = "a,b,c\n1,2,\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("a")).toBe("1");
        expect(rows.get(0).get("b")).toBe("2");
        expect(rows.get(0).get("c")).toBe("");
    }

    static void whitespacePreserved() throws Exception {
        // The parser does NOT trim whitespace — that's application logic
        String csv = "name,value\n Alice , 42 \n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("name")).toBe(" Alice ");
        expect(rows.get(0).get("value")).toBe(" 42 ");
    }

    static void multipleBlankLinesIgnored() throws Exception {
        // Blank lines between data rows are skipped
        String csv = "name,age\n\nAlice,30\n\nBob,25\n\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.size()).toBe(2);
        expect(rows.get(0).get("name")).toBe("Alice");
        expect(rows.get(1).get("name")).toBe("Bob");
    }

    static void mapKeysMatchHeaderOrder() throws Exception {
        // The returned maps preserve the header column order (LinkedHashMap)
        String csv = "c,b,a\n3,2,1\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        List<String> keys = new java.util.ArrayList<>(rows.get(0).keySet());
        expect(keys).toBe(List.of("c", "b", "a"));
    }

    // =========================================================================
    // 7. Error Case
    // =========================================================================

    static void unclosedQuotedFieldThrows() {
        // A quoted field with no closing '"' is malformed
        String csv = "name,age\n\"Alice,30\n";
        expectThrown(() -> CsvParser.parseCSV(csv)).toThrow(CsvParser.CsvParseException.class);
    }

    static void unclosedQuoteInMiddleOfFileThrows() {
        // Unclosed quote anywhere in the file is an error
        String csv = "a,b\n\"unclosed,1\nok,2\n";
        expectThrown(() -> CsvParser.parseCSV(csv)).toThrow(CsvParser.CsvParseException.class);
    }

    // =========================================================================
    // 8. Numeric Values
    // =========================================================================

    static void numericValuesReturnedAsStrings() throws Exception {
        // All values are strings — the caller does type conversion
        String csv = "x,y,z\n1,3.14,-7\n";
        List<Map<String, String>> rows = CsvParser.parseCSV(csv);
        expect(rows.get(0).get("x")).toBe("1");
        expect(rows.get(0).get("y")).toBe("3.14");
        expect(rows.get(0).get("z")).toBe("-7");
    }
}

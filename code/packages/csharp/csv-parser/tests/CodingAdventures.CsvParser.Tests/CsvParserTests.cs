using System;
using System.Collections.Generic;
using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Parser = CodingAdventures.CsvParser.CsvParser;

namespace CodingAdventures.CsvParser.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="Parser"/>.
/// Exercises RFC 4180 quoting, line endings, ragged rows, custom delimiters,
/// and error handling without external test framework dependencies.
/// </summary>
public static class CsvParserTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();

        suite.Add("csv-parser/parses-simple-tables-and-keeps-values-as-strings", _ =>
        {
            var rows = Parser.ParseCsv("name,age,city\nAlice,30,New York\nBob,25,London\n");

            Expect(rows.Count).ToBe(2);
            AssertRow(rows[0], ("name", "Alice"), ("age", "30"), ("city", "New York"));
            AssertRow(rows[1], ("name", "Bob"), ("age", "25"), ("city", "London"));
            return Verdict.Pass;
        });

        suite.Add("csv-parser/handles-empty-input-header-only-files-and-missing-trailing-newlines", _ =>
        {
            Expect(Parser.ParseCsv(string.Empty)).ToHaveLength(0);
            Expect(Parser.ParseCsv("name,age\n")).ToHaveLength(0);

            var rows = Parser.ParseCsv("name,value\nhello,world");
            Expect(rows).ToHaveLength(1);
            AssertRow(rows[0], ("name", "hello"), ("value", "world"));
            return Verdict.Pass;
        });

        suite.Add("csv-parser/quoted-fields-handle-commas-embedded-newlines-and-escaped-quotes", _ =>
        {
            var commaRows = Parser.ParseCsv("product,description\nWidget,\"A small, round widget\"\n");
            Expect(commaRows).ToHaveLength(1);
            AssertRow(commaRows[0], ("product", "Widget"), ("description", "A small, round widget"));

            var newlineRows = Parser.ParseCsv("note,text\n1,\"Line one\nLine two\"\n");
            Expect(newlineRows).ToHaveLength(1);
            AssertRow(newlineRows[0], ("note", "1"), ("text", "Line one\nLine two"));

            var escapedQuoteRows = Parser.ParseCsv("quote,value\n2,\"She said \"\"hello\"\"\"\n");
            Expect(escapedQuoteRows).ToHaveLength(1);
            AssertRow(escapedQuoteRows[0], ("quote", "2"), ("value", "She said \"hello\""));
            return Verdict.Pass;
        });

        suite.Add("csv-parser/empty-fields-and-blank-lines-become-empty-strings", _ =>
        {
            var rows = Parser.ParseCsv("a,b,c\n,2,\n,,\n");
            Expect(rows.Count).ToBe(2);
            AssertRow(rows[0], ("a", string.Empty), ("b", "2"), ("c", string.Empty));
            AssertRow(rows[1], ("a", string.Empty), ("b", string.Empty), ("c", string.Empty));

            var blankLineRows = Parser.ParseCsv("a\n\n");
            Expect(blankLineRows).ToHaveLength(1);
            AssertRow(blankLineRows[0], ("a", string.Empty));
            return Verdict.Pass;
        });

        suite.Add("csv-parser/ragged-rows-are-padded-and-truncated-to-header-length", _ =>
        {
            var rows = Parser.ParseCsv(
                "a,b,c\n1\n2,two\n3,three,THREE\n4,four,FOUR,extra\n");

            Expect(rows.Count).ToBe(4);
            AssertRow(rows[0], ("a", "1"), ("b", string.Empty), ("c", string.Empty));
            AssertRow(rows[1], ("a", "2"), ("b", "two"), ("c", string.Empty));
            AssertRow(rows[2], ("a", "3"), ("b", "three"), ("c", "THREE"));
            AssertRow(rows[3], ("a", "4"), ("b", "four"), ("c", "FOUR"));
            return Verdict.Pass;
        });

        suite.Add("csv-parser/supports-lf-crlf-and-cr-line-endings", _ =>
        {
            var lf = Parser.ParseCsv("a,b\n1,2\n");
            var crlf = Parser.ParseCsv("a,b\r\n1,2\r\n");
            var cr = Parser.ParseCsv("a,b\r1,2\r");

            AssertRow(lf[0], ("a", "1"), ("b", "2"));
            AssertRow(crlf[0], ("a", "1"), ("b", "2"));
            AssertRow(cr[0], ("a", "1"), ("b", "2"));
            return Verdict.Pass;
        });

        suite.Add("csv-parser/supports-custom-delimiters", _ =>
        {
            var rows = Parser.ParseCsvWithDelimiter("name\tage\nAlice\t30\n", '\t');
            Expect(rows).ToHaveLength(1);
            AssertRow(rows[0], ("name", "Alice"), ("age", "30"));

            var pipeRows = Parser.ParseCsvWithDelimiter("name|age\nBob|25\n", "|");
            Expect(pipeRows).ToHaveLength(1);
            AssertRow(pipeRows[0], ("name", "Bob"), ("age", "25"));
            return Verdict.Pass;
        });

        suite.Add("csv-parser/preserves-whitespace-outside-quotes", _ =>
        {
            var rows = Parser.ParseCsv("a,b\n  spaced  ,\"trim? no\"\n");
            Expect(rows).ToHaveLength(1);
            AssertRow(rows[0], ("a", "  spaced  "), ("b", "trim? no"));
            return Verdict.Pass;
        });

        suite.Add("csv-parser/throws-when-quoted-field-is-not-closed", _ =>
        {
            Expect(() => Parser.ParseCsv("a,b\n1,\"oops")).ToThrow<UnclosedQuoteError>();
            return Verdict.Pass;
        });

        suite.Add("csv-parser/validates-delimiter-inputs", _ =>
        {
            Expect(() => Parser.ParseCsvWithDelimiter("a,b\n", "\"")).ToThrow<ArgumentException>();
            Expect(() => Parser.ParseCsvWithDelimiter("a,b\n", "||")).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        return suite;
    }

    private static void AssertRow(
        IReadOnlyDictionary<string, string> row,
        params (string Key, string Value)[] expected)
    {
        Expect(row.Count).ToBe(expected.Length);

        foreach (var (key, value) in expected)
        {
            Expect(row[key]).ToBe(value);
        }
    }
}

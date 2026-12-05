using System.Text;
using CodingAdventures.DocumentAst;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.DocumentAst.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="CodingAdventures.DocumentAst"/>.
/// Exercises core block/inline nodes and GFM extension shapes without external test framework dependencies.
/// </summary>
public static class DocumentAstTests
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

        suite.Add("document-ast/core-nodes-expose-stable-type-names", _ =>
        {
            var doc = new DocumentNode(
                new IBlockNode[]
                {
                    new HeadingNode(2, new IInlineNode[] { new TextNode("Hello") }),
                    new ParagraphNode(new IInlineNode[] { new TextNode("World") }),
                });

            Expect(doc.Type).ToBe("document");
            Expect(((HeadingNode)doc.Children[0]).Type).ToBe("heading");
            Expect(((ParagraphNode)doc.Children[1]).Type).ToBe("paragraph");
            return Verdict.Pass;
        });

        suite.Add("document-ast/list-nodes-retain-ordered-start-and-task-shape", _ =>
        {
            var list = new ListNode(
                true,
                3,
                false,
                new IListChildNode[]
                {
                    new ListItemNode(new IBlockNode[] { new ParagraphNode(new IInlineNode[] { new TextNode("alpha") }) }),
                    new TaskItemNode(true, new IBlockNode[] { new ParagraphNode(new IInlineNode[] { new TextNode("beta") }) }),
                });

            Expect(list.Ordered).ToBeTrue();
            Expect(list.Start).ToBe(3);
            Expect(list.Tight).ToBeFalse();
            Expect(list.Children[0].Type).ToBe("list_item");
            Expect(list.Children[1].Type).ToBe("task_item");
            return Verdict.Pass;
        });

        suite.Add("document-ast/inline-nodes-model-links-images-and-breaks", _ =>
        {
            var link = new LinkNode("https://example.com", "Example", new IInlineNode[] { new TextNode("Example") });
            var image = new ImageNode("cat.png", null, "Cat");

            Expect(link.Type).ToBe("link");
            Expect(link.Destination).ToBe("https://example.com");
            Expect(image.Type).ToBe("image");
            Expect(image.Alt).ToBe("Cat");
            Expect(new HardBreakNode().Type).ToBe("hard_break");
            Expect(new SoftBreakNode().Type).ToBe("soft_break");
            return Verdict.Pass;
        });

        suite.Add("document-ast/gfm-extensions-model-tables-and-strikethrough", _ =>
        {
            var table = new TableNode(
                new TableAlignment?[] { TableAlignment.Left, null, TableAlignment.Right },
                new[]
                {
                    new TableRowNode(true, new[] { new TableCellNode(new IInlineNode[] { new TextNode("A") }) }),
                    new TableRowNode(false, new[] { new TableCellNode(new IInlineNode[] { new TextNode("B") }) }),
                });

            var strike = new StrikethroughNode(new IInlineNode[] { new TextNode("gone") });

            Expect(table.Type).ToBe("table");
            Expect(table.Align[0]).ToBe(TableAlignment.Left);
            Expect(table.Children[0].IsHeader).ToBeTrue();
            Expect(table.Children[0].Type).ToBe("table_row");
            Expect(table.Children[0].Children[0].Type).ToBe("table_cell");
            Expect(strike.Type).ToBe("strikethrough");
            return Verdict.Pass;
        });

        suite.Add("document-ast/remaining-block-nodes-expose-data-and-stable-type-names", _ =>
        {
            var paragraph = new ParagraphNode(new IInlineNode[] { new TextNode("quoted") });
            var code = new CodeBlockNode("csharp", "return 0;");
            var quote = new BlockquoteNode(new IBlockNode[] { paragraph });
            var list = new ListNode(false, null, true, Array.Empty<IListChildNode>());
            var thematicBreak = new ThematicBreakNode();
            var raw = new RawBlockNode("html", "<aside></aside>");

            Expect(code.Type).ToBe("code_block");
            Expect(code.Language).ToBe("csharp");
            Expect(code.Value).ToBe("return 0;");
            Expect(quote.Type).ToBe("blockquote");
            Expect(ReferenceEquals(paragraph, quote.Children[0])).ToBeTrue();
            Expect(list.Type).ToBe("list");
            Expect(list.Children).ToHaveLength(0);
            Expect(thematicBreak.Type).ToBe("thematic_break");
            Expect(raw.Type).ToBe("raw_block");
            Expect(raw.Format).ToBe("html");
            Expect(raw.Value).ToBe("<aside></aside>");
            return Verdict.Pass;
        });

        suite.Add("document-ast/remaining-inline-nodes-expose-data-and-stable-type-names", _ =>
        {
            var text = new TextNode("text");
            var emphasis = new EmphasisNode(new IInlineNode[] { text });
            var strong = new StrongNode(new IInlineNode[] { text });
            var code = new CodeSpanNode("value");
            var autolink = new AutolinkNode("mailto:reader@example.com", true);
            var raw = new RawInlineNode("html", "<mark>text</mark>");

            Expect(text.Type).ToBe("text");
            Expect(emphasis.Type).ToBe("emphasis");
            Expect(ReferenceEquals(text, emphasis.Children[0])).ToBeTrue();
            Expect(strong.Type).ToBe("strong");
            Expect(ReferenceEquals(text, strong.Children[0])).ToBeTrue();
            Expect(code.Type).ToBe("code_span");
            Expect(code.Value).ToBe("value");
            Expect(autolink.Type).ToBe("autolink");
            Expect(autolink.IsEmail).ToBeTrue();
            Expect(autolink.Destination).ToBe("mailto:reader@example.com");
            Expect(raw.Type).ToBe("raw_inline");
            Expect(raw.Format).ToBe("html");
            Expect(raw.Value).ToBe("<mark>text</mark>");
            return Verdict.Pass;
        });

        return suite;
    }
}

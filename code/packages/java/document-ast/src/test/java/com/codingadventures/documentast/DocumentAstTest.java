package com.codingadventures.documentast;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class DocumentAstTest {

    private DocumentAstTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "NodeTypeTests/documentNodeType", NodeTypeTests::documentNodeType);
        test(suite, "NodeTypeTests/headingNodeType", NodeTypeTests::headingNodeType);
        test(suite, "NodeTypeTests/paragraphNodeType", NodeTypeTests::paragraphNodeType);
        test(suite, "NodeTypeTests/codeBlockNodeType", NodeTypeTests::codeBlockNodeType);
        test(suite, "NodeTypeTests/blockquoteNodeType", NodeTypeTests::blockquoteNodeType);
        test(suite, "NodeTypeTests/listNodeType", NodeTypeTests::listNodeType);
        test(suite, "NodeTypeTests/listItemNodeType", NodeTypeTests::listItemNodeType);
        test(suite, "NodeTypeTests/taskItemNodeType", NodeTypeTests::taskItemNodeType);
        test(suite, "NodeTypeTests/thematicBreakNodeType", NodeTypeTests::thematicBreakNodeType);
        test(suite, "NodeTypeTests/rawBlockNodeType", NodeTypeTests::rawBlockNodeType);
        test(suite, "NodeTypeTests/tableNodeType", NodeTypeTests::tableNodeType);
        test(suite, "NodeTypeTests/tableRowNodeType", NodeTypeTests::tableRowNodeType);
        test(suite, "NodeTypeTests/tableCellNodeType", NodeTypeTests::tableCellNodeType);
        test(suite, "NodeTypeTests/textNodeType", NodeTypeTests::textNodeType);
        test(suite, "NodeTypeTests/emphasisNodeType", NodeTypeTests::emphasisNodeType);
        test(suite, "NodeTypeTests/strongNodeType", NodeTypeTests::strongNodeType);
        test(suite, "NodeTypeTests/strikethroughNodeType", NodeTypeTests::strikethroughNodeType);
        test(suite, "NodeTypeTests/codeSpanNodeType", NodeTypeTests::codeSpanNodeType);
        test(suite, "NodeTypeTests/linkNodeType", NodeTypeTests::linkNodeType);
        test(suite, "NodeTypeTests/imageNodeType", NodeTypeTests::imageNodeType);
        test(suite, "NodeTypeTests/autolinkNodeType", NodeTypeTests::autolinkNodeType);
        test(suite, "NodeTypeTests/autolinkEmail", NodeTypeTests::autolinkEmail);
        test(suite, "NodeTypeTests/rawInlineNodeType", NodeTypeTests::rawInlineNodeType);
        test(suite, "NodeTypeTests/hardBreakNodeType", NodeTypeTests::hardBreakNodeType);
        test(suite, "NodeTypeTests/softBreakNodeType", NodeTypeTests::softBreakNodeType);

        test(suite, "DocumentStructureTests/simpleDocument", DocumentStructureTests::simpleDocument);
        test(suite, "DocumentStructureTests/nestedBlockquote", DocumentStructureTests::nestedBlockquote);
        test(suite, "DocumentStructureTests/orderedList", DocumentStructureTests::orderedList);
        test(suite, "DocumentStructureTests/tightUnorderedList", DocumentStructureTests::tightUnorderedList);
        test(suite, "DocumentStructureTests/richInlineContent", DocumentStructureTests::richInlineContent);
        test(suite, "DocumentStructureTests/tableStructure", DocumentStructureTests::tableStructure);
        test(suite, "DocumentStructureTests/patternMatchingOnNodes", DocumentStructureTests::patternMatchingOnNodes);
        test(suite, "DocumentStructureTests/patternMatchingOnBlockNode", DocumentStructureTests::patternMatchingOnBlockNode);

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

    static final class NodeTypeTests {
        private NodeTypeTests() {}

        static void documentNodeType() {
            var node = new BlockNode.DocumentNode(List.of());
            expect(node.nodeType()).toBe("document");
        }

        static void headingNodeType() {
            var node = new BlockNode.HeadingNode(1, List.of(new InlineNode.TextNode("Title")));
            expect(node.nodeType()).toBe("heading");
            expect(node.level()).toBe(1);
        }

        static void paragraphNodeType() {
            var node = new BlockNode.ParagraphNode(List.of(new InlineNode.TextNode("Hello")));
            expect(node.nodeType()).toBe("paragraph");
        }

        static void codeBlockNodeType() {
            var node = new BlockNode.CodeBlockNode("java", "int x = 1;\n");
            expect(node.nodeType()).toBe("code_block");
            expect(node.language()).toBe("java");
        }

        static void blockquoteNodeType() {
            var node = new BlockNode.BlockquoteNode(List.of());
            expect(node.nodeType()).toBe("blockquote");
        }

        static void listNodeType() {
            var node = new BlockNode.ListNode(true, 1, false, List.of());
            expect(node.nodeType()).toBe("list");
            expect(node.ordered()).toBeTrue();
        }

        static void listItemNodeType() {
            var node = new BlockNode.ListItemNode(List.of());
            expect(node.nodeType()).toBe("list_item");
        }

        static void taskItemNodeType() {
            var node = new BlockNode.TaskItemNode(true, List.of());
            expect(node.nodeType()).toBe("task_item");
            expect(node.checked()).toBeTrue();
        }

        static void thematicBreakNodeType() {
            var node = new BlockNode.ThematicBreakNode();
            expect(node.nodeType()).toBe("thematic_break");
        }

        static void rawBlockNodeType() {
            var node = new BlockNode.RawBlockNode("html", "<div>raw</div>");
            expect(node.nodeType()).toBe("raw_block");
            expect(node.format()).toBe("html");
        }

        static void tableNodeType() {
            var node = new BlockNode.TableNode(List.of(), List.of());
            expect(node.nodeType()).toBe("table");
        }

        static void tableRowNodeType() {
            var node = new BlockNode.TableRowNode(true, List.of());
            expect(node.nodeType()).toBe("table_row");
            expect(node.isHeader()).toBeTrue();
        }

        static void tableCellNodeType() {
            var node = new BlockNode.TableCellNode(List.of());
            expect(node.nodeType()).toBe("table_cell");
        }

        static void textNodeType() {
            var node = new InlineNode.TextNode("hello");
            expect(node.nodeType()).toBe("text");
            expect(node.value()).toBe("hello");
        }

        static void emphasisNodeType() {
            var node = new InlineNode.EmphasisNode(List.of(new InlineNode.TextNode("em")));
            expect(node.nodeType()).toBe("emphasis");
        }

        static void strongNodeType() {
            var node = new InlineNode.StrongNode(List.of(new InlineNode.TextNode("bold")));
            expect(node.nodeType()).toBe("strong");
        }

        static void strikethroughNodeType() {
            var node = new InlineNode.StrikethroughNode(List.of(new InlineNode.TextNode("del")));
            expect(node.nodeType()).toBe("strikethrough");
        }

        static void codeSpanNodeType() {
            var node = new InlineNode.CodeSpanNode("x = 1");
            expect(node.nodeType()).toBe("code_span");
        }

        static void linkNodeType() {
            var node = new InlineNode.LinkNode("https://example.com", "Example",
                    List.of(new InlineNode.TextNode("click")));
            expect(node.nodeType()).toBe("link");
            expect(node.destination()).toBe("https://example.com");
        }

        static void imageNodeType() {
            var node = new InlineNode.ImageNode("cat.png", null, "a cat");
            expect(node.nodeType()).toBe("image");
            expect(node.alt()).toBe("a cat");
        }

        static void autolinkNodeType() {
            var node = new InlineNode.AutolinkNode("https://example.com", false);
            expect(node.nodeType()).toBe("autolink");
            expect(node.isEmail()).toBeFalse();
        }

        static void autolinkEmail() {
            var node = new InlineNode.AutolinkNode("user@example.com", true);
            expect(node.isEmail()).toBeTrue();
        }

        static void rawInlineNodeType() {
            var node = new InlineNode.RawInlineNode("html", "<em>raw</em>");
            expect(node.nodeType()).toBe("raw_inline");
        }

        static void hardBreakNodeType() {
            var node = new InlineNode.HardBreakNode();
            expect(node.nodeType()).toBe("hard_break");
        }

        static void softBreakNodeType() {
            var node = new InlineNode.SoftBreakNode();
            expect(node.nodeType()).toBe("soft_break");
        }
    }

    static final class DocumentStructureTests {
        private DocumentStructureTests() {}

        static void simpleDocument() {
            var doc = new BlockNode.DocumentNode(List.of(
                    new BlockNode.HeadingNode(1, List.of(new InlineNode.TextNode("Hello"))),
                    new BlockNode.ParagraphNode(List.of(new InlineNode.TextNode("World")))
            ));
            expect(doc.children().size()).toBe(2);
            expect(doc.children().get(0)).toBeInstanceOf(BlockNode.HeadingNode.class);
            expect(doc.children().get(1)).toBeInstanceOf(BlockNode.ParagraphNode.class);
        }

        static void nestedBlockquote() {
            var quote = new BlockNode.BlockquoteNode(List.of(
                    new BlockNode.ParagraphNode(List.of(new InlineNode.TextNode("quoted"))),
                    new BlockNode.BlockquoteNode(List.of(
                            new BlockNode.ParagraphNode(List.of(new InlineNode.TextNode("nested")))
                    ))
            ));
            expect(quote.children().size()).toBe(2);
        }

        static void orderedList() {
            var list = new BlockNode.ListNode(true, 3, false, List.of(
                    new BlockNode.ListItemNode(List.of(
                            new BlockNode.ParagraphNode(List.of(new InlineNode.TextNode("item 3")))
                    )),
                    new BlockNode.ListItemNode(List.of(
                            new BlockNode.ParagraphNode(List.of(new InlineNode.TextNode("item 4")))
                    ))
            ));
            expect(list.ordered()).toBeTrue();
            expect(list.start()).toBe(3);
        }

        static void tightUnorderedList() {
            var list = new BlockNode.ListNode(false, 0, true, List.of(
                    new BlockNode.ListItemNode(List.of(
                            new BlockNode.ParagraphNode(List.of(new InlineNode.TextNode("a")))
                    ))
            ));
            expect(list.ordered()).toBeFalse();
            expect(list.tight()).toBeTrue();
        }

        static void richInlineContent() {
            var para = new BlockNode.ParagraphNode(List.of(
                    new InlineNode.TextNode("Hello "),
                    new InlineNode.StrongNode(List.of(
                            new InlineNode.TextNode("bold "),
                            new InlineNode.EmphasisNode(List.of(new InlineNode.TextNode("and italic")))
                    )),
                    new InlineNode.TextNode(".")
            ));
            expect(para.children().size()).toBe(3);
        }

        static void tableStructure() {
            var table = new BlockNode.TableNode(
                    List.of(TableAlignment.LEFT, TableAlignment.RIGHT),
                    List.of(
                            new BlockNode.TableRowNode(true, List.of(
                                    new BlockNode.TableCellNode(List.of(new InlineNode.TextNode("Name"))),
                                    new BlockNode.TableCellNode(List.of(new InlineNode.TextNode("Score")))
                            )),
                            new BlockNode.TableRowNode(false, List.of(
                                    new BlockNode.TableCellNode(List.of(new InlineNode.TextNode("Alice"))),
                                    new BlockNode.TableCellNode(List.of(new InlineNode.TextNode("100")))
                            ))
                    )
            );
            expect(table.align().size()).toBe(2);
            expect(table.rows().size()).toBe(2);
            expect(table.rows().get(0).isHeader()).toBeTrue();
            expect(table.rows().get(1).isHeader()).toBeFalse();
        }

        static void patternMatchingOnNodes() {
            Node node = new InlineNode.TextNode("hello");
            String result = switch (node) {
                case BlockNode b -> "block: " + b.nodeType();
                case InlineNode.TextNode t -> "text: " + t.value();
                case InlineNode i -> "inline: " + i.nodeType();
            };
            expect(result).toBe("text: hello");
        }

        static void patternMatchingOnBlockNode() {
            BlockNode node = new BlockNode.HeadingNode(2, List.of(new InlineNode.TextNode("Title")));
            String result = switch (node) {
                case BlockNode.HeadingNode h -> "h" + h.level();
                default -> "other";
            };
            expect(result).toBe("h2");
        }
    }
}

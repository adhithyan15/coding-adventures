package com.codingadventures.documentast

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = DocumentAstTest()

    add(suite, "documentNodeType", t::documentNodeType)
    add(suite, "headingNodeType", t::headingNodeType)
    add(suite, "paragraphNodeType", t::paragraphNodeType)
    add(suite, "codeBlockNodeType", t::codeBlockNodeType)
    add(suite, "blockquoteNodeType", t::blockquoteNodeType)
    add(suite, "listNodeType", t::listNodeType)
    add(suite, "listItemNodeType", t::listItemNodeType)
    add(suite, "taskItemNodeType", t::taskItemNodeType)
    add(suite, "thematicBreakNodeType", t::thematicBreakNodeType)
    add(suite, "rawBlockNodeType", t::rawBlockNodeType)
    add(suite, "tableNodeType", t::tableNodeType)
    add(suite, "tableRowNodeType", t::tableRowNodeType)
    add(suite, "tableCellNodeType", t::tableCellNodeType)
    add(suite, "textNodeType", t::textNodeType)
    add(suite, "emphasisNodeType", t::emphasisNodeType)
    add(suite, "strongNodeType", t::strongNodeType)
    add(suite, "strikethroughNodeType", t::strikethroughNodeType)
    add(suite, "codeSpanNodeType", t::codeSpanNodeType)
    add(suite, "linkNodeType", t::linkNodeType)
    add(suite, "imageNodeType", t::imageNodeType)
    add(suite, "autolinkNodeType", t::autolinkNodeType)
    add(suite, "rawInlineNodeType", t::rawInlineNodeType)
    add(suite, "hardBreakNodeType", t::hardBreakNodeType)
    add(suite, "softBreakNodeType", t::softBreakNodeType)

    add(suite, "simpleDocument", t::simpleDocument)
    add(suite, "nestedBlockquote", t::nestedBlockquote)
    add(suite, "orderedList", t::orderedList)
    add(suite, "richInline", t::richInline)
    add(suite, "tableStructure", t::tableStructure)
    add(suite, "whenExhaustive", t::whenExhaustive)
    add(suite, "taskItemChecked", t::taskItemChecked)
    add(suite, "autolinkEmail", t::autolinkEmail)
    add(suite, "headingLevel", t::headingLevel)
    add(suite, "codeBlockLanguage", t::codeBlockLanguage)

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

class DocumentAstTest {

    // === Node types ===

    fun documentNodeType() = expect(DocumentNode(emptyList()).nodeType).toBe("document")
    fun headingNodeType() = expect(HeadingNode(1, listOf(TextNode("T"))).nodeType).toBe("heading")
    fun paragraphNodeType() = expect(ParagraphNode(listOf(TextNode("T"))).nodeType).toBe("paragraph")
    fun codeBlockNodeType() = expect(CodeBlockNode("java", "x").nodeType).toBe("code_block")
    fun blockquoteNodeType() = expect(BlockquoteNode(emptyList()).nodeType).toBe("blockquote")
    fun listNodeType() = expect(ListNode(true, 1, false, emptyList()).nodeType).toBe("list")
    fun listItemNodeType() = expect(ListItemNode(emptyList()).nodeType).toBe("list_item")
    fun taskItemNodeType() = expect(TaskItemNode(true, emptyList()).nodeType).toBe("task_item")
    fun thematicBreakNodeType() = expect(ThematicBreakNode.nodeType).toBe("thematic_break")
    fun rawBlockNodeType() = expect(RawBlockNode("html", "<div>").nodeType).toBe("raw_block")
    fun tableNodeType() = expect(TableNode(emptyList(), emptyList()).nodeType).toBe("table")
    fun tableRowNodeType() = expect(TableRowNode(true, emptyList()).nodeType).toBe("table_row")
    fun tableCellNodeType() = expect(TableCellNode(emptyList()).nodeType).toBe("table_cell")
    fun textNodeType() = expect(TextNode("hello").nodeType).toBe("text")
    fun emphasisNodeType() = expect(EmphasisNode(listOf(TextNode("em"))).nodeType).toBe("emphasis")
    fun strongNodeType() = expect(StrongNode(listOf(TextNode("b"))).nodeType).toBe("strong")
    fun strikethroughNodeType() = expect(StrikethroughNode(listOf(TextNode("d"))).nodeType).toBe("strikethrough")
    fun codeSpanNodeType() = expect(CodeSpanNode("x").nodeType).toBe("code_span")
    fun linkNodeType() = expect(LinkNode("url", null, listOf(TextNode("t"))).nodeType).toBe("link")
    fun imageNodeType() = expect(ImageNode("cat.png", null, "cat").nodeType).toBe("image")
    fun autolinkNodeType() = expect(AutolinkNode("url", false).nodeType).toBe("autolink")
    fun rawInlineNodeType() = expect(RawInlineNode("html", "<em>").nodeType).toBe("raw_inline")
    fun hardBreakNodeType() = expect(HardBreakNode.nodeType).toBe("hard_break")
    fun softBreakNodeType() = expect(SoftBreakNode.nodeType).toBe("soft_break")

    // === Structure ===

    fun simpleDocument() {
        val doc = DocumentNode(listOf(
            HeadingNode(1, listOf(TextNode("Hello"))),
            ParagraphNode(listOf(TextNode("World")))
        ))
        expect(doc.children.size).toBe(2)
        expect(doc.children[0]).toBeInstanceOf<HeadingNode>()
        expect(doc.children[1]).toBeInstanceOf<ParagraphNode>()
    }

    fun nestedBlockquote() {
        val q = BlockquoteNode(listOf(
            ParagraphNode(listOf(TextNode("outer"))),
            BlockquoteNode(listOf(ParagraphNode(listOf(TextNode("inner")))))
        ))
        expect(q.children.size).toBe(2)
    }

    fun orderedList() {
        val list = ListNode(true, 3, false, listOf(
            ListItemNode(listOf(ParagraphNode(listOf(TextNode("item 3")))))
        ))
        expect(list.ordered).toBeTrue()
        expect(list.start).toBe(3)
    }

    fun richInline() {
        val p = ParagraphNode(listOf(
            TextNode("Hello "),
            StrongNode(listOf(TextNode("bold"), EmphasisNode(listOf(TextNode(" and italic"))))),
            TextNode(".")
        ))
        expect(p.children.size).toBe(3)
    }

    fun tableStructure() {
        val table = TableNode(
            listOf(TableAlignment.LEFT, TableAlignment.RIGHT),
            listOf(
                TableRowNode(true, listOf(
                    TableCellNode(listOf(TextNode("Name"))),
                    TableCellNode(listOf(TextNode("Score")))
                )),
                TableRowNode(false, listOf(
                    TableCellNode(listOf(TextNode("Alice"))),
                    TableCellNode(listOf(TextNode("100")))
                ))
            )
        )
        expect(table.align.size).toBe(2)
        expect(table.rows.size).toBe(2)
        expect(table.rows[0].isHeader).toBeTrue()
    }

    fun whenExhaustive() {
        val node: InlineNode = TextNode("hello")
        val result = when (node) {
            is TextNode -> "text: ${node.value}"
            is EmphasisNode -> "em"
            is StrongNode -> "strong"
            is StrikethroughNode -> "strike"
            is CodeSpanNode -> "code"
            is LinkNode -> "link"
            is ImageNode -> "img"
            is AutolinkNode -> "autolink"
            is RawInlineNode -> "raw"
            HardBreakNode -> "hard"
            SoftBreakNode -> "soft"
        }
        expect(result).toBe("text: hello")
    }

    fun taskItemChecked() {
        expect(TaskItemNode(true, emptyList()).checked).toBeTrue()
        expect(TaskItemNode(false, emptyList()).checked).toBeFalse()
    }

    fun autolinkEmail() {
        expect(AutolinkNode("user@example.com", true).isEmail).toBeTrue()
        expect(AutolinkNode("https://example.com", false).isEmail).toBeFalse()
    }

    fun headingLevel() {
        expect(HeadingNode(2, listOf(TextNode("H2"))).level).toBe(2)
    }

    fun codeBlockLanguage() {
        expect(CodeBlockNode("kotlin", "val x = 1\n").language).toBe("kotlin")
    }
}

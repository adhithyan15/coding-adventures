-- Tests for coding_adventures.document_ast
-- ==========================================
--
-- Tests that all node constructors create tables with the correct structure,
-- and that type predicates work correctly.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local ast = require("coding_adventures.document_ast")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

local function test(id, fn)
  suite:add(id, function()
    fn()
    return Verdict.pass()
  end)
end

-- ─── Block node constructors ──────────────────────────────────────────────────

test("document/empty-children-default", function()
  local node = ast.document()
  expect(node.type).to_be("document")
  expect(node.children).to_equal({})
end)

test("document/provided-children", function()
  local children = { ast.paragraph({ ast.text("hello") }) }
  local node = ast.document(children)
  expect(node.type).to_be("document")
  expect(#node.children).to_be(1)
  expect(node.children[1].type).to_be("paragraph")
end)

test("heading/level-and-children", function()
  local node = ast.heading(2, { ast.text("Title") })
  expect(node.type).to_be("heading")
  expect(node.level).to_be(2)
  expect(#node.children).to_be(1)
  expect(node.children[1].type).to_be("text")
  expect(node.children[1].value).to_be("Title")
end)

test("heading/levels-1-to-6", function()
  for level = 1, 6 do
    local node = ast.heading(level, {})
    expect(node.level).to_be(level)
  end
end)

test("paragraph/with-children", function()
  local node = ast.paragraph({ ast.text("Hello") })
  expect(node.type).to_be("paragraph")
  expect(#node.children).to_be(1)
end)

test("paragraph/empty-children-default", function()
  local node = ast.paragraph()
  expect(node.type).to_be("paragraph")
  expect(node.children).to_equal({})
end)

test("code-block/language-and-value", function()
  local node = ast.code_block("lua", "local x = 1\n")
  expect(node.type).to_be("code_block")
  expect(node.language).to_be("lua")
  expect(node.value).to_be("local x = 1\n")
end)

test("code-block/nil-language", function()
  local node = ast.code_block(nil, "code\n")
  expect(node.type).to_be("code_block")
  expect(node.language).to_be_nil()
end)

test("blockquote/with-children", function()
  local node = ast.blockquote({ ast.paragraph({}) })
  expect(node.type).to_be("blockquote")
  expect(#node.children).to_be(1)
end)

test("list/unordered", function()
  local item = ast.list_item({ ast.paragraph({ ast.text("item") }) })
  local node = ast.list(false, nil, true, { item })
  expect(node.type).to_be("list")
  expect(node.ordered).to_be(false)
  expect(node.start).to_be_nil()
  expect(node.tight).to_be(true)
  expect(#node.children).to_be(1)
end)

test("list/ordered-with-start", function()
  local node = ast.list(true, 3, false, {})
  expect(node.type).to_be("list")
  expect(node.ordered).to_be(true)
  expect(node.start).to_be(3)
  expect(node.tight).to_be(false)
end)

test("list-item/with-children", function()
  local node = ast.list_item({ ast.paragraph({}) })
  expect(node.type).to_be("list_item")
  expect(#node.children).to_be(1)
end)

test("task-item/with-children", function()
  local node = ast.task_item(true, { ast.paragraph({}) })
  expect(node.type).to_be("task_item")
  expect(node.checked).to_be(true)
  expect(#node.children).to_be(1)
end)

test("thematic-break/leaf", function()
  local node = ast.thematic_break()
  expect(node.type).to_be("thematic_break")
end)

test("raw-block/format-and-value", function()
  local node = ast.raw_block("html", "<div>test</div>\n")
  expect(node.type).to_be("raw_block")
  expect(node.format).to_be("html")
  expect(node.value).to_be("<div>test</div>\n")
end)

test("table/row-and-cell", function()
  local cell = ast.table_cell({ ast.text("A") })
  local row = ast.table_row(true, { cell })
  local node = ast.table({ "left" }, { row })
  expect(node.type).to_be("table")
  expect(node.children[1].type).to_be("table_row")
  expect(node.children[1].children[1].type).to_be("table_cell")
end)

-- ─── Inline node constructors ─────────────────────────────────────────────────

test("text/value", function()
  local node = ast.text("Hello, world!")
  expect(node.type).to_be("text")
  expect(node.value).to_be("Hello, world!")
end)

test("text/empty-default", function()
  local node = ast.text()
  expect(node.value).to_be("")
end)

test("emphasis/with-children", function()
  local node = ast.emphasis({ ast.text("hi") })
  expect(node.type).to_be("emphasis")
  expect(#node.children).to_be(1)
end)

test("strong/with-children", function()
  local node = ast.strong({ ast.text("bold") })
  expect(node.type).to_be("strong")
  expect(#node.children).to_be(1)
end)

test("strikethrough/with-children", function()
  local node = ast.strikethrough({ ast.text("gone") })
  expect(node.type).to_be("strikethrough")
  expect(#node.children).to_be(1)
end)

test("code-span/value", function()
  local node = ast.code_span("const x = 1")
  expect(node.type).to_be("code_span")
  expect(node.value).to_be("const x = 1")
end)

test("link/with-title", function()
  local node = ast.link("https://example.com", "Example", { ast.text("click") })
  expect(node.type).to_be("link")
  expect(node.destination).to_be("https://example.com")
  expect(node.title).to_be("Example")
  expect(#node.children).to_be(1)
end)

test("link/nil-title", function()
  local node = ast.link("https://example.com", nil, {})
  expect(node.title).to_be_nil()
end)

test("image/fields", function()
  local node = ast.image("cat.png", nil, "a cat")
  expect(node.type).to_be("image")
  expect(node.destination).to_be("cat.png")
  expect(node.title).to_be_nil()
  expect(node.alt).to_be("a cat")
end)

test("autolink/url", function()
  local node = ast.autolink("https://example.com", false)
  expect(node.type).to_be("autolink")
  expect(node.destination).to_be("https://example.com")
  expect(node.is_email).to_be(false)
end)

test("autolink/email", function()
  local node = ast.autolink("user@example.com", true)
  expect(node.type).to_be("autolink")
  expect(node.is_email).to_be(true)
end)

test("raw-inline/format-and-value", function()
  local node = ast.raw_inline("html", "<em>hi</em>")
  expect(node.type).to_be("raw_inline")
  expect(node.format).to_be("html")
  expect(node.value).to_be("<em>hi</em>")
end)

test("hard-break/type", function()
  local node = ast.hard_break()
  expect(node.type).to_be("hard_break")
end)

test("soft-break/type", function()
  local node = ast.soft_break()
  expect(node.type).to_be("soft_break")
end)

-- ─── Type predicates ──────────────────────────────────────────────────────────

test("is-block/true-for-block-nodes", function()
  expect(ast.is_block(ast.document())).to_be(true)
  expect(ast.is_block(ast.heading(1, {}))).to_be(true)
  expect(ast.is_block(ast.paragraph())).to_be(true)
  expect(ast.is_block(ast.code_block(nil, ""))).to_be(true)
  expect(ast.is_block(ast.blockquote())).to_be(true)
  expect(ast.is_block(ast.list(false, nil, true, {}))).to_be(true)
  expect(ast.is_block(ast.list_item())).to_be(true)
  expect(ast.is_block(ast.task_item(false, {}))).to_be(true)
  expect(ast.is_block(ast.thematic_break())).to_be(true)
  expect(ast.is_block(ast.raw_block("html", ""))).to_be(true)
  expect(ast.is_block(ast.table({}, {}))).to_be(true)
  expect(ast.is_block(ast.table_row(false, {}))).to_be(true)
  expect(ast.is_block(ast.table_cell({}))).to_be(true)
end)

test("is-block/false-for-inline-nodes", function()
  expect(ast.is_block(ast.text("hi"))).to_be(false)
  expect(ast.is_block(ast.emphasis({}))).to_be(false)
  expect(ast.is_block(ast.hard_break())).to_be(false)
end)

test("is-block/false-for-nil", function()
  expect(ast.is_block(nil)).to_be(false)
end)

test("is-inline/true-for-inline-nodes", function()
  expect(ast.is_inline(ast.text("hi"))).to_be(true)
  expect(ast.is_inline(ast.emphasis({}))).to_be(true)
  expect(ast.is_inline(ast.strong({}))).to_be(true)
  expect(ast.is_inline(ast.strikethrough({}))).to_be(true)
  expect(ast.is_inline(ast.code_span("x"))).to_be(true)
  expect(ast.is_inline(ast.link("", nil, {}))).to_be(true)
  expect(ast.is_inline(ast.image("", nil, ""))).to_be(true)
  expect(ast.is_inline(ast.autolink("", false))).to_be(true)
  expect(ast.is_inline(ast.raw_inline("html", ""))).to_be(true)
  expect(ast.is_inline(ast.hard_break())).to_be(true)
  expect(ast.is_inline(ast.soft_break())).to_be(true)
end)

test("is-inline/false-for-block-nodes", function()
  expect(ast.is_inline(ast.paragraph())).to_be(false)
  expect(ast.is_inline(ast.heading(1, {}))).to_be(false)
end)

test("is-inline/false-for-nil", function()
  expect(ast.is_inline(nil)).to_be(false)
end)

os.exit(Harness.run_main(suite), true)

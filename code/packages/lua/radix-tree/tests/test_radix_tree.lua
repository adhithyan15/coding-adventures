package.path = table.concat({
    "../src/?.lua",
    "../src/?/init.lua",
    "../../test_bootstrap/src/?.lua",
    "../../test_bootstrap/src/?/init.lua",
    package.path,
}, ";")

local module = require("coding_adventures.radix_tree")
local RadixTree = module.RadixTree
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Expect = tb.Expect
local Verdict = tb.Verdict
local expect = Expect.expect

local function make_tree(...)
    local tree = RadixTree.new()
    for index, key in ipairs({ ... }) do
        tree:insert(key, index)
    end
    return tree
end

local suite = Harness.Suite.new()

local function add_test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if ok then
            return Verdict.pass()
        end
        if type(err) == "table" and getmetatable(err) == Expect.AssertionError then
            return Verdict.fail("not-deep-equal", tostring(err))
        end
        error(err, 0)
    end)
end

add_test("RadixTree/represents_an_empty_tree", function()
    local tree = RadixTree.new()
    expect(tree:size()).to_be(0)
    expect(#tree).to_be(0)
    expect(tree:is_empty()).to_be(true)
    expect(tree:node_count()).to_be(1)
    expect(tree:search("anything")).to_be_nil()
    expect(tree:starts_with("")).to_be(false)
    expect(tree:is_valid()).to_be(true)
end)

add_test("RadixTree/covers_compressed_edge_insertions_and_updates", function()
    local tree = RadixTree.new()
    tree:insert("application", 1)
    tree:insert("apple", 2)
    tree:insert("app", 3)
    tree:insert("apt", 4)

    expect(tree:search("application")).to_be(1)
    expect(tree:search("apple")).to_be(2)
    expect(tree:search("app")).to_be(3)
    expect(tree:search("apt")).to_be(4)
    expect(tree:search("appl")).to_be_nil()

    tree:insert("app", 99)
    tree:insert("disabled", false)
    expect(tree:search("app")).to_be(99)
    expect(tree:search("disabled")).to_be(false)
    expect(tree:contains_key("disabled")).to_be(true)
    expect(tree:length()).to_be(5)
    expect(tree:is_valid()).to_be(true)
end)

add_test("RadixTree/answers_mid_edge_prefix_queries_in_sorted_order", function()
    local tree = make_tree("search", "searcher", "searching", "banana")
    expect(tree:starts_with("sear")).to_be(true)
    expect(tree:starts_with("seek")).to_be(false)
    expect(tree:words_with_prefix("sear")).to_equal({ "search", "searcher", "searching" })
    expect(tree:words_with_prefix("search")).to_equal({ "search", "searcher", "searching" })
    expect(tree:words_with_prefix("xyz")).to_equal({})
    expect(tree:keys()).to_equal({ "banana", "search", "searcher", "searching" })
    expect(tree:node_count()).to_be(5)
end)

add_test("RadixTree/deletes_keys_and_merges_compressed_edges", function()
    local tree = make_tree("app", "apple", "apt")
    expect(tree:delete("app")).to_be(true)
    expect(tree:contains("app")).to_be(false)
    expect(tree:search("apple")).to_be(2)
    expect(tree:search("apt")).to_be(3)
    expect(tree:delete("missing")).to_be(false)
    expect(tree:delete("ap")).to_be(false)
    expect(tree:delete("apple")).to_be(true)
    expect(tree:node_count()).to_be(2)
    expect(tree:is_valid()).to_be(true)
end)

add_test("RadixTree/supports_longest_prefix_matching_and_empty_string_keys", function()
    local tree = module.new({
        { "", "root" },
        { "a", 1 },
        { "ab", 2 },
        { "abc", 3 },
        { "application", 4 },
    })
    expect(tree:longest_prefix_match("abcdef")).to_be("abc")
    expect(tree:longest_prefix_match("application/json")).to_be("application")
    expect(tree:longest_prefix_match("xyz")).to_be("")
    expect(tree:search("")).to_be("root")
    expect(tree:starts_with("")).to_be(true)
    expect(tree:delete("")).to_be(true)
    expect(tree:longest_prefix_match("xyz")).to_be_nil()
end)

add_test("RadixTree/keeps_utf8_labels_intact_while_splitting_and_merging", function()
    local tree = RadixTree.new()
    tree:insert("caf\u{00e9}", "single")
    tree:insert("cafe\u{0301}", "combining")
    tree:insert("cafeteria", "food")
    tree:insert("\u{732b}", "cat")

    expect(tree:search("caf\u{00e9}")).to_be("single")
    expect(tree:words_with_prefix("cafet")).to_equal({ "cafeteria" })
    expect(tree:longest_prefix_match("cafe\u{0301}-au-lait")).to_be("cafe\u{0301}")
    expect(tree:delete("cafe\u{0301}")).to_be(true)
    expect(tree:search("cafeteria")).to_be("food")
    expect(tree:is_valid()).to_be(true)
end)

add_test("RadixTree/agrees_with_table_across_deterministic_mixed_mutations", function()
    local tree = RadixTree.new()
    local expected = {}
    for index = 1, 200 do
        local key = string.format("route/%02d/%03d", index % 17, (index * 37) % 211)
        tree:insert(key, index)
        expected[key] = index
    end

    local expected_keys = {}
    for key, value in pairs(expected) do
        expect(tree:search(key)).to_be(value)
        expected_keys[#expected_keys + 1] = key
    end
    table.sort(expected_keys)
    expect(tree:keys()).to_equal(expected_keys)
    expect(tree:size()).to_be(#expected_keys)

    local to_delete = {}
    for key, value in pairs(expected) do
        if value % 2 == 0 then
            to_delete[#to_delete + 1] = key
        end
    end
    for _, key in ipairs(to_delete) do
        expect(tree:delete(key)).to_be(true)
        expected[key] = nil
    end

    local prefix = "route/03"
    local prefix_keys = {}
    for key in pairs(expected) do
        if key:sub(1, #prefix) == prefix then
            prefix_keys[#prefix_keys + 1] = key
        end
    end
    table.sort(prefix_keys)
    expect(tree:words_with_prefix(prefix)).to_equal(prefix_keys)
    expect(tree:is_valid()).to_be(true)
end)

add_test("RadixTree/exports_values_iterates_and_validates_public_inputs", function()
    local tree = module.new({ { "b", 2 }, { "a", 1 } })
    expect(tree:entries()).to_equal({ { "a", 1 }, { "b", 2 } })
    expect(tree:to_table()).to_equal({ a = 1, b = 2 })

    local seen = {}
    tree:each(function(key, value)
        seen[#seen + 1] = { key, value }
    end)
    expect(seen).to_equal(tree:entries())
    expect(tostring(tree):match("2 keys")).to_be_truthy()

    expect(function()
        RadixTree.new("not-a-table")
    end).to_throw("entries must be a table")
    expect(function()
        RadixTree.new({ {} })
    end).to_throw("entry at index 1 must contain a key")
    expect(function()
        tree:insert({})
    end).to_throw("key must be a string")
    expect(function()
        tree:starts_with({})
    end).to_throw("prefix must be a string")
    expect(function()
        tree:longest_prefix_match({})
    end).to_throw("input must be a string")
    expect(function()
        tree:each("not-a-function")
    end).to_throw("callback must be a function")
end)

os.exit(Harness.run_main(suite), true)

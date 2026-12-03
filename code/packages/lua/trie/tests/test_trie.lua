package.path = table.concat({
    "../src/?.lua",
    "../src/?/init.lua",
    "../../test_bootstrap/src/?.lua",
    "../../test_bootstrap/src/?/init.lua",
    package.path,
}, ";")

local module = require("coding_adventures.trie")
local Trie = module.Trie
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

local function make_trie(...)
    local trie = Trie.new()
    for _, word in ipairs({ ... }) do
        trie:insert(word)
    end
    return trie
end

test("Trie/empty-trie", function()
    local trie = Trie.new()
    expect(trie:size()).to_be(0)
    expect(#trie).to_be(0)
    expect(trie:is_empty()).to_be(true)
    expect(trie:search("anything")).to_be_nil()
    expect(trie:starts_with("a")).to_be(false)
    expect(trie:is_valid()).to_be(true)
end)

test("Trie/inserts-searches-and-updates-exact-keys", function()
    local trie = Trie.new()
    trie:insert("hello", 42)
    expect(trie:search("hello")).to_be(42)
    expect(trie:search("hell")).to_be_nil()
    expect(trie:search("hellos")).to_be_nil()

    trie:insert("hello", 99)
    expect(trie:search("hello")).to_be(99)
    expect(trie:length()).to_be(1)
    expect(trie:contains_key("hello")).to_be(true)
    expect(trie:key_exists("hello")).to_be(true)

    trie:insert("false", false)
    expect(trie:search("false")).to_be(false)
    expect(trie:contains("false")).to_be(true)
end)

test("Trie/enumerates-prefixes-and-all-keys-in-sorted-order", function()
    local trie = make_trie("banana", "app", "apple", "apply", "apt")
    expect(trie:words_with_prefix("app")).to_equal({
        { "app", true },
        { "apple", true },
        { "apply", true },
    })
    expect(trie:words_with_prefix("xyz")).to_equal({})
    expect(trie:keys()).to_equal({ "app", "apple", "apply", "apt", "banana" })
    expect(trie:entries()).to_equal(trie:all_words())
end)

test("Trie/deletes-leaves-and-shared-prefixes-with-pruning", function()
    local trie = make_trie("app", "apple", "apt")
    expect(trie:delete("app")).to_be(true)
    expect(trie:contains_key("app")).to_be(false)
    expect(trie:contains_key("apple")).to_be(true)
    expect(trie:contains_key("apt")).to_be(true)
    expect(trie:size()).to_be(2)
    expect(trie:delete("missing")).to_be(false)
    expect(trie:delete("ap")).to_be(false)
    expect(trie:delete("apple")).to_be(true)
    expect(trie:delete("apt")).to_be(true)
    expect(trie:is_empty()).to_be(true)
    expect(trie:is_valid()).to_be(true)
end)

test("Trie/constructs-from-entries-and-finds-longest-prefix", function()
    local trie = module.new({
        { "a", 1 },
        { "ab", 2 },
        { "abc", 3 },
        { "abcd", 4 },
    })
    expect(trie:longest_prefix_match("abcde")).to_equal({ "abcd", 4 })
    expect(trie:longest_prefix_match("xyz")).to_be_nil()
    expect(trie:longest_prefix_match("a")).to_equal({ "a", 1 })
end)

test("Trie/supports-unicode-and-empty-string-keys", function()
    local trie = Trie.new()
    trie:insert("", "root")
    trie:insert("cafe", "plain")
    trie:insert("cafe\u{0301}", "accent-combining")
    trie:insert("caf\u{00e9}", "accent-single")

    expect(trie:search("")).to_be("root")
    expect(trie:starts_with("")).to_be(true)
    expect(trie:starts_with("caf")).to_be(true)
    expect(trie:search("caf\u{00e9}")).to_be("accent-single")
    expect(trie:longest_prefix_match("cafe\u{0301}-au-lait")).to_equal({
        "cafe\u{0301}",
        "accent-combining",
    })
    expect(trie:delete("")).to_be(true)
    expect(trie:search("")).to_be_nil()
    expect(tostring(trie):match("3 keys")).to_be_truthy()
end)

test("Trie/validates-constructor-entries-and-public-string-inputs", function()
    expect(function()
        Trie.new("not-a-table")
    end).to_throw("entries must be a table")
    expect(function()
        Trie.new({ {} })
    end).to_throw("entry at index 1 must contain a key")
    expect(function()
        Trie.new():insert({})
    end).to_throw("key must be a string")
    expect(function()
        Trie.new():starts_with({})
    end).to_throw("prefix must be a string")
    expect(function()
        Trie.new():longest_prefix_match({})
    end).to_throw("input must be a string")
end)

os.exit(Harness.run_main(suite), true)

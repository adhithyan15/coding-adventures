// ============================================================================
// TrieTest.kt — Unit Tests for Trie
// ============================================================================

package com.codingadventures.trie

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerTrieTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun registerTrieTests(suite: Suite) {
    // =========================================================================
    // 1. insert / get
    // =========================================================================

    suite.add("trie/insert_and_get") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        expect(t["apple"]).toBe(1)
        Verdict.PASS
    }

    suite.add("trie/get_absent_key") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        expect(t["app"]).toBeNull()
        expect(t["apples"]).toBeNull()
        expect(t["banana"]).toBeNull()
        Verdict.PASS
    }

    suite.add("trie/insert_overwrites_value") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        t.insert("apple", 42)
        expect(t["apple"]).toBe(42)
        expect(t.size).toBe(1) // size unchanged on overwrite
        Verdict.PASS
    }

    suite.add("trie/insert_empty_key") {
        val t = Trie<String>()
        t.insert("", "empty")
        expect(t[""]).toBe("empty")
        expect(t.size).toBe(1)
        Verdict.PASS
    }

    suite.add("trie/insert_null_value") {
        // null values are permitted; contains() is the authoritative test for presence
        val t = Trie<Int>()
        t.insert("key", null)
        expect(t.contains("key")).toBeTrue()
        expect(t["key"]).toBeNull()
        Verdict.PASS
    }

    // =========================================================================
    // 2. contains
    // =========================================================================

    suite.add("trie/contains_present") {
        val t = Trie<Int>()
        t.insert("app", 1)
        t.insert("apple", 2)
        expect(t.contains("app")).toBeTrue()
        expect(t.contains("apple")).toBeTrue()
        Verdict.PASS
    }

    suite.add("trie/contains_absent") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        expect(t.contains("app")).toBeFalse() // prefix, not inserted as key
        expect(t.contains("apples")).toBeFalse()
        expect(t.contains("banana")).toBeFalse()
        Verdict.PASS
    }

    // =========================================================================
    // 3. startsWith
    // =========================================================================

    suite.add("trie/starts_with_true") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        t.insert("apply", 2)
        expect(t.startsWith("app")).toBeTrue()
        expect(t.startsWith("appl")).toBeTrue()
        expect(t.startsWith("apple")).toBeTrue()
        expect(t.startsWith("")).toBeTrue()
        Verdict.PASS
    }

    suite.add("trie/starts_with_false") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        expect(t.startsWith("b")).toBeFalse()
        expect(t.startsWith("applez")).toBeFalse()
        expect(t.startsWith("z")).toBeFalse()
        Verdict.PASS
    }

    // =========================================================================
    // 4. delete
    // =========================================================================

    suite.add("trie/delete_existing_key") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        t.insert("app", 2)
        expect(t.delete("apple")).toBeTrue()
        expect(t.contains("apple")).toBeFalse()
        expect(t.contains("app")).toBeTrue() // sibling survives
        expect(t.size).toBe(1)
        Verdict.PASS
    }

    suite.add("trie/delete_absent_key_returns_false") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        expect(t.delete("app")).toBeFalse() // prefix but not a complete key
        expect(t.delete("banana")).toBeFalse()
        expect(t.size).toBe(1)
        Verdict.PASS
    }

    suite.add("trie/delete_then_insert_same_key") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        t.delete("apple")
        t.insert("apple", 99)
        expect(t["apple"]).toBe(99)
        expect(t.size).toBe(1)
        Verdict.PASS
    }

    suite.add("trie/delete_does_not_remove_shared_prefix") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        t.insert("apply", 2)
        t.insert("app", 3)
        t.delete("apple")
        expect(t.contains("apply")).toBeTrue()
        expect(t.contains("app")).toBeTrue()
        expect(t.contains("apple")).toBeFalse()
        expect(t.size).toBe(2)
        Verdict.PASS
    }

    // =========================================================================
    // 5. keysWithPrefix
    // =========================================================================

    suite.add("trie/keys_with_prefix_basic") {
        val t = Trie<Int>()
        t.insert("app", 1)
        t.insert("apple", 2)
        t.insert("apply", 3)
        t.insert("apt", 4)
        t.insert("banana", 5)
        val results = t.keysWithPrefix("app")
        expect(results.size).toBe(3)
        expect("app" in results).toBeTrue()
        expect("apple" in results).toBeTrue()
        expect("apply" in results).toBeTrue()
        expect("apt" in results).toBeFalse()
        expect("banana" in results).toBeFalse()
        Verdict.PASS
    }

    suite.add("trie/keys_with_prefix_empty") {
        val t = Trie<Int>()
        t.insert("app", 1)
        t.insert("banana", 2)
        val all = t.keysWithPrefix("")
        expect(all.size).toBe(2)
        expect("app" in all).toBeTrue()
        expect("banana" in all).toBeTrue()
        Verdict.PASS
    }

    suite.add("trie/keys_with_prefix_no_match") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        expect(t.keysWithPrefix("z").isEmpty()).toBeTrue()
        Verdict.PASS
    }

    suite.add("trie/keys_with_prefix_exact_match") {
        val t = Trie<Int>()
        t.insert("apple", 1)
        expect(t.keysWithPrefix("apple")).toEqual(listOf("apple"))
        Verdict.PASS
    }

    // =========================================================================
    // 6. keys()
    // =========================================================================

    suite.add("trie/keys_all") {
        val t = Trie<Int>()
        t.insert("cat", 1)
        t.insert("car", 2)
        t.insert("dog", 3)
        val all = t.keys()
        expect(all.size).toBe(3)
        expect("cat" in all).toBeTrue()
        expect("car" in all).toBeTrue()
        expect("dog" in all).toBeTrue()
        Verdict.PASS
    }

    // =========================================================================
    // 7. size / isEmpty
    // =========================================================================

    suite.add("trie/size_empty") {
        val t = Trie<Int>()
        expect(t.size).toBe(0)
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }

    suite.add("trie/size_after_inserts") {
        val t = Trie<Int>()
        t.insert("a", 1)
        t.insert("ab", 2)
        t.insert("abc", 3)
        expect(t.size).toBe(3)
        expect(t.isEmpty).toBeFalse()
        Verdict.PASS
    }

    suite.add("trie/size_after_delete_all") {
        val t = Trie<Int>()
        t.insert("a", 1)
        t.insert("b", 2)
        t.delete("a")
        t.delete("b")
        expect(t.size).toBe(0)
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }

    // =========================================================================
    // 8. Unicode / special characters
    // =========================================================================

    suite.add("trie/unicode_keys") {
        val t = Trie<Int>()
        t.insert("café", 1)
        t.insert("cafés", 2)
        expect(t.contains("café")).toBeTrue()
        expect(t.startsWith("caf")).toBeTrue()
        expect(t.size).toBe(2)
        Verdict.PASS
    }

    suite.add("trie/single_char_keys") {
        val t = Trie<Int>()
        for (c in 'a'..'z') {
            t.insert(c.toString(), c.code)
        }
        expect(t.size).toBe(26)
        for (c in 'a'..'z') {
            expect(t[c.toString()]).toBe(c.code)
        }
        Verdict.PASS
    }

    // =========================================================================
    // 9. Large dataset smoke test
    // =========================================================================

    suite.add("trie/large_dataset") {
        val t = Trie<Int>()
        val n = 1000
        for (i in 0 until n) t.insert("key$i", i)
        expect(t.size).toBe(n)
        for (i in 0 until n) expect(t["key$i"]).toBe(i)
        expect(t.keysWithPrefix("key").size).toBe(n)
        Verdict.PASS
    }
}

// ============================================================================
// TrieTest.java — Unit Tests for Trie
// ============================================================================

package com.codingadventures.trie;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Optional;

class TrieTest {

    static void register(Suite suite) {
        // =====================================================================
        // 1. insert / get
        // =====================================================================

        suite.add("insertAndGet", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            expect(t.get("apple")).toBe(Optional.of(1));
            return Verdict.PASS;
        });

        suite.add("getAbsentKey", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            expect(t.get("app")).toBe(Optional.empty());
            expect(t.get("apples")).toBe(Optional.empty());
            expect(t.get("banana")).toBe(Optional.empty());
            return Verdict.PASS;
        });

        suite.add("insertOverwritesValue", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            t.insert("apple", 42);
            expect(t.get("apple")).toBe(Optional.of(42));
            expect(t.size()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("insertEmptyKey", ctx -> {
            Trie<String> t = new Trie<>();
            t.insert("", "empty");
            expect(t.get("")).toBe(Optional.of("empty"));
            expect(t.size()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("insertRejectsNullKey", ctx -> {
            Trie<Integer> t = new Trie<>();
            expectThrown(() -> t.insert(null, 1)).toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("insertNullValue", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("key", null);
            expect(t.contains("key")).toBeTrue();
            expect(t.get("key")).toBe(Optional.empty());
            return Verdict.PASS;
        });

        // =====================================================================
        // 2. contains
        // =====================================================================

        suite.add("containsPresent", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("app", 1);
            t.insert("apple", 2);
            expect(t.contains("app")).toBeTrue();
            expect(t.contains("apple")).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("containsAbsent", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            expect(t.contains("app")).toBeFalse();
            expect(t.contains("apples")).toBeFalse();
            expect(t.contains("banana")).toBeFalse();
            return Verdict.PASS;
        });

        // =====================================================================
        // 3. startsWith
        // =====================================================================

        suite.add("startsWithTrue", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            t.insert("apply", 2);
            expect(t.startsWith("app")).toBeTrue();
            expect(t.startsWith("appl")).toBeTrue();
            expect(t.startsWith("apple")).toBeTrue();
            expect(t.startsWith("")).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("startsWithFalse", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            expect(t.startsWith("b")).toBeFalse();
            expect(t.startsWith("applez")).toBeFalse();
            expect(t.startsWith("z")).toBeFalse();
            return Verdict.PASS;
        });

        // =====================================================================
        // 4. delete
        // =====================================================================

        suite.add("deleteExistingKey", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            t.insert("app", 2);
            expect(t.delete("apple")).toBeTrue();
            expect(t.contains("apple")).toBeFalse();
            expect(t.contains("app")).toBeTrue();
            expect(t.size()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("deleteAbsentKeyReturnsFalse", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            expect(t.delete("app")).toBeFalse();
            expect(t.delete("banana")).toBeFalse();
            expect(t.size()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("deleteThenInsertSameKey", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            t.delete("apple");
            t.insert("apple", 99);
            expect(t.get("apple")).toBe(Optional.of(99));
            expect(t.size()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("deleteDoesNotRemoveSharedPrefix", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            t.insert("apply", 2);
            t.insert("app", 3);
            t.delete("apple");
            expect(t.contains("apply")).toBeTrue();
            expect(t.contains("app")).toBeTrue();
            expect(t.contains("apple")).toBeFalse();
            expect(t.size()).toBe(2);
            return Verdict.PASS;
        });

        // =====================================================================
        // 5. keysWithPrefix
        // =====================================================================

        suite.add("keysWithPrefixBasic", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("app", 1);
            t.insert("apple", 2);
            t.insert("apply", 3);
            t.insert("apt", 4);
            t.insert("banana", 5);

            List<String> results = t.keysWithPrefix("app");
            expect(results.size()).toBe(3);
            expect(results).toContain("app");
            expect(results).toContain("apple");
            expect(results).toContain("apply");
            expect(results).not().toContain("apt");
            expect(results).not().toContain("banana");
            return Verdict.PASS;
        });

        suite.add("keysWithPrefixEmpty", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("app", 1);
            t.insert("banana", 2);
            List<String> all = t.keysWithPrefix("");
            expect(all.size()).toBe(2);
            expect(all).toContain("app");
            expect(all).toContain("banana");
            return Verdict.PASS;
        });

        suite.add("keysWithPrefixNoMatch", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            expect(t.keysWithPrefix("z").isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("keysWithPrefixExactMatch", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("apple", 1);
            List<String> results = t.keysWithPrefix("apple");
            expect(results).toBe(List.of("apple"));
            return Verdict.PASS;
        });

        // =====================================================================
        // 6. keys()
        // =====================================================================

        suite.add("keysAll", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("cat", 1);
            t.insert("car", 2);
            t.insert("dog", 3);
            List<String> all = t.keys();
            expect(all.size()).toBe(3);
            expect(all).toContain("cat");
            expect(all).toContain("car");
            expect(all).toContain("dog");
            return Verdict.PASS;
        });

        // =====================================================================
        // 7. size / isEmpty
        // =====================================================================

        suite.add("sizeEmpty", ctx -> {
            expect(new Trie<>().size()).toBe(0);
            expect(new Trie<>().isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("sizeAfterInserts", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("a", 1);
            t.insert("ab", 2);
            t.insert("abc", 3);
            expect(t.size()).toBe(3);
            expect(t.isEmpty()).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("sizeAfterDeleteAll", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("a", 1);
            t.insert("b", 2);
            t.delete("a");
            t.delete("b");
            expect(t.size()).toBe(0);
            expect(t.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        // =====================================================================
        // 8. Unicode / special characters
        // =====================================================================

        suite.add("unicodeKeys", ctx -> {
            Trie<Integer> t = new Trie<>();
            t.insert("café", 1);
            t.insert("cafés", 2);
            expect(t.contains("café")).toBeTrue();
            expect(t.startsWith("caf")).toBeTrue();
            expect(t.size()).toBe(2);
            return Verdict.PASS;
        });

        suite.add("singleCharKeys", ctx -> {
            Trie<Integer> t = new Trie<>();
            for (char c = 'a'; c <= 'z'; c++) {
                t.insert(String.valueOf(c), (int) c);
            }
            expect(t.size()).toBe(26);
            for (char c = 'a'; c <= 'z'; c++) {
                expect(t.get(String.valueOf(c))).toBe(Optional.of((int) c));
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // 9. Large dataset smoke test
        // =====================================================================

        suite.add("largeDataset", ctx -> {
            Trie<Integer> t = new Trie<>();
            int n = 1000;
            for (int i = 0; i < n; i++) {
                t.insert("key" + i, i);
            }
            expect(t.size()).toBe(n);
            for (int i = 0; i < n; i++) {
                expect(t.get("key" + i)).toBe(Optional.of(i));
            }
            expect(t.keysWithPrefix("key").size()).toBe(n);
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}

package com.codingadventures.barcodelayout1d;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * Rejects JSON text in which one object repeats a member name.
 *
 * <p>A lenient reader silently keeps the last duplicate, so a conformance
 * fixture could say two different things and still pass; the corpus loader
 * therefore scans the raw text first. This is a lexical scan only (it does not
 * validate the document): it tracks string tokens and object/array nesting and
 * compares the decoded text of every key within the same object.
 */
final class DuplicateKeys {
    private DuplicateKeys() {}

    /** Throws {@link IllegalArgumentException} if any object repeats a key. */
    static void reject(String text) {
        // One entry per open container: a key set for an object, null for an array.
        List<Set<String>> open = new ArrayList<>();
        boolean expectKey = false;
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            switch (c) {
                case '"' -> {
                    int start = i + 1;
                    i = start;
                    while (i < text.length() && text.charAt(i) != '"') {
                        i += text.charAt(i) == '\\' ? 2 : 1;
                    }
                    if (i >= text.length()) {
                        return; // unterminated string: the real parser reports it
                    }
                    Set<String> keys = open.isEmpty() ? null : open.get(open.size() - 1);
                    if (expectKey && keys != null
                            && !keys.add(Node.parse(text.substring(start - 1, i + 1)).asText())) {
                        throw new IllegalArgumentException("duplicate key");
                    }
                    expectKey = false;
                }
                case '{' -> {
                    open.add(new HashSet<>());
                    expectKey = true;
                }
                case '[' -> {
                    open.add(null);
                    expectKey = false;
                }
                case '}', ']' -> {
                    if (!open.isEmpty()) {
                        open.remove(open.size() - 1);
                    }
                    expectKey = false;
                }
                case ',' -> expectKey = !open.isEmpty() && open.get(open.size() - 1) != null;
                default -> { }
            }
        }
    }
}

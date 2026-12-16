package com.codingadventures.jsonserializer;

/**
 * Formatting options for {@link JsonSerializer#serializePretty}.
 *
 * <pre>
 *   indentSize = 2, indentChar = ' '          indentSize = 1, indentChar = '\t'
 *   {                                         {
 *     "a": [                                  &lt;TAB&gt;"a": [
 *       1                                     &lt;TAB&gt;&lt;TAB&gt;1
 *     ]                                       &lt;TAB&gt;]
 *   }                                         }
 * </pre>
 *
 * @param indentSize number of {@code indentChar}s per nesting level (0 or more)
 * @param indentChar the indentation character: a space or a tab
 * @param sortKeys sort object keys (by UTF-16 code unit order) instead of keeping insertion order
 * @param trailingNewline end the output with a single {@code \n}
 */
public record SerializerConfig(int indentSize, char indentChar, boolean sortKeys, boolean trailingNewline) {

    /**
     * Validates the options.
     *
     * @throws JsonSerializerError if the indent size is negative or the
     *     indent character is neither a space nor a tab
     */
    public SerializerConfig {
        if (indentSize < 0) {
            throw new JsonSerializerError("indentSize must not be negative: " + indentSize);
        }
        if (indentChar != ' ' && indentChar != '\t') {
            throw new JsonSerializerError("indentChar must be ' ' or '\\t'");
        }
    }

    /** The defaults from D20: two spaces, insertion order, no trailing newline. */
    public static SerializerConfig defaults() {
        return new SerializerConfig(2, ' ', false, false);
    }

    /** Returns a copy with a different indent size. */
    public SerializerConfig withIndentSize(int size) {
        return new SerializerConfig(size, indentChar, sortKeys, trailingNewline);
    }

    /** Returns a copy with a different indent character. */
    public SerializerConfig withIndentChar(char c) {
        return new SerializerConfig(indentSize, c, sortKeys, trailingNewline);
    }

    /** Returns a copy with key sorting switched on or off. */
    public SerializerConfig withSortKeys(boolean sort) {
        return new SerializerConfig(indentSize, indentChar, sort, trailingNewline);
    }

    /** Returns a copy with the trailing newline switched on or off. */
    public SerializerConfig withTrailingNewline(boolean newline) {
        return new SerializerConfig(indentSize, indentChar, sortKeys, newline);
    }
}

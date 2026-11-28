package com.codingadventures.historicalweb;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Objects;
import java.util.OptionalInt;

/** Parser for the archived November 1992 HTML Tags vocabulary. */
public final class HtmlTags1992 {
    private static final int NO_INDEX = -1;
    private static final Tag[] TAGS = Tag.values();
    private static final String[] TAG_NAMES = {
            "", "title", "address", "a", "h1", "h2", "h3", "h4", "h5", "h6",
            "ul", "menu", "dir", "li", "dl", "dt", "dd", "p", "isindex",
            "xmp", "listing", "plaintext"
    };
    private static final String[] ENTITY_NAMES = {"&lt;", "&gt;", "&amp;"};
    private static final char[] ENTITY_VALUES = {'<', '>', '&'};

    private HtmlTags1992() {}

    /** Parses a Unicode scalar string; null and unpaired UTF-16 surrogates are rejected. */
    public static HtmlDocument parse(String source) {
        Objects.requireNonNull(source, "source");
        validateUnicode(source);
        return new Parser(normalizeCrLf(source)).run();
    }

    private static void validateUnicode(String source) {
        for (int index = 0; index < source.length(); index++) {
            char current = source.charAt(index);
            if (Character.isHighSurrogate(current)) {
                if (index + 1 >= source.length() || !Character.isLowSurrogate(source.charAt(index + 1))) {
                    throw invalidUnicode(index, "HTML source contains an unpaired high surrogate.");
                }
                index++;
            } else if (Character.isLowSurrogate(current)) {
                throw invalidUnicode(index, "HTML source contains an unpaired low surrogate.");
            }
        }
    }

    private static HistoricalWebException invalidUnicode(int offset, String message) {
        return new HistoricalWebException(
                HistoricalWebErrorKind.INVALID_UNICODE, OptionalInt.of(offset), message);
    }

    private static String normalizeCrLf(String source) {
        if (!source.contains("\r\n")) {
            return source;
        }
        StringBuilder normalized = new StringBuilder(source.length());
        for (int index = 0; index < source.length(); index++) {
            if (source.charAt(index) == '\r' && index + 1 < source.length() && source.charAt(index + 1) == '\n') {
                normalized.append('\n');
                index++;
            } else {
                normalized.append(source.charAt(index));
            }
        }
        return normalized.toString();
    }

    private enum Tag {
        UNKNOWN,
        TITLE,
        ADDRESS,
        ANCHOR,
        H1,
        H2,
        H3,
        H4,
        H5,
        H6,
        UL,
        MENU,
        DIR,
        LI,
        DL,
        DT,
        DD,
        PARAGRAPH,
        ISINDEX,
        XMP,
        LISTING,
        PLAINTEXT
    }

    private record ParsedTag(Tag tag, boolean closing, int attributesStart, int attributesLength, int end) {}

    private record ParsedAttribute(String name, String value, int next) {}

    private static final class NodeMeta {
        private final int previousOpen;
        private final int stackSlot;
        private final Tag tag;
        private int lastChild = NO_INDEX;

        private NodeMeta(int previousOpen, int stackSlot, Tag tag) {
            this.previousOpen = previousOpen;
            this.stackSlot = stackSlot;
            this.tag = tag;
        }
    }

    private static final class Parser {
        private final String source;
        private final ArrayList<HtmlNode> nodes = new ArrayList<>();
        private final ArrayList<HtmlAttribute> attributes = new ArrayList<>();
        private final ArrayList<NodeMeta> metadata = new ArrayList<>();
        private final ArrayList<Integer> openStack = new ArrayList<>();
        private final int[] latestOpen = new int[TAGS.length];
        private final StringBuilder pendingText = new StringBuilder();
        private int rootCount;
        private int lastRoot = NO_INDEX;
        private Tag rawTag = Tag.UNKNOWN;

        private Parser(String source) {
            this.source = source;
            Arrays.fill(latestOpen, NO_INDEX);
        }

        private HtmlDocument run() {
            int cursor = 0;
            while (cursor < source.length()) {
                if (rawTag != Tag.UNKNOWN) {
                    if (rawTag == Tag.PLAINTEXT) {
                        appendText(cursor, source.length() - cursor, false);
                        break;
                    }
                    int[] rawEnd = findRawEnd(cursor, rawTag);
                    if (rawEnd == null) {
                        appendText(cursor, source.length() - cursor, false);
                        break;
                    }
                    appendText(cursor, rawEnd[0] - cursor, false);
                    cursor = rawEnd[1];
                    Tag endedTag = rawTag;
                    rawTag = Tag.UNKNOWN;
                    handleTag(endedTag, true, 0, 0);
                    continue;
                }

                int start = source.indexOf('<', cursor);
                if (start < 0) {
                    appendText(cursor, source.length() - cursor, true);
                    break;
                }
                if (start > cursor) {
                    appendText(cursor, start - cursor, true);
                }
                if (source.startsWith("<!--", start)) {
                    int end = source.indexOf("-->", start + 4);
                    if (end < 0) {
                        break;
                    }
                    cursor = end + 3;
                    continue;
                }

                ParsedTag parsed = tryParseTag(source, start);
                if (parsed == null) {
                    appendText(start, 1, true);
                    cursor = start + 1;
                    continue;
                }
                cursor = parsed.end();
                if (parsed.tag() == Tag.UNKNOWN || (parsed.closing() && isEmpty(parsed.tag()))) {
                    continue;
                }

                handleTag(parsed.tag(), parsed.closing(), parsed.attributesStart(), parsed.attributesLength());
                if (!parsed.closing() && parsed.tag() == Tag.PLAINTEXT) {
                    rawTag = Tag.PLAINTEXT;
                } else if (!parsed.closing() && (parsed.tag() == Tag.XMP || parsed.tag() == Tag.LISTING)) {
                    rawTag = parsed.tag();
                }
            }
            flushText();
            return new HtmlDocument(nodes, attributes, rootCount);
        }

        private static boolean isEmpty(Tag tag) {
            return tag == Tag.PARAGRAPH || tag == Tag.ISINDEX;
        }

        private static boolean isHeading(Tag tag) {
            return tag.ordinal() >= Tag.H1.ordinal() && tag.ordinal() <= Tag.H6.ordinal();
        }

        private static boolean isAsciiAlpha(char value) {
            return (value >= 'A' && value <= 'Z') || (value >= 'a' && value <= 'z');
        }

        private static boolean isNameCharacter(char value) {
            return isAsciiAlpha(value) || (value >= '0' && value <= '9') || value == '-';
        }

        private static boolean isTagSpace(char value) {
            return value == ' ' || value == '\t' || value == '\n' || value == '\r' || value == '\f';
        }

        private static char lowerAscii(char value) {
            return value >= 'A' && value <= 'Z' ? (char) (value + ('a' - 'A')) : value;
        }

        private static boolean equalsAsciiIgnoreCase(String source, int start, String needle) {
            if (start < 0 || needle.length() > source.length() - start) {
                return false;
            }
            for (int index = 0; index < needle.length(); index++) {
                if (lowerAscii(source.charAt(start + index)) != needle.charAt(index)) {
                    return false;
                }
            }
            return true;
        }

        private static Tag identifyTag(String source, int start, int length) {
            for (int index = 1; index < TAG_NAMES.length; index++) {
                String candidate = TAG_NAMES[index];
                if (candidate.length() == length && equalsAsciiIgnoreCase(source, start, candidate)) {
                    return TAGS[index];
                }
            }
            return Tag.UNKNOWN;
        }

        private static ParsedTag tryParseTag(String source, int start) {
            int cursor = start + 1;
            boolean closing = cursor < source.length() && source.charAt(cursor) == '/';
            if (closing) {
                cursor++;
            }
            if (cursor >= source.length() || !isAsciiAlpha(source.charAt(cursor))) {
                return null;
            }

            int nameStart = cursor++;
            while (cursor < source.length() && isNameCharacter(source.charAt(cursor))) {
                cursor++;
            }
            Tag tag = identifyTag(source, nameStart, cursor - nameStart);
            if (cursor >= source.length() || source.charAt(cursor) == '<') {
                return null;
            }
            if (source.charAt(cursor) == '>') {
                return new ParsedTag(tag, closing, cursor, 0, cursor + 1);
            }
            if (!isTagSpace(source.charAt(cursor))) {
                return null;
            }

            int attributesStart = cursor;
            while (cursor < source.length()) {
                char current = source.charAt(cursor);
                if (current == '>') {
                    return new ParsedTag(tag, closing, attributesStart, cursor - attributesStart, cursor + 1);
                }
                if (current == '<') {
                    return null;
                }
                if (current == '\'' || current == '"') {
                    char quote = current;
                    cursor++;
                    while (cursor < source.length() && source.charAt(cursor) != quote && source.charAt(cursor) != '<') {
                        cursor++;
                    }
                    if (cursor >= source.length() || source.charAt(cursor) != quote) {
                        return null;
                    }
                }
                cursor++;
            }
            return null;
        }

        private static ParsedAttribute tryParseAttribute(
                String source, int start, int length, int position) {
            int limit = start + length;
            int cursor = position;
            while (cursor < limit && isTagSpace(source.charAt(cursor))) {
                cursor++;
            }
            if (cursor == position || cursor >= limit || !isAsciiAlpha(source.charAt(cursor))) {
                return null;
            }

            int nameStart = cursor++;
            while (cursor < limit && isNameCharacter(source.charAt(cursor))) {
                cursor++;
            }
            String name = source.substring(nameStart, cursor);
            int valueStart = cursor;
            while (cursor < limit && isTagSpace(source.charAt(cursor))) {
                cursor++;
            }
            if (cursor >= limit || source.charAt(cursor) != '=') {
                return new ParsedAttribute(name, null, valueStart);
            }
            cursor++;
            while (cursor < limit && isTagSpace(source.charAt(cursor))) {
                cursor++;
            }
            if (cursor >= limit) {
                return new ParsedAttribute(name, null, valueStart);
            }

            char current = source.charAt(cursor);
            if (current == '\'' || current == '"') {
                char quote = current;
                int quotedValueStart = ++cursor;
                while (cursor < limit && source.charAt(cursor) != quote) {
                    cursor++;
                }
                if (cursor >= limit) {
                    return null;
                }
                return new ParsedAttribute(name, source.substring(quotedValueStart, cursor), cursor + 1);
            }

            int unquotedStart = cursor;
            while (cursor < limit && !isTagSpace(source.charAt(cursor))) {
                char value = source.charAt(cursor);
                if (value == '"' || value == '\'' || value == '=' || value == '<' || value == '>') {
                    break;
                }
                cursor++;
            }
            if (cursor == unquotedStart) {
                return new ParsedAttribute(name, null, valueStart);
            }
            return new ParsedAttribute(name, source.substring(unquotedStart, cursor), cursor);
        }

        private void appendText(int start, int length, boolean decodeEntities) {
            if (length <= 0) {
                return;
            }
            if (!decodeEntities) {
                pendingText.append(source, start, length);
                return;
            }
            int finish = start + length;
            int cursor = start;
            while (cursor < finish) {
                boolean matched = false;
                if (source.charAt(cursor) == '&') {
                    for (int entity = 0; entity < ENTITY_NAMES.length; entity++) {
                        String name = ENTITY_NAMES[entity];
                        if (name.length() <= finish - cursor && source.startsWith(name, cursor)) {
                            pendingText.append(ENTITY_VALUES[entity]);
                            cursor += name.length();
                            matched = true;
                            break;
                        }
                    }
                }
                if (!matched) {
                    pendingText.append(source.charAt(cursor));
                    cursor++;
                }
            }
        }

        private void flushText() {
            if (pendingText.length() == 0) {
                return;
            }
            int parent = openStack.isEmpty() ? NO_INDEX : openStack.get(openStack.size() - 1);
            // Unknown markup never flushes this builder, so one arena text node
            // already represents all adjacent text for its current parent.
            HtmlNode textNode = new HtmlNode(
                    HtmlNodeKind.TEXT,
                    parent,
                    NO_INDEX,
                    NO_INDEX,
                    "",
                    pendingText.toString(),
                    NO_INDEX,
                    0);
            appendNode(textNode, Tag.UNKNOWN);
            pendingText.setLength(0);
        }

        private int appendNode(HtmlNode node, Tag tag) {
            int index = nodes.size();
            nodes.add(node);
            metadata.add(new NodeMeta(latestOpen[tag.ordinal()], openStack.size(), tag));
            int parent = node.parentIndex();
            if (parent != NO_INDEX) {
                HtmlNode parentNode = nodes.get(parent);
                if (parentNode.firstChildIndex() == NO_INDEX) {
                    nodes.set(parent, withFirstChild(parentNode, index));
                } else {
                    int previousIndex = metadata.get(parent).lastChild;
                    nodes.set(previousIndex, withNextSibling(nodes.get(previousIndex), index));
                }
                metadata.get(parent).lastChild = index;
            } else {
                if (lastRoot != NO_INDEX) {
                    nodes.set(lastRoot, withNextSibling(nodes.get(lastRoot), index));
                }
                lastRoot = index;
                rootCount++;
            }
            if (tag != Tag.UNKNOWN && !isEmpty(tag)) {
                latestOpen[tag.ordinal()] = index;
            }
            return index;
        }

        private static HtmlNode withFirstChild(HtmlNode node, int child) {
            return new HtmlNode(node.kind(), node.parentIndex(), child, node.nextSiblingIndex(),
                    node.tag(), node.text(), node.firstAttributeIndex(), node.attributeCount());
        }

        private static HtmlNode withNextSibling(HtmlNode node, int sibling) {
            return new HtmlNode(node.kind(), node.parentIndex(), node.firstChildIndex(), sibling,
                    node.tag(), node.text(), node.firstAttributeIndex(), node.attributeCount());
        }

        private int matching(Tag tag, Tag... boundaries) {
            int candidate = latestOpen[tag.ordinal()];
            if (candidate == NO_INDEX) {
                return NO_INDEX;
            }
            int newestBoundary = NO_INDEX;
            for (Tag boundary : boundaries) {
                int boundaryNode = latestOpen[boundary.ordinal()];
                if (boundaryNode != NO_INDEX &&
                        (newestBoundary == NO_INDEX || metadata.get(boundaryNode).stackSlot > metadata.get(newestBoundary).stackSlot)) {
                    newestBoundary = boundaryNode;
                }
            }
            if (newestBoundary != NO_INDEX &&
                    metadata.get(candidate).stackSlot <= metadata.get(newestBoundary).stackSlot) {
                return NO_INDEX;
            }
            return metadata.get(candidate).stackSlot;
        }

        private void closeTo(int stackSlot) {
            while (openStack.size() > stackSlot) {
                int index = openStack.remove(openStack.size() - 1);
                NodeMeta meta = metadata.get(index);
                latestOpen[meta.tag.ordinal()] = meta.previousOpen;
            }
        }

        private HtmlAttribute[] parseAnchorAttributes(int start, int length) {
            ArrayList<HtmlAttribute> parsedAttributes = new ArrayList<>();
            boolean[] seen = new boolean[3];
            int cursor = start;
            int finish = start + length;
            while (cursor < finish) {
                ParsedAttribute parsed = tryParseAttribute(source, start, length, cursor);
                if (parsed == null) {
                    break;
                }
                int slot = attributeSlot(parsed.name());
                if (slot >= 0 && !seen[slot]) {
                    seen[slot] = true;
                    String name = slot == 0 ? "href" : slot == 1 ? "name" : "type";
                    parsedAttributes.add(new HtmlAttribute(name, parsed.value() == null ? null : decodeAttribute(parsed.value())));
                }
                if (parsed.next() <= cursor) {
                    break;
                }
                cursor = parsed.next();
            }
            return parsedAttributes.toArray(HtmlAttribute[]::new);
        }

        private static int attributeSlot(String name) {
            if (equalsAsciiName(name, "href")) return 0;
            if (equalsAsciiName(name, "name")) return 1;
            if (equalsAsciiName(name, "type")) return 2;
            return -1;
        }

        private static boolean equalsAsciiName(String left, String right) {
            if (left.length() != right.length()) return false;
            for (int i = 0; i < left.length(); i++) {
                if (lowerAscii(left.charAt(i)) != right.charAt(i)) return false;
            }
            return true;
        }

        private static String decodeAttribute(String value) {
            StringBuilder decoded = new StringBuilder(value.length());
            int cursor = 0;
            while (cursor < value.length()) {
                boolean matched = false;
                if (value.charAt(cursor) == '&') {
                    for (int entity = 0; entity < ENTITY_NAMES.length; entity++) {
                        String name = ENTITY_NAMES[entity];
                        if (value.startsWith(name, cursor)) {
                            decoded.append(ENTITY_VALUES[entity]);
                            cursor += name.length();
                            matched = true;
                            break;
                        }
                    }
                }
                if (!matched) {
                    decoded.append(value.charAt(cursor));
                    cursor++;
                }
            }
            return decoded.toString();
        }

        private int[] findRawEnd(int cursor, Tag tag) {
            String needle = "</" + TAG_NAMES[tag.ordinal()] + ">";
            while (true) {
                int start = source.indexOf("</", cursor);
                if (start < 0) {
                    return null;
                }
                if (needle.length() <= source.length() - start && equalsAsciiIgnoreCase(source, start, needle)) {
                    return new int[] {start, start + needle.length()};
                }
                cursor = start + 2;
            }
        }

        private void handleTag(Tag tag, boolean closing, int attributesStart, int attributesLength) {
            int closeSlot = NO_INDEX;
            if (closing) {
                closeSlot = matching(tag);
            } else if (tag == Tag.LI) {
                closeSlot = matching(Tag.LI, Tag.UL, Tag.MENU, Tag.DIR);
            } else if (tag == Tag.DT || tag == Tag.DD) {
                int term = matching(Tag.DT, Tag.DL);
                int definition = matching(Tag.DD, Tag.DL);
                closeSlot = term == NO_INDEX ? definition :
                        definition == NO_INDEX ? term : Math.max(term, definition);
            } else if (isHeading(tag)) {
                for (Tag heading : new Tag[] {Tag.H1, Tag.H2, Tag.H3, Tag.H4, Tag.H5, Tag.H6}) {
                    int candidate = matching(heading);
                    if (candidate != NO_INDEX && (closeSlot == NO_INDEX || candidate > closeSlot)) {
                        closeSlot = candidate;
                    }
                }
            }
            if (closing && closeSlot == NO_INDEX) {
                return;
            }

            flushText();
            if (closeSlot != NO_INDEX) {
                closeTo(closeSlot);
            }
            if (closing) {
                return;
            }

            int parent = openStack.isEmpty() ? NO_INDEX : openStack.get(openStack.size() - 1);
            HtmlAttribute[] parsedAttributes = tag == Tag.ANCHOR
                    ? parseAnchorAttributes(attributesStart, attributesLength)
                    : new HtmlAttribute[0];
            int firstAttribute = parsedAttributes.length == 0 ? NO_INDEX : attributes.size();
            attributes.addAll(Arrays.asList(parsedAttributes));
            HtmlNode node = new HtmlNode(
                    HtmlNodeKind.ELEMENT,
                    parent,
                    NO_INDEX,
                    NO_INDEX,
                    TAG_NAMES[tag.ordinal()],
                    "",
                    firstAttribute,
                    parsedAttributes.length);
            int index = appendNode(node, isEmpty(tag) ? Tag.UNKNOWN : tag);
            if (!isEmpty(tag)) {
                openStack.add(index);
            }
        }
    }
}

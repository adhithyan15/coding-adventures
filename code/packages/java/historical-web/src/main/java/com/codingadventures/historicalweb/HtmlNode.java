package com.codingadventures.historicalweb;

/** An immutable node whose links are indexes into {@link HtmlDocument#nodes()}. */
public record HtmlNode(
        HtmlNodeKind kind,
        int parentIndex,
        int firstChildIndex,
        int nextSiblingIndex,
        String tag,
        String text,
        int firstAttributeIndex,
        int attributeCount) {
}

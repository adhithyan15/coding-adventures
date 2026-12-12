package com.codingadventures.historicalweb;

import java.util.List;
import java.util.Objects;

/** An immutable flat arena for a parsed HTML Tags 1992 document. */
public final class HtmlDocument {
    private final List<HtmlNode> nodes;
    private final List<HtmlAttribute> attributes;
    private final int rootCount;

    HtmlDocument(List<HtmlNode> nodes, List<HtmlAttribute> attributes, int rootCount) {
        this.nodes = List.copyOf(Objects.requireNonNull(nodes, "nodes"));
        this.attributes = List.copyOf(Objects.requireNonNull(attributes, "attributes"));
        this.rootCount = rootCount;
    }

    /** Nodes in append/document order, held in an immutable copied list. */
    public List<HtmlNode> nodes() {
        return nodes;
    }

    /** Recognized anchor attributes in source order, held in an immutable list. */
    public List<HtmlAttribute> attributes() {
        return attributes;
    }

    /** First root index, or {@code -1} for an empty document. */
    public int firstRoot() {
        return nodes.isEmpty() ? -1 : 0;
    }

    public int rootCount() {
        return rootCount;
    }

    public int nodeCount() {
        return nodes.size();
    }

    public int attributeCount() {
        return attributes.size();
    }

    public HtmlNode nodeAt(int index) {
        return nodes.get(index);
    }

    public HtmlAttribute attributeAt(int index) {
        return attributes.get(index);
    }
}

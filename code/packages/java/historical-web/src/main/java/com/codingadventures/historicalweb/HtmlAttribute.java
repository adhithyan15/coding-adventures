package com.codingadventures.historicalweb;

/** An immutable recognized anchor attribute; null value means no equals-value was present. */
public record HtmlAttribute(String name, String value) {
}

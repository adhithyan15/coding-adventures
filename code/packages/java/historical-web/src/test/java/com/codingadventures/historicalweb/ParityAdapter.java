package com.codingadventures.historicalweb;

import java.nio.charset.StandardCharsets;
import java.util.Base64;

/** Optional JSON-lines adapter used only by tests/parity_audit.py. */
public final class ParityAdapter {
  private ParityAdapter() {}

  public static void main(String[] args) throws Exception {
    try (var input = new java.io.BufferedReader(new java.io.InputStreamReader(System.in, StandardCharsets.US_ASCII))) {
      String line;
      while ((line = input.readLine()) != null) {
        String source = new String(Base64.getDecoder().decode(line), StandardCharsets.UTF_8);
        HtmlDocument document = HtmlTags1992.parse(source);
        StringBuilder json = new StringBuilder();
        json.append('[');
        int root = document.rootCount() == 0 ? -1 : document.firstRoot();
        boolean first = true;
        while (root >= 0) {
          if (!first) json.append(',');
          first = false;
          appendNode(json, document, root);
          root = document.nodeAt(root).nextSiblingIndex();
        }
        json.append(']');
        System.out.println(json);
      }
    }
  }

  private static void appendNode(StringBuilder out, HtmlDocument document, int index) {
    HtmlNode node = document.nodeAt(index);
    if (node.kind() == HtmlNodeKind.TEXT) {
      quote(out, node.text());
      return;
    }
    out.append("{\"tag\":");
    quote(out, node.tag());
    out.append(",\"attributes\":{");
    for (int i = 0; i < node.attributeCount(); i++) {
      if (i > 0) out.append(',');
      HtmlAttribute attribute = document.attributeAt(node.firstAttributeIndex() + i);
      quote(out, attribute.name());
      out.append(':');
      if (attribute.value() == null) out.append("null");
      else quote(out, attribute.value());
    }
    out.append("},\"children\":[");
    int child = node.firstChildIndex();
    boolean first = true;
    while (child >= 0) {
      if (!first) out.append(',');
      first = false;
      appendNode(out, document, child);
      child = document.nodeAt(child).nextSiblingIndex();
    }
    out.append("]}");
  }

  private static void quote(StringBuilder out, String text) {
    out.append('"');
    for (int i = 0; i < text.length(); i++) {
      char c = text.charAt(i);
      switch (c) {
        case '"' -> out.append("\\\"");
        case '\\' -> out.append("\\\\");
        case '\b' -> out.append("\\b");
        case '\f' -> out.append("\\f");
        case '\n' -> out.append("\\n");
        case '\r' -> out.append("\\r");
        case '\t' -> out.append("\\t");
        default -> {
          if (c < 0x20) out.append(String.format("\\u%04x", (int) c));
          else out.append(c);
        }
      }
    }
    out.append('"');
  }
}

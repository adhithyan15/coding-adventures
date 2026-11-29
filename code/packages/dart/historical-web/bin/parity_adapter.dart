import 'dart:convert';
import 'dart:io';

import 'package:historical_web/historical_web.dart';

Object treeNode(HtmlDocument document, int index) {
  final node = document.nodeAt(index)!;
  if (node.kind == 'text') return node.text!;
  final attributes = <String, String?>{};
  for (var i = 0; i < node.attributeCount; i++) {
    final attribute = document.attributeAt(node.firstAttributeIndex + i)!;
    attributes[attribute.name] = attribute.value;
  }
  final children = <Object>[];
  for (var child = node.firstChildIndex;
      child >= 0;
      child = document.nodeAt(child)!.nextSiblingIndex) {
    children.add(treeNode(document, child));
  }
  return <String, Object?>{
    'tag': node.tag,
    'attributes': attributes,
    'children': children
  };
}

Future<void> main() async {
  await for (final line
      in stdin.transform(utf8.decoder).transform(const LineSplitter())) {
    final source = utf8.decode(base64.decode(line), allowMalformed: false);
    final document = parseHtmlTags1992(source);
    final roots = <Object>[];
    for (var root = document.firstRoot;
        root >= 0;
        root = document.nodeAt(root)!.nextSiblingIndex) {
      roots.add(treeNode(document, root));
    }
    stdout.writeln(jsonEncode(roots));
  }
}

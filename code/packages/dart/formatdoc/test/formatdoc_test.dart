/// Committed tests for `coding_adventures_formatdoc`.
///
/// Sections A–C port all 40 Rust tests 1:1 (same names, kebab-cased);
/// section D pins Dart-side edges (representability guards, scalar
/// widths, blank/zero shapes, raw-variant power use).
library;

import 'dart:io';

import 'package:coding_adventures_formatdoc/formatdoc.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

LayoutOptions opts(int width) => LayoutOptions(printWidth: width);

String render(Doc doc, int width) => renderText(layoutDoc(doc, opts(width)));

int treeWidth(Doc doc, int width) => layoutDoc(doc, opts(width)).width;

/// Asserts [fn] throws [RangeError] and returns its message.
String throwsRangeError(void Function() fn) {
  try {
    fn();
  } on RangeError catch (e) {
    return e.message ?? '';
  }
  throw StateError('expected RangeError, nothing thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    // ---- A. Builders ----
    ..add('formatdoc/nil-renders-empty', (_) {
      expect(render(nil(), 80)).toEqual('');
      return const Pass();
    })
    ..add('formatdoc/text-renders-literal', (_) {
      expect(render(text('hello'), 80)).toEqual('hello');
      return const Pass();
    })
    ..add('formatdoc/text-empty-collapses-to-nil', (_) {
      expect(text('') is DocNil).toBeTruthy();
      return const Pass();
    })
    ..add('formatdoc/concat-flattens-nested', (_) {
      final d = concat([
        text('a'),
        concat([text('b'), text('c')]),
        text('d'),
      ]);
      switch (d) {
        case DocConcat(:final parts):
          expect(parts.length).toEqual(4);
        default:
          throw StateError('expected Concat, got $d');
      }
      return const Pass();
    })
    ..add('formatdoc/concat-drops-nil', (_) {
      final d = concat([text('a'), nil(), text('b'), nil()]);
      switch (d) {
        case DocConcat(:final parts):
          expect(parts.length).toEqual(2);
        default:
          throw StateError('expected Concat');
      }
      return const Pass();
    })
    ..add('formatdoc/concat-singleton-unwraps', (_) {
      expect(concat([text('only')]) is DocText).toBeTruthy();
      return const Pass();
    })
    ..add('formatdoc/concat-empty-is-nil', (_) {
      expect(concat(const <Doc>[]) is DocNil).toBeTruthy();
      return const Pass();
    })
    ..add('formatdoc/join-basic', (_) {
      expect(
        render(join(text(', '), [text('a'), text('b'), text('c')]), 80),
      ).toEqual('a, b, c');
      return const Pass();
    })
    ..add('formatdoc/join-empty-is-nil', (_) {
      expect(join(text(', '), const <Doc>[]) is DocNil).toBeTruthy();
      return const Pass();
    })
    ..add('formatdoc/join-singleton-no-separator', (_) {
      expect(render(join(text(', '), [text('only')]), 80)).toEqual('only');
      return const Pass();
    })
    ..add('formatdoc/indent-zero-levels-is-noop', (_) {
      final d = text('x');
      final i = indent(d, 0);
      switch (i) {
        case DocText(:final value):
          expect(value).toEqual('x');
        default:
          throw StateError('expected Text');
      }
      return const Pass();
    })
    // ---- B. Layout ----
    ..add('formatdoc/line-in-flat-mode-is-space', (_) {
      expect(
        render(group(concat([text('a'), line(), text('b')])), 80),
      ).toEqual('a b');
      return const Pass();
    })
    ..add('formatdoc/line-in-broken-mode-is-newline-with-indent', (_) {
      expect(
        render(group(concat([text('aaaaa'), line(), text('bbbbb')])), 5),
      ).toEqual('aaaaa\nbbbbb');
      return const Pass();
    })
    ..add('formatdoc/softline-in-flat-mode-is-empty', (_) {
      expect(
        render(group(concat([text('a'), softline(), text('b')])), 80),
      ).toEqual('ab');
      return const Pass();
    })
    ..add('formatdoc/softline-in-broken-mode-is-newline', (_) {
      expect(
        render(group(concat([text('aaaaa'), softline(), text('bbbbb')])), 5),
      ).toEqual('aaaaa\nbbbbb');
      return const Pass();
    })
    ..add('formatdoc/hardline-always-breaks', (_) {
      expect(
        render(group(concat([text('a'), hardline(), text('b')])), 80),
      ).toEqual('a\nb');
      return const Pass();
    })
    ..add('formatdoc/group-flat-when-fits', (_) {
      expect(
        render(
          group(
            concat([text('('), softline(), text('x'), softline(), text(')')]),
          ),
          80,
        ),
      ).toEqual('(x)');
      return const Pass();
    })
    ..add('formatdoc/group-broken-when-does-not-fit', (_) {
      expect(
        render(
          group(
            concat([
              text('foo('),
              indent(
                concat([softline(), text('bar,'), line(), text('baz')]),
                1,
              ),
              softline(),
              text(')'),
            ]),
          ),
          8,
        ),
      ).toEqual('foo(\n  bar,\n  baz\n)');
      return const Pass();
    })
    ..add('formatdoc/group-broken-uses-indent-width-setting', (_) {
      final tree = layoutDoc(
        group(
          concat([
            text('a'),
            indent(concat([hardline(), text('b')]), 2),
          ]),
        ),
        LayoutOptions(printWidth: 80, indentWidth: 4),
      );
      expect(renderText(tree)).toEqual('a\n        b');
      return const Pass();
    })
    ..add('formatdoc/if-break-picks-flat-when-flat', (_) {
      expect(
        render(
          group(
            concat([
              text('a'),
              ifBreak(text('BROKEN'), text('FLAT')),
              text('b'),
            ]),
          ),
          80,
        ),
      ).toEqual('aFLATb');
      return const Pass();
    })
    ..add('formatdoc/if-break-picks-broken-when-broken', (_) {
      expect(
        render(
          group(
            concat([
              text('aaaaa'),
              line(),
              ifBreak(text('BROKEN'), text('FLAT')),
            ]),
          ),
          5,
        ),
      ).toEqual('aaaaa\nBROKEN');
      return const Pass();
    })
    ..add('formatdoc/annotations-attach-to-emitted-spans', (_) {
      const ann = DocAnnotationStr('kw');
      final tree = layoutDoc(annotate(ann, text('if')), opts(80));
      expect(tree.lines[0].spans[0].annotations.length).toEqual(1);
      expect(tree.lines[0].spans[0].annotations[0] == ann).toBeTruthy();
      return const Pass();
    })
    ..add('formatdoc/nested-annotations-accumulate-outer-first', (_) {
      const outer = DocAnnotationStr('statement');
      const inner = DocAnnotationStr('keyword');
      final tree = layoutDoc(
        annotate(outer, annotate(inner, text('if'))),
        opts(80),
      );
      final anns = tree.lines[0].spans[0].annotations;
      expect(anns.length).toEqual(2);
      expect(anns[0] == outer).toBeTruthy();
      expect(anns[1] == inner).toBeTruthy();
      return const Pass();
    })
    ..add('formatdoc/annotations-do-not-change-layout', (_) {
      final plain = render(text('hi there'), 80);
      final annotated = render(
        annotate(const DocAnnotationBool(true), text('hi there')),
        80,
      );
      expect(plain).toEqual(annotated);
      return const Pass();
    })
    ..add('formatdoc/span-coalescing-merges-only-when-annotations-match', (_) {
      final same = concat([
        annotate(const DocAnnotationInt(1), text('foo')),
        annotate(const DocAnnotationInt(1), text('bar')),
      ]);
      var tree = layoutDoc(same, opts(80));
      expect(tree.lines[0].spans.length).toEqual(1);
      expect(tree.lines[0].spans[0].text).toEqual('foobar');

      final diff = concat([
        annotate(const DocAnnotationInt(1), text('foo')),
        annotate(const DocAnnotationInt(2), text('bar')),
      ]);
      tree = layoutDoc(diff, opts(80));
      expect(tree.lines[0].spans.length).toEqual(2);
      return const Pass();
    })
    ..add('formatdoc/layout-tree-records-print-width-and-dimensions', (_) {
      final tree = layoutDoc(text('abc'), opts(80));
      expect(tree.printWidth).toEqual(80);
      expect(tree.indentWidth).toEqual(defaultIndentWidth);
      expect(tree.lineHeight).toEqual(defaultLineHeight);
      expect(tree.width).toEqual(3);
      expect(tree.height).toEqual(1);
      return const Pass();
    })
    ..add('formatdoc/line-height-multiplies-height', (_) {
      final tree = layoutDoc(
        concat([text('a'), hardline(), text('b')]),
        LayoutOptions(printWidth: 80, indentWidth: 2, lineHeight: 3),
      );
      expect(tree.height).toEqual(6);
      return const Pass();
    })
    ..add('formatdoc/lines-have-correct-widths', (_) {
      final tree = layoutDoc(
        concat([text('hello'), hardline(), text('world!')]),
        opts(80),
      );
      expect(tree.lines[0].width).toEqual(5);
      expect(tree.lines[1].width).toEqual(6);
      expect(tree.width).toEqual(6);
      return const Pass();
    })
    ..add('formatdoc/render-text-handles-indented-lines', (_) {
      final tree = layoutDoc(
        concat([
          text('a'),
          indent(concat([hardline(), text('b')]), 1),
        ]),
        opts(80),
      );
      expect(renderText(tree)).toEqual('a\n  b');
      return const Pass();
    })
    ..add('formatdoc/render-text-handles-blank-lines', (_) {
      final tree = layoutDoc(concat([hardline(), hardline()]), opts(80));
      expect(renderText(tree)).toEqual('\n\n');
      return const Pass();
    })
    ..add('formatdoc/fits-succeeds-when-content-fits', (_) {
      expect(
        render(group(concat([text('a'), line(), text('b')])), 80),
      ).toEqual('a b');
      return const Pass();
    })
    ..add('formatdoc/fits-fails-on-hardline-inside-group', (_) {
      expect(
        render(group(concat([text('a'), hardline(), text('b')])), 1000),
      ).toEqual('a\nb');
      return const Pass();
    })
    ..add('formatdoc/spec-example-narrow-breaks', (_) {
      Doc doc = group(
        concat([
          text('foo('),
          indent(concat([softline(), text('bar,'), line(), text('baz')]), 1),
          softline(),
          text(')'),
        ]),
      );
      expect(
        renderText(layoutDoc(doc, opts(8))),
      ).toEqual('foo(\n  bar,\n  baz\n)');
      expect(renderText(layoutDoc(doc, opts(80)))).toEqual('foo(bar, baz)');
      return const Pass();
    })
    ..add('formatdoc/zero-width-throws', (_) {
      expect(
        throwsRangeError(() => layoutDoc(text('x'), opts(0))),
      ).toEqual('layoutDoc requires printWidth > 0');
      return const Pass();
    })
    // ---- C. Hardening (ports of the security-review tests) ----
    ..add('formatdoc/text-with-lf-auto-splits-on-hardline', (_) {
      final tree = layoutDoc(text('a\nb'), opts(80));
      expect(tree.lines.length).toEqual(2);
      expect(tree.lines[0].spans[0].text).toEqual('a');
      expect(tree.lines[0].spans[0].text.contains('\n')).toBeFalsy();
      expect(tree.lines[1].spans[0].text).toEqual('b');
      return const Pass();
    })
    ..add('formatdoc/text-normalises-crlf-and-cr', (_) {
      final tree = layoutDoc(text('a\r\nb\rc'), opts(80));
      expect(tree.lines.length).toEqual(3);
      expect(tree.lines[0].spans[0].text).toEqual('a');
      expect(tree.lines[1].spans[0].text).toEqual('b');
      expect(tree.lines[2].spans[0].text).toEqual('c');
      return const Pass();
    })
    ..add('formatdoc/text-with-only-newlines-produces-blank-lines', (_) {
      final tree = layoutDoc(text('\n\n'), opts(80));
      expect(tree.lines.length).toEqual(3);
      for (final l in tree.lines) {
        expect(l.spans.isEmpty).toBeTruthy();
      }
      return const Pass();
    })
    ..add('formatdoc/deeply-nested-groups-do-not-blow-stack-or-memory', (_) {
      Doc doc = text('x');
      for (var i = 0; i < 1000; i++) {
        doc = group(doc);
      }
      expect(renderText(layoutDoc(doc, opts(80)))).toEqual('x');
      return const Pass();
    })
    ..add('formatdoc/deeply-nested-groups-with-concat-siblings-dont-blow-up', (
      _,
    ) {
      Doc doc = concat([text('end')]);
      for (var i = 0; i < 500; i++) {
        doc = group(concat([text('L${i}('), doc, text(')')]));
      }
      layoutDoc(doc, opts(80));
      return const Pass();
    })
    ..add('formatdoc/same-doc-same-options-same-tree', (_) {
      final doc = group(
        concat([
          text('foo('),
          indent(concat([softline(), text('bar,'), line(), text('baz')]), 1),
          softline(),
          text(')'),
        ]),
      );
      expect(layoutDoc(doc, opts(8)) == layoutDoc(doc, opts(8))).toBeTruthy();
      return const Pass();
    })
    // ---- D. Dart-side edges ----
    ..add('formatdoc/edge-negative-guard-rails', (_) {
      expect(
        throwsRangeError(() => indent(text('x'), -1)),
      ).toEqual('indent requires levels >= 0');
      expect(
        throwsRangeError(
          () => layoutDoc(
            text('x'),
            LayoutOptions(printWidth: 80, indentWidth: -1),
          ),
        ),
      ).toEqual('layoutDoc requires indentWidth >= 0');
      expect(
        throwsRangeError(
          () => layoutDoc(
            text('x'),
            LayoutOptions(printWidth: 80, lineHeight: -2),
          ),
        ),
      ).toEqual('layoutDoc requires lineHeight >= 0');
      expect(
        throwsRangeError(
          () => layoutDoc(text('x'), LayoutOptions(printWidth: -5)),
        ),
      ).toEqual('layoutDoc requires printWidth > 0');
      // Raw negative indent: fails loud instead of driving column
      // math negative (usize cannot express it).
      expect(
        throwsRangeError(
          () => layoutDoc(
            const DocIndent(levels: -1, content: DocText('x')),
            opts(80),
          ),
        ),
      ).toEqual('layoutDoc requires indent levels >= 0');
      return const Pass();
    })
    ..add('formatdoc/edge-scalar-widths', (_) {
      // Astral scalar: 1 cell (UTF-16 length would say 2).
      expect(treeWidth(text('\u{1F600}'), 80)).toEqual(1);
      // Combining mark: 2 scalars (chars().count counts it separately).
      expect(treeWidth(text('e\u{301}'), 80)).toEqual(2);
      // Fits boundary in scalar cells: 😀 + space + ab = 4 > 3.
      expect(
        render(group(concat([text('\u{1F600}'), line(), text('ab')])), 3),
      ).toEqual('\u{1F600}\nab');
      expect(
        render(group(concat([text('\u{1F600}'), line(), text('ab')])), 4),
      ).toEqual('\u{1F600} ab');
      return const Pass();
    })
    ..add('formatdoc/edge-blank-and-zero-shapes', (_) {
      // nil: one blank line, empty render.
      final empty = layoutDoc(nil(), opts(80));
      expect(empty.lines.length).toEqual(1);
      expect(empty.lines[0].spans.isEmpty).toBeTruthy();
      expect(empty.width).toEqual(0);
      expect(renderText(empty)).toEqual('');
      // Over-budget atoms stay whole (never "wrong", just wide).
      expect(render(text('abcdef'), 3)).toEqual('abcdef');
      expect(treeWidth(text('abcdef'), 3)).toEqual(6);
      // Zero indent width: indent adds no columns.
      expect(
        renderText(
          layoutDoc(
            concat([
              text('a'),
              indent(concat([hardline(), text('b')]), 1),
            ]),
            LayoutOptions(printWidth: 80, indentWidth: 0),
          ),
        ),
      ).toEqual('a\nb');
      // Zero line height: height collapses, lines intact.
      final flat = layoutDoc(
        concat([text('a'), hardline(), text('b')]),
        LayoutOptions(printWidth: 80, lineHeight: 0),
      );
      expect(flat.height).toEqual(0);
      expect(flat.lines.length).toEqual(2);
      return const Pass();
    })
    ..add('formatdoc/edge-raw-variant-power-use', (_) {
      // Raw DocText(""): pushText early-returns, no span emitted.
      final tree = layoutDoc(const DocText(''), opts(80));
      expect(tree.lines.length).toEqual(1);
      expect(tree.lines[0].spans.isEmpty).toBeTruthy();
      expect(renderText(tree)).toEqual('');
      // Raw DocText with newline: allowed by the constructor (the
      // crate's variant is public too); spans keep it verbatim.
      final raw = layoutDoc(const DocText('a\nb'), opts(80));
      expect(raw.lines.length).toEqual(1);
      expect(raw.lines[0].spans[0].text).toEqual('a\nb');
      // join with nil separator drops separators via concat.
      expect(render(join(nil(), [text('a'), text('b')]), 80)).toEqual('ab');
      // ifBreak with nil flat: "only when broken".
      expect(
        render(
          group(concat([text('aaaaa'), line(), ifBreak(text('!'), nil())])),
          5,
        ),
      ).toEqual('aaaaa\n!');
      return const Pass();
    })
    ..add('formatdoc/edge-constants-and-defaults', (_) {
      expect(version).toEqual('0.1.0');
      expect(defaultIndentWidth).toEqual(2);
      expect(defaultLineHeight).toEqual(1);
      expect(
        LayoutOptions.defaultOptions == LayoutOptions(printWidth: 80),
      ).toBeTruthy();
      expect(LayoutOptions(printWidth: 80).indentWidth).toEqual(2);
      expect(LayoutOptions(printWidth: 80).lineHeight).toEqual(1);
      expect(
        const DocAnnotationNull() == const DocAnnotationNull(),
      ).toBeTruthy();
      expect(
        const DocAnnotationBool(true) == const DocAnnotationInt(1),
      ).toBeFalsy();
      return const Pass();
    })
    ..add('formatdoc/edge-equality-torture', (_) {
      // Every ==: true case, wrong-type false, per-field false.
      // hashCode via Set membership; toString smoke per class.
      const s1 = DocAnnotationStr('a');
      expect((s1 == const DocAnnotationStr('a'))).toBeTruthy();
      expect((s1 == const DocAnnotationStr('b'))).toBeFalsy();
      expect((s1 == 'a')).toBeFalsy();
      expect(
        (const DocAnnotationInt(1) == const DocAnnotationInt(2)),
      ).toBeFalsy();
      expect(
        (const DocAnnotationInt(1) == const DocAnnotationInt(1)),
      ).toBeTruthy();
      expect(
        (const DocAnnotationBool(true) == const DocAnnotationBool(false)),
      ).toBeFalsy();
      expect(
        (const DocAnnotationBool(true) == const DocAnnotationBool(true)),
      ).toBeTruthy();
      expect((const DocAnnotationNull() == s1)).toBeFalsy();
      final annSet = <DocAnnotation>{s1};
      annSet.add(const DocAnnotationStr('a'));
      expect(annSet.length).toEqual(1);
      // Hash every annotation kind.
      final kinds = <DocAnnotation>{
        const DocAnnotationInt(1),
        const DocAnnotationBool(true),
        const DocAnnotationNull(),
      };
      expect(kinds.length).toEqual(3);

      const spanA = DocLayoutSpan(column: 0, text: 'x', annotations: [s1]);
      const spanB = DocLayoutSpan(column: 0, text: 'x', annotations: [s1]);
      expect((spanA == spanB)).toBeTruthy();
      expect(
        (spanA == const DocLayoutSpan(column: 1, text: 'x', annotations: [s1])),
      ).toBeFalsy();
      expect(
        (spanA == const DocLayoutSpan(column: 0, text: 'y', annotations: [s1])),
      ).toBeFalsy();
      expect(
        (spanA == const DocLayoutSpan(column: 0, text: 'x', annotations: [])),
      ).toBeFalsy();
      expect(
        (spanA ==
            const DocLayoutSpan(
              column: 0,
              text: 'x',
              annotations: [DocAnnotationStr('b')],
            )),
      ).toBeFalsy();
      expect((spanA == 'x')).toBeFalsy();
      final spanSet = <DocLayoutSpan>{spanA};
      spanSet.add(spanB);
      expect(spanSet.length).toEqual(1);

      const lineA = DocLayoutLine(
        row: 0,
        indentColumns: 0,
        width: 1,
        spans: [spanA],
      );
      const lineB = DocLayoutLine(
        row: 0,
        indentColumns: 0,
        width: 1,
        spans: [spanA],
      );
      expect((lineA == lineB)).toBeTruthy();
      expect(
        (lineA ==
            const DocLayoutLine(
              row: 1,
              indentColumns: 0,
              width: 1,
              spans: [spanA],
            )),
      ).toBeFalsy();
      expect(
        (lineA ==
            const DocLayoutLine(
              row: 0,
              indentColumns: 2,
              width: 1,
              spans: [spanA],
            )),
      ).toBeFalsy();
      expect(
        (lineA ==
            const DocLayoutLine(
              row: 0,
              indentColumns: 0,
              width: 2,
              spans: [spanA],
            )),
      ).toBeFalsy();
      expect(
        (lineA ==
            const DocLayoutLine(row: 0, indentColumns: 0, width: 1, spans: [])),
      ).toBeFalsy();
      expect((lineA == 0)).toBeFalsy();
      final lineSet = <DocLayoutLine>{lineA};
      lineSet.add(lineB);
      expect(lineSet.length).toEqual(1);

      final treeA = layoutDoc(text('x'), opts(80));
      final treeB = layoutDoc(text('x'), opts(80));
      expect((treeA == treeB)).toBeTruthy();
      expect((treeA == layoutDoc(text('y'), opts(80)))).toBeFalsy();
      expect((treeA == layoutDoc(text('x'), opts(81)))).toBeFalsy();
      expect((treeA == layoutDoc(text('xx'), opts(80)))).toBeFalsy();
      expect(
        (treeA == layoutDoc(concat([text('x'), hardline()]), opts(80))),
      ).toBeFalsy();
      expect(
        (treeA ==
            layoutDoc(
              text('x'),
              LayoutOptions(printWidth: 80, indentWidth: 4),
            )),
      ).toBeFalsy();
      expect(
        (treeA ==
            layoutDoc(text('x'), LayoutOptions(printWidth: 80, lineHeight: 2))),
      ).toBeFalsy();
      expect((treeA == 'x')).toBeFalsy();
      final treeSet = <DocLayoutTree>{treeA};
      treeSet.add(treeB);
      expect(treeSet.length).toEqual(1);

      expect(
        (opts(80) == LayoutOptions(printWidth: 81, indentWidth: 2)),
      ).toBeFalsy();
      expect(
        (opts(80) ==
            LayoutOptions(printWidth: 80, indentWidth: 4, lineHeight: 1)),
      ).toBeFalsy();
      expect(
        (opts(80) ==
            LayoutOptions(printWidth: 80, indentWidth: 2, lineHeight: 2)),
      ).toBeFalsy();
      expect((opts(80) == 80)).toBeFalsy();
      final optsSet = <LayoutOptions>{opts(80)};
      optsSet.add(opts(80));
      expect(optsSet.length).toEqual(1);

      // toString smoke per class (pins shape, covers lines).
      expect(s1.toString()).toEqual('DocAnnotation.str(a)');
      expect(
        const DocAnnotationInt(3).toString(),
      ).toEqual('DocAnnotation.int(3)');
      expect(
        const DocAnnotationBool(false).toString(),
      ).toEqual('DocAnnotation.bool(false)');
      expect(
        const DocAnnotationNull().toString(),
      ).toEqual('DocAnnotation.null()');
      expect(spanA.toString().contains('column: 0')).toBeTruthy();
      expect(lineA.toString().contains('row: 0')).toBeTruthy();
      expect(treeA.toString().contains('printWidth: 80')).toBeTruthy();
      expect(opts(80).toString().contains('printWidth: 80')).toBeTruthy();
      return const Pass();
    })
    ..add('formatdoc/edge-annotate-around-and-inside-group', (_) {
      // The fits lookahead descends THROUGH annotations inside the
      // group; layout is unaffected either way.
      const ann = DocAnnotationStr('g');
      final doc = annotate(
        ann,
        group(concat([text('aaaaa'), line(), text('bbbbb')])),
      );
      expect(render(doc, 80)).toEqual('aaaaa bbbbb');
      expect(render(doc, 5)).toEqual('aaaaa\nbbbbb');
      final tree = layoutDoc(doc, opts(80));
      expect(tree.lines[0].spans[0].annotations.length).toEqual(1);
      expect(tree.lines[0].spans[0].annotations[0] == ann).toBeTruthy();
      // Annotate INSIDE the group: the flat-lookahead passes through
      // the annotation node on its way to the line.
      final inner = group(
        concat([text('aaaaa'), annotate(ann, line()), text('bbbbb')]),
      );
      expect(render(inner, 80)).toEqual('aaaaa bbbbb');
      expect(render(inner, 5)).toEqual('aaaaa\nbbbbb');
      return const Pass();
    })
    ..add('formatdoc/edge-hand-built-tree-gap-fill', (_) {
      // layoutDoc never emits gapped spans (they are contiguous by
      // construction), but renderText gap-fills hand-built trees:
      // public constructors, documented robustness.
      const tree = DocLayoutTree(
        printWidth: 80,
        indentWidth: 2,
        lineHeight: 1,
        width: 6,
        height: 1,
        lines: [
          DocLayoutLine(
            row: 0,
            indentColumns: 0,
            width: 6,
            spans: [DocLayoutSpan(column: 5, text: 'x', annotations: [])],
          ),
        ],
      );
      expect(renderText(tree)).toEqual('     x');
      // Negative positions fail loud (usize cannot express them).
      const badIndent = DocLayoutTree(
        printWidth: 80,
        indentWidth: 2,
        lineHeight: 1,
        width: 1,
        height: 1,
        lines: [
          DocLayoutLine(
            row: 0,
            indentColumns: -1,
            width: 1,
            spans: [DocLayoutSpan(column: 0, text: 'x', annotations: [])],
          ),
        ],
      );
      expect(
        throwsRangeError(() => renderText(badIndent)),
      ).toEqual('renderText requires indentColumns >= 0');
      const badColumn = DocLayoutTree(
        printWidth: 80,
        indentWidth: 2,
        lineHeight: 1,
        width: 1,
        height: 1,
        lines: [
          DocLayoutLine(
            row: 0,
            indentColumns: 0,
            width: 1,
            spans: [DocLayoutSpan(column: -2, text: 'x', annotations: [])],
          ),
        ],
      );
      expect(
        throwsRangeError(() => renderText(badColumn)),
      ).toEqual('renderText requires span column >= 0');
      return const Pass();
    })
    ..add('formatdoc/edge-split-surrogate-pair-coalesces-clean', (_) {
      // A surrogate pair split across two pushes (reachable via public
      // text(): Dart strings can hold lone halves, Rust &str cannot).
      // The buffered coalescing pins the self-consistent shape: one
      // span, no gap-fill phantom space (the naive per-push rescan
      // emitted a phantom space here and contradicted its own columns).
      const high = '\uD83D';
      const low = '\uDE00';
      final doc = concat([text(high), text(low), text('x')]);
      expect(render(doc, 80)).toEqual('\u{1F600}x');
      final tree = layoutDoc(doc, opts(80));
      expect(tree.lines.length).toEqual(1);
      final spans = tree.lines[0].spans;
      expect(spans.length).toEqual(1);
      expect(spans[0].column).toEqual(0);
      expect(tree.lines[0].width).toEqual(tree.width);
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}

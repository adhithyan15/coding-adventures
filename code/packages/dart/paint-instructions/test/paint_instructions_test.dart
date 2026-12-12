/// Tests for coding_adventures_paint_instructions.
///
/// Coverage goal: >= 90% of all reachable lines.
///
/// Test groups:
///   - PathCommand construction and equality
///   - PaintRect construction, defaults, equality
///   - PaintPath construction, defaults, equality
///   - PaintScene construction
///   - createScene helper defaults
///   - paintRect helper defaults
///   - paintPath helper defaults
///   - parseColorRGBA8: happy paths (all four formats)
///   - parseColorRGBA8: error paths
///   - Sealed class exhaustiveness (switch expression)
import 'dart:io';

import 'package:coding_adventures_paint_instructions/coding_adventures_paint_instructions.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

// Deliberately exercises every permitted subtype with no wildcard/else
// branch: adding an eighth subtype to PaintInstruction should make this
// fail to compile (exhaustiveness check), not fail silently at runtime
// -- that's the whole point of a sealed class.
String _kindOf(PaintInstruction instr) => switch (instr) {
      PaintRect() => 'rect',
      PaintPath() => 'path',
      PaintLine() => 'line',
      PaintGlyphRun() => 'glyph_run',
      PaintGroup() => 'group',
      PaintClip() => 'clip',
      PaintLayer() => 'layer',
    };

Future<void> main(List<String> args) async {
  final triangle = [
    PathCommand.moveTo(0, 0),
    PathCommand.lineTo(50, 100),
    PathCommand.lineTo(100, 0),
    PathCommand.close(),
  ];

  final suite = Suite()
    // =========================================================================
    // PathCommand
    // =========================================================================
    ..add('path-command/move-to-kind', (ctx) {
      final cmd = PathCommand.moveTo(10.0, 20.0);
      expect(cmd.kind).toBe('move_to');
      return const Pass();
    })
    ..add('path-command/move-to-coords', (ctx) {
      final cmd = PathCommand.moveTo(3.5, 7.25);
      expect(cmd.x).toBe(3.5);
      expect(cmd.y).toBe(7.25);
      return const Pass();
    })
    ..add('path-command/move-to-equal', (ctx) {
      final a = PathCommand.moveTo(1.0, 2.0);
      final b = PathCommand.moveTo(1.0, 2.0);
      expect(a == b).toBeTruthy();
      return const Pass();
    })
    ..add('path-command/move-to-not-equal', (ctx) {
      final a = PathCommand.moveTo(1.0, 2.0);
      final b = PathCommand.moveTo(1.0, 3.0);
      expect(a == b).toBeFalsy();
      return const Pass();
    })
    ..add('path-command/move-to-hash-code', (ctx) {
      final a = PathCommand.moveTo(5.0, 5.0);
      final b = PathCommand.moveTo(5.0, 5.0);
      expect(a.hashCode).toBe(b.hashCode);
      return const Pass();
    })
    ..add('path-command/move-to-to-string', (ctx) {
      final cmd = PathCommand.moveTo(10.0, 20.0);
      expect(cmd.toString()).toContain('10');
      expect(cmd.toString()).toContain('20');
      return const Pass();
    })
    ..add('path-command/line-to-kind', (ctx) {
      final cmd = PathCommand.lineTo(50.0, 60.0);
      expect(cmd.kind).toBe('line_to');
      return const Pass();
    })
    ..add('path-command/line-to-coords', (ctx) {
      final cmd = PathCommand.lineTo(100.0, 200.0);
      expect(cmd.x).toBe(100.0);
      expect(cmd.y).toBe(200.0);
      return const Pass();
    })
    ..add('path-command/line-to-equal', (ctx) {
      final a = PathCommand.lineTo(4.0, 8.0);
      final b = PathCommand.lineTo(4.0, 8.0);
      expect(a == b).toBeTruthy();
      return const Pass();
    })
    ..add('path-command/line-to-not-equal', (ctx) {
      final a = PathCommand.lineTo(4.0, 8.0);
      final b = PathCommand.lineTo(4.0, 9.0);
      expect(a == b).toBeFalsy();
      return const Pass();
    })
    ..add('path-command/line-to-hash-code', (ctx) {
      final a = PathCommand.lineTo(3.0, 3.0);
      final b = PathCommand.lineTo(3.0, 3.0);
      expect(a.hashCode).toBe(b.hashCode);
      return const Pass();
    })
    ..add('path-command/close-kind', (ctx) {
      final cmd = PathCommand.close();
      expect(cmd.kind).toBe('close');
      return const Pass();
    })
    ..add('path-command/close-coords-zero', (ctx) {
      final cmd = PathCommand.close();
      expect(cmd.x).toBe(0.0);
      expect(cmd.y).toBe(0.0);
      return const Pass();
    })
    ..add('path-command/close-equal', (ctx) {
      expect(PathCommand.close() == PathCommand.close()).toBeTruthy();
      return const Pass();
    })
    ..add('path-command/close-not-equal-move-to', (ctx) {
      expect(PathCommand.close() == PathCommand.moveTo(0, 0)).toBeFalsy();
      return const Pass();
    })
    ..add('path-command/close-to-string', (ctx) {
      expect(PathCommand.close().toString()).toContain('Close');
      return const Pass();
    })
    ..add('path-command/move-to-not-equal-line-to', (ctx) {
      expect(PathCommand.moveTo(0, 0) == PathCommand.lineTo(0, 0)).toBeFalsy();
      return const Pass();
    })
    // =========================================================================
    // PaintRect
    // =========================================================================
    ..add('paint-rect/creates-with-explicit-values', (ctx) {
      final r = paintRect(x: 5, y: 10, width: 20, height: 30, fill: '#ff0000');
      expect(r.x).toBe(5);
      expect(r.y).toBe(10);
      expect(r.width).toBe(20);
      expect(r.height).toBe(30);
      expect(r.fill).toBe('#ff0000');
      return const Pass();
    })
    ..add('paint-rect/fill-defaults-when-omitted', (ctx) {
      final r = paintRect(x: 0, y: 0, width: 1, height: 1);
      expect(r.fill).toBe('#000000');
      return const Pass();
    })
    ..add('paint-rect/fill-defaults-when-empty', (ctx) {
      final r = paintRect(x: 0, y: 0, width: 1, height: 1, fill: '');
      expect(r.fill).toBe('#000000');
      return const Pass();
    })
    ..add('paint-rect/metadata-defaults-to-empty', (ctx) {
      final r = paintRect(x: 0, y: 0, width: 1, height: 1);
      expect(r.metadata).toHaveLength(0);
      return const Pass();
    })
    ..add('paint-rect/metadata-preserved', (ctx) {
      final r = paintRect(
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        metadata: {'role': 'finder', 'row': 0},
      );
      expect(r.metadata['role']).toBe('finder');
      return const Pass();
    })
    ..add('paint-rect/instruction-kind-is-rect', (ctx) {
      final r = paintRect(x: 0, y: 0, width: 1, height: 1);
      expect(r.instructionKind).toBe('rect');
      return const Pass();
    })
    ..add('paint-rect/equality-same-params', (ctx) {
      final a = paintRect(x: 1, y: 2, width: 3, height: 4, fill: '#abc');
      final b = paintRect(x: 1, y: 2, width: 3, height: 4, fill: '#abc');
      expect(a == b).toBeTruthy();
      return const Pass();
    })
    ..add('paint-rect/equality-different-x', (ctx) {
      final a = paintRect(x: 1, y: 2, width: 3, height: 4);
      final b = paintRect(x: 2, y: 2, width: 3, height: 4);
      expect(a == b).toBeFalsy();
      return const Pass();
    })
    ..add('paint-rect/hash-code-matches', (ctx) {
      final a = paintRect(x: 5, y: 6, width: 7, height: 8, fill: '#abc');
      final b = paintRect(x: 5, y: 6, width: 7, height: 8, fill: '#abc');
      expect(a.hashCode).toBe(b.hashCode);
      return const Pass();
    })
    ..add('paint-rect/to-string-contains-position', (ctx) {
      final r = paintRect(x: 3, y: 4, width: 5, height: 6);
      expect(r.toString()).toContain('3');
      expect(r.toString()).toContain('4');
      return const Pass();
    })
    // =========================================================================
    // PaintPath
    // =========================================================================
    ..add('paint-path/creates-with-supplied-commands', (ctx) {
      final p = paintPath(commands: triangle, fill: '#ff0000');
      expect(p.commands).toHaveLength(4);
      expect(p.fill).toBe('#ff0000');
      return const Pass();
    })
    ..add('paint-path/fill-defaults-when-omitted', (ctx) {
      final p = paintPath(commands: triangle);
      expect(p.fill).toBe('#000000');
      return const Pass();
    })
    ..add('paint-path/fill-defaults-when-empty', (ctx) {
      final p = paintPath(commands: triangle, fill: '');
      expect(p.fill).toBe('#000000');
      return const Pass();
    })
    ..add('paint-path/metadata-defaults-to-empty', (ctx) {
      final p = paintPath(commands: triangle);
      expect(p.metadata).toHaveLength(0);
      return const Pass();
    })
    ..add('paint-path/instruction-kind-is-path', (ctx) {
      final p = paintPath(commands: triangle);
      expect(p.instructionKind).toBe('path');
      return const Pass();
    })
    ..add('paint-path/equality-same-commands-and-fill', (ctx) {
      final a = paintPath(commands: triangle, fill: '#123456');
      final b = paintPath(commands: triangle, fill: '#123456');
      expect(a == b).toBeTruthy();
      return const Pass();
    })
    ..add('paint-path/equality-different-fill', (ctx) {
      final a = paintPath(commands: triangle, fill: '#000000');
      final b = paintPath(commands: triangle, fill: '#ffffff');
      expect(a == b).toBeFalsy();
      return const Pass();
    })
    ..add('paint-path/equality-extra-command', (ctx) {
      final cmdsA = [...triangle];
      final cmdsB = [...triangle, PathCommand.close()];
      final a = paintPath(commands: cmdsA);
      final b = paintPath(commands: cmdsB);
      expect(a == b).toBeFalsy();
      return const Pass();
    })
    ..add('paint-path/hash-code-matches', (ctx) {
      final a = paintPath(commands: triangle, fill: '#aabbcc');
      final b = paintPath(commands: triangle, fill: '#aabbcc');
      expect(a.hashCode).toBe(b.hashCode);
      return const Pass();
    })
    ..add('paint-path/to-string-mentions-command-count', (ctx) {
      final p = paintPath(commands: triangle);
      expect(p.toString()).toContain('4');
      return const Pass();
    })
    // =========================================================================
    // PaintScene / createScene
    // =========================================================================
    ..add('create-scene/creates-with-supplied-values', (ctx) {
      final instr = [paintRect(x: 0, y: 0, width: 10, height: 10)];
      final scene = createScene(
        width: 100,
        height: 200,
        background: '#aabbcc',
        instructions: instr,
      );
      expect(scene.width).toBe(100);
      expect(scene.height).toBe(200);
      expect(scene.background).toBe('#aabbcc');
      expect(scene.instructions).toHaveLength(1);
      return const Pass();
    })
    ..add('create-scene/background-defaults-to-white', (ctx) {
      final scene = createScene(width: 10, height: 10, instructions: []);
      expect(scene.background).toBe('#ffffff');
      return const Pass();
    })
    ..add('create-scene/background-defaults-when-empty', (ctx) {
      final scene = createScene(
        width: 10,
        height: 10,
        instructions: [],
        background: '',
      );
      expect(scene.background).toBe('#ffffff');
      return const Pass();
    })
    ..add('create-scene/metadata-defaults-to-empty', (ctx) {
      final scene = createScene(width: 10, height: 10, instructions: []);
      expect(scene.metadata).toHaveLength(0);
      return const Pass();
    })
    ..add('create-scene/metadata-preserved', (ctx) {
      final scene = createScene(
        width: 10,
        height: 10,
        instructions: [],
        metadata: {'source': 'qr-code'},
      );
      expect(scene.metadata['source']).toBe('qr-code');
      return const Pass();
    })
    ..add('create-scene/instructions-list-preserved-in-order', (ctx) {
      final r1 = paintRect(x: 0, y: 0, width: 5, height: 5, fill: '#ff0000');
      final r2 = paintRect(x: 5, y: 5, width: 5, height: 5, fill: '#0000ff');
      final scene = createScene(width: 20, height: 20, instructions: [r1, r2]);
      expect(scene.instructions[0] == r1).toBeTruthy();
      expect(scene.instructions[1] == r2).toBeTruthy();
      return const Pass();
    })
    ..add('create-scene/to-string-mentions-dimensions', (ctx) {
      final scene = createScene(width: 210, height: 210, instructions: []);
      expect(scene.toString()).toContain('210');
      return const Pass();
    })
    // =========================================================================
    // parseColorRGBA8 — happy paths
    // =========================================================================
    ..add('parse-color-rgba8/rrggbb-red', (ctx) {
      final c = parseColorRGBA8('#ff0000');
      expect(c == PaintColorRGBA8(r: 255, g: 0, b: 0, a: 255)).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/rrggbb-green', (ctx) {
      final c = parseColorRGBA8('#00ff00');
      expect(c == PaintColorRGBA8(r: 0, g: 255, b: 0, a: 255)).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/rrggbb-blue', (ctx) {
      final c = parseColorRGBA8('#0000ff');
      expect(c == PaintColorRGBA8(r: 0, g: 0, b: 255, a: 255)).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/rrggbb-white-alpha-255', (ctx) {
      final c = parseColorRGBA8('#ffffff');
      expect(c.a).toBe(255);
      return const Pass();
    })
    ..add('parse-color-rgba8/rrggbb-black', (ctx) {
      final c = parseColorRGBA8('#000000');
      expect(c == PaintColorRGBA8(r: 0, g: 0, b: 0, a: 255)).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/rrggbb-uppercase-accepted', (ctx) {
      final c = parseColorRGBA8('#FF0000');
      expect(c.r).toBe(255);
      return const Pass();
    })
    ..add('parse-color-rgba8/rrggbb-mixed-case-accepted', (ctx) {
      final c = parseColorRGBA8('#fF00Ff');
      expect(c.r).toBe(255);
      expect(c.g).toBe(0);
      expect(c.b).toBe(255);
      return const Pass();
    })
    ..add('parse-color-rgba8/rrggbbaa-semi-transparent-blue', (ctx) {
      final c = parseColorRGBA8('#0000ff80');
      expect(c.r).toBe(0);
      expect(c.g).toBe(0);
      expect(c.b).toBe(255);
      expect(c.a).toBe(128);
      return const Pass();
    })
    ..add('parse-color-rgba8/rrggbbaa-fully-transparent', (ctx) {
      final c = parseColorRGBA8('#00000000');
      expect(c.a).toBe(0);
      return const Pass();
    })
    ..add('parse-color-rgba8/rrggbbaa-fully-opaque', (ctx) {
      final c = parseColorRGBA8('#ffffffff');
      expect(c == PaintColorRGBA8(r: 255, g: 255, b: 255, a: 255)).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/rgb-red-shorthand', (ctx) {
      final c = parseColorRGBA8('#f00');
      expect(c == PaintColorRGBA8(r: 255, g: 0, b: 0, a: 255)).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/rgb-white-shorthand', (ctx) {
      final c = parseColorRGBA8('#fff');
      expect(c == PaintColorRGBA8(r: 255, g: 255, b: 255, a: 255)).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/rgb-black-shorthand', (ctx) {
      final c = parseColorRGBA8('#000');
      expect(c == PaintColorRGBA8(r: 0, g: 0, b: 0, a: 255)).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/rgb-abc-shorthand', (ctx) {
      final c = parseColorRGBA8('#abc');
      expect(c.r).toBe(0xAA);
      expect(c.g).toBe(0xBB);
      expect(c.b).toBe(0xCC);
      expect(c.a).toBe(255);
      return const Pass();
    })
    ..add('parse-color-rgba8/rgba-f00f-shorthand', (ctx) {
      final c = parseColorRGBA8('#f00f');
      expect(c == PaintColorRGBA8(r: 255, g: 0, b: 0, a: 255)).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/rgba-0008-shorthand', (ctx) {
      final c = parseColorRGBA8('#0008');
      expect(c.r).toBe(0);
      expect(c.a).toBe(0x88);
      return const Pass();
    })
    ..add('parse-color-rgba8/whitespace-trimmed', (ctx) {
      final c = parseColorRGBA8('  #ff0000  ');
      expect(c.r).toBe(255);
      return const Pass();
    })
    ..add('parse-color-rgba8/equality-same-rgba', (ctx) {
      final a = PaintColorRGBA8(r: 10, g: 20, b: 30, a: 255);
      final b = PaintColorRGBA8(r: 10, g: 20, b: 30, a: 255);
      expect(a == b).toBeTruthy();
      return const Pass();
    })
    ..add('parse-color-rgba8/equality-different-alpha', (ctx) {
      final a = PaintColorRGBA8(r: 0, g: 0, b: 0, a: 255);
      final b = PaintColorRGBA8(r: 0, g: 0, b: 0, a: 0);
      expect(a == b).toBeFalsy();
      return const Pass();
    })
    ..add('parse-color-rgba8/hash-code-matches', (ctx) {
      final a = PaintColorRGBA8(r: 1, g: 2, b: 3, a: 4);
      final b = PaintColorRGBA8(r: 1, g: 2, b: 3, a: 4);
      expect(a.hashCode).toBe(b.hashCode);
      return const Pass();
    })
    ..add('parse-color-rgba8/to-string-contains-channels', (ctx) {
      final c = PaintColorRGBA8(r: 255, g: 0, b: 0, a: 128);
      expect(c.toString()).toContain('255');
      expect(c.toString()).toContain('128');
      return const Pass();
    })
    // =========================================================================
    // parseColorRGBA8 — error paths
    // =========================================================================
    ..add('parse-color-rgba8/throws-when-missing-hash', (ctx) {
      _expectThrows<FormatException>(() => parseColorRGBA8('ff0000'));
      return const Pass();
    })
    ..add('parse-color-rgba8/throws-for-5-digit-hex', (ctx) {
      _expectThrows<FormatException>(() => parseColorRGBA8('#12345'));
      return const Pass();
    })
    ..add('parse-color-rgba8/throws-for-7-digit-hex', (ctx) {
      _expectThrows<FormatException>(() => parseColorRGBA8('#1234567'));
      return const Pass();
    })
    ..add('parse-color-rgba8/throws-for-invalid-hex-digits', (ctx) {
      _expectThrows<FormatException>(() => parseColorRGBA8('#zzzzzz'));
      return const Pass();
    })
    ..add('parse-color-rgba8/throws-for-empty-string', (ctx) {
      _expectThrows<FormatException>(() => parseColorRGBA8(''));
      return const Pass();
    })
    ..add('parse-color-rgba8/throws-for-just-hash', (ctx) {
      _expectThrows<FormatException>(() => parseColorRGBA8('#'));
      return const Pass();
    })
    // =========================================================================
    // Sealed class switch exhaustiveness
    // =========================================================================
    ..add('sealed-switch/paint-rect', (ctx) {
      final instr = paintRect(x: 0, y: 0, width: 1, height: 1);
      expect(_kindOf(instr)).toBe('rect');
      return const Pass();
    })
    ..add('sealed-switch/paint-path', (ctx) {
      final instr = paintPath(commands: [PathCommand.close()]);
      expect(_kindOf(instr)).toBe('path');
      return const Pass();
    })
    ..add('sealed-switch/paint-line', (ctx) {
      final instr = paintLine(
        x1: 0,
        y1: 0,
        x2: 1,
        y2: 1,
        stroke: '#000',
        strokeWidth: 1,
      );
      expect(_kindOf(instr)).toBe('line');
      return const Pass();
    })
    ..add('sealed-switch/paint-glyph-run', (ctx) {
      final instr = paintGlyphRun(
        glyphs: const [],
        fontRef: 'font',
        fontSize: 1,
        fill: '#000',
      );
      expect(_kindOf(instr)).toBe('glyph_run');
      return const Pass();
    })
    ..add('sealed-switch/paint-group', (ctx) {
      final instr = paintGroup(children: const []);
      expect(_kindOf(instr)).toBe('group');
      return const Pass();
    })
    ..add('sealed-switch/paint-clip', (ctx) {
      final instr = paintClip(
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        children: const [],
      );
      expect(_kindOf(instr)).toBe('clip');
      return const Pass();
    })
    ..add('sealed-switch/paint-layer', (ctx) {
      final instr = paintLayer(children: const []);
      expect(_kindOf(instr)).toBe('layer');
      return const Pass();
    })
    // =========================================================================
    // PaintRect stroke (P2D02 extension)
    // =========================================================================
    ..add('paint-rect-stroke/defaults-to-empty-and-zero', (ctx) {
      const r = PaintRect(
        x: 0,
        y: 0,
        width: 10,
        height: 10,
        fill: '#000',
        metadata: {},
      );
      expect(r.stroke).toBe('');
      expect(r.strokeWidth).toBe(0.0);
      return const Pass();
    })
    ..add('paint-rect-stroke/stored-when-provided', (ctx) {
      const r = PaintRect(
        x: 0,
        y: 0,
        width: 10,
        height: 10,
        fill: '',
        metadata: {},
        stroke: '#000000',
        strokeWidth: 1.5,
      );
      expect(r.stroke).toBe('#000000');
      expect(r.strokeWidth).toBe(1.5);
      return const Pass();
    })
    // =========================================================================
    // Transform2D
    // =========================================================================
    ..add('transform-2d/identity-reports-is-identity-true', (ctx) {
      expect(Transform2D.identity.isIdentity).toBeTruthy();
      return const Pass();
    })
    ..add('transform-2d/non-identity-reports-is-identity-false', (ctx) {
      const t = Transform2D(a: 2, b: 0, c: 0, d: 1, e: 0, f: 0);
      expect(t.isIdentity).toBeFalsy();
      return const Pass();
    })
    // =========================================================================
    // PaintGlyphPlacement, PaintLine, PaintGlyphRun, PaintGroup, PaintClip, PaintLayer, version
    // =========================================================================
    ..add('paint-glyph-placement/stores-glyph-id-x-y', (ctx) {
      const p = PaintGlyphPlacement(glyphId: 104, x: 8, y: 16);
      expect(p.glyphId).toBe(104);
      expect(p.x).toBe(8.0);
      expect(p.y).toBe(16.0);
      return const Pass();
    })
    ..add('paint-line/stores-endpoints-stroke-and-stroke-width', (ctx) {
      final line = paintLine(
        x1: 0,
        y1: 0,
        x2: 10,
        y2: 20,
        stroke: '#000000',
        strokeWidth: 1,
      );
      expect(line.x1).toBe(0.0);
      expect(line.y1).toBe(0.0);
      expect(line.x2).toBe(10.0);
      expect(line.y2).toBe(20.0);
      expect(line.stroke).toBe('#000000');
      expect(line.strokeWidth).toBe(1.0);
      return const Pass();
    })
    ..add('paint-glyph-run/stores-glyphs-font-ref-size-fill', (ctx) {
      final run = paintGlyphRun(
        glyphs: const [
          PaintGlyphPlacement(glyphId: 104, x: 0, y: 0),
          PaintGlyphPlacement(glyphId: 105, x: 8, y: 0),
        ],
        fontRef: 'terminal-mono',
        fontSize: 16,
        fill: '#000000',
      );
      expect(run.glyphs.length).toBe(2);
      expect(run.fontRef).toBe('terminal-mono');
      expect(run.fontSize).toBe(16.0);
      expect(run.fill).toBe('#000000');
      return const Pass();
    })
    ..add('paint-group/no-transform-and-no-opacity-by-default', (ctx) {
      final group = paintGroup(children: const []);
      expect(group.transform).toBeNull();
      expect(group.opacity).toBeNull();
      return const Pass();
    })
    ..add('paint-group/preserves-children-in-order', (ctx) {
      final rect = paintRect(x: 0, y: 0, width: 1, height: 1);
      final group = paintGroup(children: [rect]);
      expect(group.children.length).toBe(1);
      expect(group.children[0]).toBe(rect);
      return const Pass();
    })
    ..add('paint-group/explicit-transform-and-opacity-stored', (ctx) {
      const group = PaintGroup(
        children: [],
        transform: Transform2D(a: 2, b: 0, c: 0, d: 2, e: 0, f: 0),
        opacity: 0.5,
      );
      expect(group.transform!.a).toBe(2.0);
      expect(group.opacity).toBe(0.5);
      return const Pass();
    })
    ..add('paint-clip/stores-clip-bounds-and-children', (ctx) {
      final glyph = paintGlyphRun(
        glyphs: const [PaintGlyphPlacement(glyphId: 97, x: 0, y: 0)],
        fontRef: 'font',
        fontSize: 1,
        fill: '#000',
      );
      final clip = paintClip(
        x: 0,
        y: 0,
        width: 8,
        height: 16,
        children: [glyph],
      );
      expect(clip.x).toBe(0.0);
      expect(clip.y).toBe(0.0);
      expect(clip.width).toBe(8.0);
      expect(clip.height).toBe(16.0);
      expect(clip.children.length).toBe(1);
      return const Pass();
    })
    ..add('paint-layer/defaults-no-filters-blend-opacity-transform', (ctx) {
      final layer = paintLayer(children: const []);
      expect(layer.hasFilters).toBeFalsy();
      expect(layer.blendMode).toBeNull();
      expect(layer.opacity).toBeNull();
      expect(layer.transform).toBeNull();
      return const Pass();
    })
    ..add('paint-layer/has-filters-can-be-set-explicitly', (ctx) {
      const layer = PaintLayer(children: [], hasFilters: true);
      expect(layer.hasFilters).toBeTruthy();
      return const Pass();
    })
    ..add('version/constant-is-non-empty-semver-string', (ctx) {
      expect(version).not.toBe('');
      expect(version).toContain('.');
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

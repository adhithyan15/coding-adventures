/// Unit tests for `coding_adventures_intel8008assembler`: the 40 Rust
/// tests mirrored through the public `assemble` (private-function tests
/// as behavioral adaptations), an every-mnemonic encode table, unicode
/// edge pins, quirk pins, and the documented bignum divergence.
/// Error expectations are exact strings (all oracle-verified).
library;

import 'dart:io';

import 'package:coding_adventures_intel8008assembler/intel8008assembler.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Runs [fn] and returns the [AssemblerError] message it must throw.
String throwsMessage(void Function() fn) {
  try {
    fn();
  } on AssemblerError catch (e) {
    return e.message;
  }
  throw StateError('expected AssemblerError');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    // ---- A. Full-assembler direct ports ----
    ..add('intel8008assembler/minimal-halt', (_) {
      expect(assemble('    ORG 0x0000\n_start:\n    HLT\n')).toEqual([0xFF]);
      return const Pass();
    })
    ..add('intel8008assembler/mvi-b-then-halt', (_) {
      expect(
        assemble('    ORG 0x0000\n_start:\n    MVI  B, 0\n    HLT\n'),
      ).toEqual([0x06, 0x00, 0xFF]);
      return const Pass();
    })
    ..add('intel8008assembler/forward-label-reference', (_) {
      final src =
          '    ORG 0x0000\n'
          '_start:\n'
          '    JMP loop_end\n'
          'loop_end:\n'
          '    HLT\n';
      expect(assemble(src)).toEqual([0x7C, 0x03, 0x00, 0xFF]);
      return const Pass();
    })
    ..add('intel8008assembler/cal-and-ret', (_) {
      final src =
          '    ORG 0x0000\n'
          '_start:\n'
          '    CAL _fn_main\n'
          '    HLT\n'
          '_fn_main:\n'
          '    MVI  D, 42\n'
          '    MOV  A, D\n'
          '    RFC\n';
      final b = assemble(src);
      expect(b.sublist(0, 3)).toEqual([0x7E, 0x04, 0x00]);
      expect(b[3]).toEqual(0xFF);
      expect(b.sublist(4, 6)).toEqual([0x16, 0x2A]);
      expect(b[6]).toEqual(0x7A);
      expect(b[7]).toEqual(0x03);
      return const Pass();
    })
    ..add('intel8008assembler/loop-with-jtz', (_) {
      final src =
          '    ORG 0x0000\n'
          '_start:\n'
          '    MVI  B, 5\n'
          'loop:\n'
          '    DCR  B\n'
          '    JTZ  done\n'
          '    JMP  loop\n'
          'done:\n'
          '    HLT\n';
      final b = assemble(src);
      expect(b.isNotEmpty).toBeTruthy();
      expect(b.last).toEqual(0xFF);
      return const Pass();
    })
    ..add('intel8008assembler/org-padding', (_) {
      final src =
          '    ORG 0x0000\n'
          '    MVI  B, 1\n'
          '    ORG 0x0005\n'
          '    HLT\n';
      final b = assemble(src);
      expect(b.sublist(0, 2)).toEqual([0x06, 0x01]);
      expect(b.sublist(2, 5)).toEqual([0xFF, 0xFF, 0xFF]);
      expect(b[5]).toEqual(0xFF);
      return const Pass();
    })
    ..add('intel8008assembler/error-unknown-mnemonic', (_) {
      expect(() => assemble('    BOGUS\n')).toThrow(AssemblerError);
      expect(
        throwsMessage(() => assemble('    BOGUS\n')),
      ).toEqual('Unknown mnemonic: "BOGUS"');
      return const Pass();
    })
    ..add('intel8008assembler/error-undefined-label', (_) {
      expect(
        () => assemble('    JMP undefined_label\n'),
      ).toThrow(AssemblerError);
      expect(
        throwsMessage(() => assemble('    JMP undefined_label\n')),
      ).toEqual('Undefined label: "undefined_label"');
      return const Pass();
    })
    ..add('intel8008assembler/error-imm-out-of-range', (_) {
      expect(() => assemble('    MVI B, 256\n')).toThrow(AssemblerError);
      expect(throwsMessage(() => assemble('    MVI B, 256\n'))).toEqual(
        'MVI immediate value 256 (0x100) is out of range [0, 255] '
        '(0x0..0xFF)',
      );
      return const Pass();
    })
    ..add('intel8008assembler/dollar-sign-resolves-to-pc', (_) {
      expect(
        assemble('    ORG 0x0000\n    JMP \$\n'),
      ).toEqual([0x7C, 0x00, 0x00]);
      return const Pass();
    })
    ..add('intel8008assembler/error-display-and-api-shapes', (_) {
      expect(
        const AssemblerError('test error').toString(),
      ).toEqual('test error');
      expect(const Intel8008Assembler().assemble('HLT\n')).toEqual([0xFF]);
      return const Pass();
    })
    // ---- B. Encode adaptations: one-line assembles ----
    ..add('intel8008assembler/encode-hlt', (_) {
      expect(assemble('HLT\n')).toEqual([0xFF]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-rfc-and-ret-share-opcode', (_) {
      expect(assemble('RFC\n')).toEqual([0x03]);
      expect(assemble('RET\n')).toEqual([0x03]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-mvi-b-42', (_) {
      expect(assemble('MVI B, 42\n')).toEqual([0x06, 0x2A]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-mvi-h-hex-32', (_) {
      expect(assemble('MVI  H,  0x20\n')).toEqual([0x26, 0x20]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-mov-a-b', (_) {
      expect(assemble('MOV A, B\n')).toEqual([0x78]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-add-c', (_) {
      expect(assemble('ADD C\n')).toEqual([0x81]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-jmp-label', (_) {
      expect(assemble('JMP 0x000A\n')).toEqual([0x7C, 0x0A, 0x00]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-cal-label', (_) {
      expect(assemble('CAL 0x0100\n')).toEqual([0x7E, 0x00, 0x01]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-jtz-resolved', (_) {
      expect(
        assemble('ORG 0x10\nloop_end:\nJTZ loop_end\n'),
      ).toEqual([...List.filled(16, 0xFF), 0x4C, 0x10, 0x00]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-adi-immediate', (_) {
      expect(assemble('ADI 5\n')).toEqual([0xC4, 0x05]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-in-port-2', (_) {
      expect(assemble('IN 2\n')).toEqual([0x41 | (2 << 3)]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-out-port-17', (_) {
      expect(assemble('OUT 17\n')).toEqual([17 << 1]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-inr-d', (_) {
      expect(assemble('INR D\n')).toEqual([0x10]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-dcr-c', (_) {
      expect(assemble('DCR C\n')).toEqual([0x09]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-rst-3', (_) {
      expect(assemble('RST 3\n')).toEqual([(3 << 3) | 0x05]);
      return const Pass();
    })
    ..add('intel8008assembler/encode-hi-lo-operands', (_) {
      final b = assemble(
        'ORG 0x2000\ncounter:\nMVI H, hi(counter)\nMVI L, lo(counter)\n',
      );
      expect(b.sublist(0x2000)).toEqual([0x26, 0x20, 0x2E, 0x00]);
      return const Pass();
    })
    // ---- C. Size adaptations: label address pins instruction size ----
    ..add('intel8008assembler/size-one-byte-group', (_) {
      const cases = [
        'RFC', 'RET', 'RTC', 'RFZ', 'RTZ', 'RFS', 'RTS', 'RFP', 'RTP',
        'RLC', 'RRC', 'RAL', 'RAR', 'HLT', // fixed
        'ADD B', 'ADC B', 'SUB B', 'SBB B', 'ANA B', 'XRA B', 'ORA B',
        'CMP B', // ALU register
        'MOV A, B', 'INR B', 'DCR B', 'IN 0', 'OUT 17', 'RST 0',
      ];
      for (final line in cases) {
        final b = assemble('ORG 0\n$line\nlab:\nJMP lab\n');
        expect(b.length).toEqual(4);
        expect(b.sublist(1)).toEqual([0x7C, 0x01, 0x00]);
      }
      return const Pass();
    })
    ..add('intel8008assembler/size-two-byte-group', (_) {
      const cases = [
        'MVI B, 0',
        'ADI 0',
        'ACI 0',
        'SUI 0',
        'SBI 0',
        'ANI 0',
        'XRI 0',
        'ORI 0',
        'CPI 0',
      ];
      for (final line in cases) {
        final b = assemble('ORG 0\n$line\nlab:\nJMP lab\n');
        expect(b.length).toEqual(5);
        expect(b.sublist(2)).toEqual([0x7C, 0x02, 0x00]);
      }
      return const Pass();
    })
    ..add('intel8008assembler/size-three-byte-group', (_) {
      const cases = [
        'JMP 0',
        'CAL 0',
        'JFC 0',
        'JTC 0',
        'JFZ 0',
        'JTZ 0',
        'JFS 0',
        'JTS 0',
        'JFP 0',
        'JTP 0',
        'CFC 0',
        'CTC 0',
        'CFZ 0',
        'CTZ 0',
        'CFS 0',
        'CTS 0',
        'CFP 0',
        'CTP 0',
      ];
      for (final line in cases) {
        final b = assemble('ORG 0\n$line\nlab:\nJMP lab\n');
        expect(b.length).toEqual(6);
        expect(b.sublist(3)).toEqual([0x7C, 0x03, 0x00]);
      }
      return const Pass();
    })
    ..add('intel8008assembler/size-org-is-zero', (_) {
      expect(
        assemble('ORG 0x10\nlab:\nJMP lab\n'),
      ).toEqual([...List.filled(16, 0xFF), 0x7C, 0x10, 0x00]);
      return const Pass();
    })
    ..add('intel8008assembler/error-org-address-range', (_) {
      // Oracle-verified: the address renders in hex even for decimal input.
      expect(throwsMessage(() => assemble('ORG 0x4000\nHLT\n'))).toEqual(
        'ORG address 0x4000 exceeds Intel 8008 address space (max 0x3FFF)',
      );
      expect(throwsMessage(() => assemble('ORG 16384\nHLT\n'))).toEqual(
        'ORG address 0x4000 exceeds Intel 8008 address space (max 0x3FFF)',
      );
      expect(
        throwsMessage(() => assemble('ORG\nHLT\n')),
      ).toEqual('ORG requires an address operand');
      // Boundary: max address itself assembles (pads to 0x3FFF, then HLT
      // which this crate encodes as 0xFF, pinned by encode-hlt).
      final edge = assemble('ORG 0x3FFF\nHLT\n');
      expect(edge.length).toEqual(0x4000);
      expect(edge.last).toEqual(0xFF);
      return const Pass();
    })
    ..add('intel8008assembler/size-unknown-mnemonic-errors', (_) {
      expect(
        throwsMessage(() => assemble('BOGUS\n')),
      ).toEqual('Unknown mnemonic: "BOGUS"');
      return const Pass();
    })
    // ---- D. Lexer adaptations: observable behavior ----
    ..add('intel8008assembler/lex-blank-line', (_) {
      expect(assemble('')).toEqual([]);
      expect(assemble('   \n')).toEqual([]);
      return const Pass();
    })
    ..add('intel8008assembler/lex-comment-only-line', (_) {
      expect(assemble('; this is a comment\n')).toEqual([]);
      return const Pass();
    })
    ..add('intel8008assembler/lex-label-only-line', (_) {
      expect(assemble('loop_0_start:\nHLT\n')).toEqual([0xFF]);
      expect(
        assemble('JMP loop_0_start\nloop_0_start:\nHLT\n'),
      ).toEqual([0x7C, 0x03, 0x00, 0xFF]);
      return const Pass();
    })
    ..add('intel8008assembler/lex-label-with-instruction', (_) {
      expect(
        assemble('_start:  MVI  B, 42\nHLT\n'),
      ).toEqual([0x06, 0x2A, 0xFF]);
      return const Pass();
    })
    ..add('intel8008assembler/lex-instruction-no-label', (_) {
      expect(assemble('    MOV  A, B\n')).toEqual([0x78]);
      return const Pass();
    })
    ..add('intel8008assembler/lex-hi-lo-preserved', (_) {
      expect(
        assemble('counter:\n    MVI  H, hi(counter)\n'),
      ).toEqual([0x26, 0x00]);
      return const Pass();
    })
    ..add('intel8008assembler/lex-comment-stripped', (_) {
      expect(assemble('    HLT  ; halt the processor\n')).toEqual([0xFF]);
      return const Pass();
    })
    // ---- E. Every mnemonic encodes (oracle-verified vectors) ----
    ..add('intel8008assembler/every-mnemonic-encodes', (_) {
      const vectors = [
        ('RLC\n', [0x02]),
        ('RRC\n', [0x0A]),
        ('RAL\n', [0x12]),
        ('RAR\n', [0x1A]),
        ('RFC\n', [0x03]),
        ('RET\n', [0x03]),
        ('RTC\n', [0x07]),
        ('RFZ\n', [0x0B]),
        ('RTZ\n', [0x0F]),
        ('RFS\n', [0x13]),
        ('RTS\n', [0x17]),
        ('RFP\n', [0x1B]),
        ('RTP\n', [0x1F]),
        ('HLT\n', [0xFF]),
        ('MOV A, B\n', [0x78]),
        ('MVI B, 0\n', [0x06, 0x00]),
        ('INR B\n', [0x00]),
        ('DCR B\n', [0x01]),
        ('RST 0\n', [0x05]),
        ('ADD B\n', [0x80]),
        ('ADC B\n', [0x88]),
        ('SUB B\n', [0x90]),
        ('SBB B\n', [0x98]),
        ('ANA B\n', [0xA0]),
        ('XRA B\n', [0xA8]),
        ('ORA B\n', [0xB0]),
        ('CMP B\n', [0xB8]),
        ('ADI 0\n', [0xC4, 0x00]),
        ('ACI 0\n', [0xCC, 0x00]),
        ('SUI 0\n', [0xD4, 0x00]),
        ('SBI 0\n', [0xDC, 0x00]),
        ('ANI 0\n', [0xE4, 0x00]),
        ('XRI 0\n', [0xEC, 0x00]),
        ('ORI 0\n', [0xF4, 0x00]),
        ('CPI 0\n', [0xFC, 0x00]),
        ('IN 0\n', [0x41]),
        ('OUT 17\n', [0x22]),
        ('JMP 0x100\n', [0x7C, 0x00, 0x01]),
        ('CAL 0x100\n', [0x7E, 0x00, 0x01]),
        ('JFC 0x100\n', [0x40, 0x00, 0x01]),
        ('JTC 0x100\n', [0x44, 0x00, 0x01]),
        ('JFZ 0x100\n', [0x48, 0x00, 0x01]),
        ('JTZ 0x100\n', [0x4C, 0x00, 0x01]),
        ('JFS 0x100\n', [0x50, 0x00, 0x01]),
        ('JTS 0x100\n', [0x54, 0x00, 0x01]),
        ('JFP 0x100\n', [0x58, 0x00, 0x01]),
        ('JTP 0x100\n', [0x5C, 0x00, 0x01]),
        ('CFC 0x100\n', [0x42, 0x00, 0x01]),
        ('CTC 0x100\n', [0x46, 0x00, 0x01]),
        ('CFZ 0x100\n', [0x4A, 0x00, 0x01]),
        ('CTZ 0x100\n', [0x4E, 0x00, 0x01]),
        ('CFS 0x100\n', [0x52, 0x00, 0x01]),
        ('CTS 0x100\n', [0x56, 0x00, 0x01]),
        ('CFP 0x100\n', [0x5A, 0x00, 0x01]),
        ('CTP 0x100\n', [0x5E, 0x00, 0x01]),
      ];
      expect(vectors.length).toEqual(55);
      for (final (src, bytes) in vectors) {
        expect(assemble(src)).toEqual(bytes);
      }
      return const Pass();
    })
    // ---- F. Unicode edges (all oracle-verified unless noted) ----
    ..add('intel8008assembler/unicode-sharp-s-uppercases', (_) {
      expect(
        throwsMessage(() => assemble('ß\n')),
      ).toEqual('Unknown mnemonic: "SS"');
      return const Pass();
    })
    ..add('intel8008assembler/unicode-turkish-i-breaks-hi', (_) {
      expect(
        throwsMessage(() => assemble('MVI B, Hİ(x)\n')),
      ).toEqual('Undefined label: "Hİ(x)"');
      return const Pass();
    })
    ..add('intel8008assembler/unicode-del-renders-in-message', (_) {
      expect(
        throwsMessage(() => assemble('H\x7FLT\n')),
      ).toEqual(r'Unknown mnemonic: "H\u{7f}LT"');
      return const Pass();
    })
    ..add('intel8008assembler/unicode-label-resolves', (_) {
      expect(
        assemble('café:\nJMP café\nHLT\n'),
      ).toEqual([0x7C, 0x00, 0x00, 0xFF]);
      expect(
        assemble('\u{10000}:\nJMP \u{10000}\nHLT\n'),
      ).toEqual([0x7C, 0x00, 0x00, 0xFF]);
      return const Pass();
    })
    ..add('intel8008assembler/unicode-fmt-and-feff-not-trimmed', (_) {
      expect(
        throwsMessage(() => assemble('\u200BHLT\n')),
      ).toEqual(r'Unknown mnemonic: "\u{200b}HLT"');
      expect(
        throwsMessage(() => assemble('\uFEFFHLT\n')),
      ).toEqual(r'Unknown mnemonic: "\u{feff}HLT"');
      return const Pass();
    })
    ..add('intel8008assembler/unicode-nul-renders-in-message', (_) {
      expect(
        throwsMessage(() => assemble('HLT\x00\n')),
      ).toEqual(r'Unknown mnemonic: "HLT\0"');
      expect(
        throwsMessage(() => assemble('MVI B, \x00\n')),
      ).toEqual(r'Undefined label: "\0"');
      return const Pass();
    })
    ..add('intel8008assembler/unicode-lone-surrogates-pass-through', (_) {
      // Dart-only (unrepresentable in Rust): lone surrogates are not
      // identifier characters and render raw in messages.
      expect(
        throwsMessage(() => assemble('HLT\uD800\n')),
      ).toEqual('Unknown mnemonic: "HLT\uD800"');
      expect(
        throwsMessage(() => assemble('\uD800:\nHLT\n')),
      ).toEqual('Unknown mnemonic: "\uD800:"');
      expect(
        throwsMessage(() => assemble('MVI B, \uD800\n')),
      ).toEqual('Undefined label: "\uD800"');
      return const Pass();
    })
    ..add('intel8008assembler/unicode-fullwidth-register-invalid', (_) {
      expect(throwsMessage(() => assemble('MOV \uFF4D, B\n'))).toEqual(
        'Invalid 8008 register: "\uFF2D". '
        'Valid registers: A, B, C, D, E, H, L, M',
      );
      return const Pass();
    })
    ..add('intel8008assembler/unicode-register-message-uppercases', (_) {
      expect(throwsMessage(() => assemble('MOV Q, B\n'))).toEqual(
        'Invalid 8008 register: "Q". '
        'Valid registers: A, B, C, D, E, H, L, M',
      );
      return const Pass();
    })
    ..add('intel8008assembler/unicode-quote-rendering-in-list', (_) {
      expect(
        throwsMessage(() => assemble('HLT "a", \'b\'\n')),
      ).toEqual('HLT expects 0 operand(s), got 2: ["\\"a\\"", "\'b\'"]');
      return const Pass();
    })
    // ---- G. Assembler quirks (all oracle-verified) ----
    ..add('intel8008assembler/quirk-org-backward-appends', (_) {
      // Code over docs: backward ORG moves PC back but output keeps
      // growing (no truncation).
      expect(
        assemble('ORG 0x10\nHLT\nORG 0x05\nHLT\n'),
      ).toEqual(List.filled(18, 0xFF));
      return const Pass();
    })
    ..add('intel8008assembler/quirk-org-takes-first-operand', (_) {
      expect(
        assemble('ORG 0x10, 0x20\nHLT\n'),
      ).toEqual([...List.filled(16, 0xFF), 0xFF]);
      expect(
        throwsMessage(() => assemble('ORG\n')),
      ).toEqual('ORG requires an address operand');
      return const Pass();
    })
    ..add('intel8008assembler/quirk-duplicate-label-last-wins', (_) {
      expect(assemble('dup:\ndup:\nHLT\n')).toEqual([0xFF]);
      expect(
        assemble('JMP dup\ndup:\nHLT\ndup:\nHLT\n'),
      ).toEqual([0x7C, 0x04, 0x00, 0xFF, 0xFF]);
      return const Pass();
    })
    ..add('intel8008assembler/quirk-hi-lo-head-case-insensitive', (_) {
      expect(assemble('lab:\nMVI B, HI(lab)\n')).toEqual([0x06, 0x00]);
      expect(assemble('lab:\nMVI B, Hi(lab)\n')).toEqual([0x06, 0x00]);
      expect(
        throwsMessage(() => assemble('MVI B, hix)\n')),
      ).toEqual('Undefined label: "hix)"');
      return const Pass();
    })
    ..add('intel8008assembler/quirk-registers-case-and-space', (_) {
      expect(assemble('MOV b, c\n')).toEqual([0x41]);
      expect(assemble('MOV  B ,  C \n')).toEqual([0x41]);
      return const Pass();
    })
    ..add('intel8008assembler/quirk-port-and-address-edges', (_) {
      expect(assemble('IN 7\n')).toEqual([0x41 | (7 << 3)]);
      expect(
        throwsMessage(() => assemble('IN 8\n')),
      ).toEqual('IN port value 8 (0x8) is out of range [0, 7] (0x0..0x7)');
      expect(assemble('OUT 23\n')).toEqual([23 << 1]);
      expect(
        throwsMessage(() => assemble('OUT 24\n')),
      ).toEqual('OUT port value 24 (0x18) is out of range [0, 23] (0x0..0x17)');
      expect(assemble('RST 7\n')).toEqual([(7 << 3) | 0x05]);
      expect(
        throwsMessage(() => assemble('RST 8\n')),
      ).toEqual('RST n value 8 (0x8) is out of range [0, 7] (0x0..0x7)');
      expect(assemble('JMP 0x3FFF\n')).toEqual([0x7C, 0xFF, 0x3F]);
      expect(throwsMessage(() => assemble('JMP 0x4000\n'))).toEqual(
        'JMP address value 16384 (0x4000) is out of range [0, 16383] '
        '(0x0..0x3FFF)',
      );
      return const Pass();
    })
    ..add('intel8008assembler/quirk-number-grammars', (_) {
      // The oracle rejects '+5' as an undefined label: no sign prefix is
      // stripped before the numeric check.
      expect(
        throwsMessage(() => assemble('MVI B, +5\n')),
      ).toEqual('Undefined label: "+5"');
      expect(
        throwsMessage(() => assemble('MVI B, 0x\n')),
      ).toEqual('Invalid hex literal: "0x"');
      expect(
        throwsMessage(() => assemble('MVI B, 0X\n')),
      ).toEqual('Invalid hex literal: "0X"');
      expect(
        throwsMessage(() => assemble('MVI B, +FF\n')),
      ).toEqual('Undefined label: "+FF"');
      expect(
        throwsMessage(() => assemble('MVI B, 1_0\n')),
      ).toEqual('Invalid numeric literal: "1_0"');
      expect(
        throwsMessage(() => assemble('MVI B, 0x1_0\n')),
      ).toEqual('Invalid hex literal: "0x1_0"');
      expect(
        throwsMessage(() => assemble('MVI B, -0\n')),
      ).toEqual('Invalid numeric literal: "-0"');
      expect(
        throwsMessage(() => assemble('MVI B, FF\n')),
      ).toEqual('Undefined label: "FF"');
      return const Pass();
    })
    ..add('intel8008assembler/quirk-cr-splits-mnemonic-not-lines', (_) {
      expect(
        throwsMessage(() => assemble('HLT\rMVI B, 1\n')),
      ).toEqual('HLT expects 0 operand(s), got 2: ["MVI B", "1"]');
      expect(
        throwsMessage(() => assemble('a\rb\nHLT\n')),
      ).toEqual('Unknown mnemonic: "A"');
      return const Pass();
    })
    // ---- H. Documented divergence: 64-bit literal range ----
    ..add('intel8008assembler/divergence-bignum-literals', (_) {
      // Representability-first: Dart ints are 64-bit signed, so literals
      // in (2^63, 2^64) fail here with an invalid-literal error where
      // the crate parses them and fails later with a range error.
      expect(
        throwsMessage(() => assemble('MVI B, 9223372036854775808\n')),
      ).toEqual('Invalid numeric literal: "9223372036854775808"');
      expect(
        throwsMessage(() => assemble('MVI B, 0xFFFFFFFFFFFFFFFF\n')),
      ).toEqual('Invalid hex literal: "0xFFFFFFFFFFFFFFFF"');
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}

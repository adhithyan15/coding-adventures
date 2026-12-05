/// Property tests for the irc-proto lane over the in-lane `pbt`
/// package: canonical round-trips, the param cap, and determinism.
/// Fixed seeds.
library;

import 'dart:convert';

import 'package:coding_adventures_irc_proto/irc_proto.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _words = ['a', 'bb', '#chan', 'x', 'NICK', '0', '*', 'z9'];

/// A canonical message: middles have no spaces/leading colons, so the
/// wire form re-parses exactly.
Gen<Message> canonicalMessage() => Gen((rng) {
      final n = rng.bounded(6);
      final params = <String>[];
      for (var i = 0; i < n; i++) {
        var w = _words[rng.bounded(_words.length)];
        if (i == n - 1 && rng.bounded(2) == 0) {
          w = '$w ${words(rng)}';
        }
        params.add(w);
      }
      return Message(
        prefix: rng.bounded(2) == 0 ? null : 'srv${rng.bounded(3)}',
        command: ['NICK', 'PRIVMSG', 'PING', '001'][rng.bounded(4)],
        params: params,
      );
    });

String words(SplitMix64 rng) => _words[rng.bounded(_words.length)];

void main() {
  group('properties', () {
    test('canonical messages round-trip', () {
      check(
        'round-trip',
        checkProperty<Message>(
          BigInt.from(1601),
          PbtOptions(numTests: 300, seed: BigInt.from(1601)),
          (rng) => canonicalMessage().sample(rng),
          (msg) {
            final wire = utf8.decode(serialize(msg));
            if (!wire.endsWith('\r\n')) return false;
            final back = parse(wire.substring(0, wire.length - 2));
            return back == msg;
          },
        ),
      );
    });

    test('parsed params never exceed fifteen', () {
      check(
        'param-cap',
        checkProperty<BigInt>(
          BigInt.from(1602),
          PbtOptions(numTests: 200, seed: BigInt.from(1602)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(40)).sample(rng),
          (n) {
            final line = 'CMD ${List.filled(n.toInt(), 'x').join(' ')}';
            return parse(line).params.length <= 15;
          },
        ),
      );
    });

    test('parse is deterministic', () {
      check(
        'parse-det',
        checkProperty<Message>(
          BigInt.from(1603),
          PbtOptions(numTests: 200, seed: BigInt.from(1603)),
          (rng) => canonicalMessage().sample(rng),
          (msg) {
            final wire = utf8.decode(serialize(msg));
            final line = wire.substring(0, wire.length - 2);
            return parse(line) == parse(line);
          },
        ),
      );
    });

    test('serialize always terminates lines', () {
      check(
        'wire-shape',
        checkProperty<Message>(
          BigInt.from(1604),
          PbtOptions(numTests: 200, seed: BigInt.from(1604)),
          (rng) => canonicalMessage().sample(rng),
          (msg) {
            final wire = utf8.decode(serialize(msg));
            if (!wire.endsWith('\r\n')) return false;
            // Exactly one CRLF, at the end (canonical params carry
            // no CR/LF of their own).
            final body = wire.substring(0, wire.length - 2);
            return !body.contains('\r') && !body.contains('\n');
          },
        ),
      );
    });
  });
}

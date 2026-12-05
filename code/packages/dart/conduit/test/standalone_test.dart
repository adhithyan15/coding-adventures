import 'dart:io';

import 'package:coding_adventures_conduit/conduit.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  try {
    parseArgs(args);
  } on UsageException {
    final code = await runMain(Suite(), args);
    await stdout.flush();
    await stderr.flush();
    exit(code);
  }

  Object? caughtError;
  StackTrace? caughtTrace;
  int? statusCode;
  String? body;

  final server = Application()
      .get('/', (req) => Response.text('hello from dart'))
      .bind('127.0.0.1', 0);

  final client = HttpClient();
  try {
    server.serveBackground();
    await Future.delayed(const Duration(milliseconds: 100));

    final port = server.localPort;
    final req = await client.get('127.0.0.1', port, '/');
    final resp = await req.close();
    statusCode = resp.statusCode;
    body = await resp.transform(systemEncoding.decoder).join();
  } catch (err, st) {
    caughtError = err;
    caughtTrace = st;
  } finally {
    client.close(force: true);
    server.dispose();
  }

  final suite = Suite()
    ..add('standalone/native_callable_isolate_local', (ctx) {
      if (caughtError != null) {
        Error.throwWithStackTrace(caughtError, caughtTrace!);
      }
      expect(statusCode).toBe(200);
      expect(body).toBe('hello from dart');
      return const Pass();
    });

  final code = await runMain(suite, args);
  await stdout.flush();
  await stderr.flush();
  exit(code);
}

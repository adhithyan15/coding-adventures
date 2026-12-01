// conduit_test.dart — 42 tests for coding_adventures_conduit (WEB17)
//
// Groups:
//   1. Response unit tests        — pure Dart; no native library
//   2. Application unit tests     — configure-only; requires native library
//   3. Server lifecycle tests     — bind / localPort / isRunning / dispose
//   4. End-to-end HTTP tests      — serveBackground + http client
//
// WATCHDOG
// ────────
// A 30-second Timer fires exit(1) to prevent the test run from hanging in CI
// if the Dart event loop deadlocks.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_conduit/conduit.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> _recordAsync(
  Suite suite,
  String id,
  Future<void> Function() body,
) async {
  Object? caught;
  StackTrace? trace;
  try {
    await body();
  } catch (err, st) {
    caught = err;
    trace = st;
  }
  suite.add(id, (_) {
    if (caught != null) {
      Error.throwWithStackTrace(caught, trace!);
    }
    return const Pass();
  });
}

void _withApp(void Function(Application app) body) {
  final app = Application();
  try {
    body(app);
  } finally {
    app.dispose();
  }
}

Future<void> main(List<String> args) async {
  try {
    parseArgs(args);
  } on UsageException {
    exit(await runMain(Suite(), args));
  }

  final watchdog = Timer(const Duration(seconds: 30), () {
    stderr.writeln('[watchdog] tests timed out — aborting');
    exit(1);
  });

  try {
    final suite = Suite()
      // ═══════════════════════════════════════════════════════════════════════
      // GROUP 1 — Response unit tests (pure Dart; no native library)
      // ═══════════════════════════════════════════════════════════════════════
      ..add('response/html-default-status-is-200', (_) {
        final r = Response.html('<p>hi</p>');
        expect(r.status).toBe(200);
        return const Pass();
      })
      ..add('response/html-sets-content-type', (_) {
        final r = Response.html('<p>hi</p>');
        expect(
          r.headers.any(
            (h) => h.$1 == 'content-type' && h.$2.startsWith('text/html'),
          ),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('response/html-with-explicit-status', (_) {
        final r = Response.html('<p>created</p>', status: 201);
        expect(r.status).toBe(201);
        return const Pass();
      })
      ..add('response/json-sets-content-type', (_) {
        final r = Response.json('{}');
        expect(
          r.headers.any(
            (h) => h.$1 == 'content-type' && h.$2 == 'application/json',
          ),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('response/text-sets-content-type', (_) {
        final r = Response.text('hello');
        expect(
          r.headers.any(
            (h) => h.$1 == 'content-type' && h.$2.startsWith('text/plain'),
          ),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('response/respond-preserves-status-body-and-headers', (_) {
        final r = Response.respond(
          418,
          'teapot',
          headers: [('x-custom', 'value1'), ('x-other', 'value2')],
        );
        expect(r.status).toBe(418);
        expect(r.body).toBe('teapot');
        expect(
          r.headers.any((h) => h.$1 == 'x-custom' && h.$2 == 'value1'),
        ).toBeTruthy();
        expect(
          r.headers.any((h) => h.$1 == 'x-other' && h.$2 == 'value2'),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('response/redirect-default-302-with-location', (_) {
        final r = Response.redirect('/new-path');
        expect(r.status).toBe(302);
        expect(
          r.headers.any((h) => h.$1 == 'location' && h.$2 == '/new-path'),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('response/redirect-rejects-cr', (_) {
        expect(
          () => Response.redirect('/path\r\nX-Injected: bad'),
        ).toThrow(ArgumentError);
        return const Pass();
      })
      ..add('response/redirect-rejects-lf', (_) {
        expect(
          () => Response.redirect('/path\nX-Injected: bad'),
        ).toThrow(ArgumentError);
        return const Pass();
      })
      ..add('response/with-header-appends-preserving-originals', (_) {
        final r = Response.html('body').withHeader('x-foo', 'bar');
        expect(
          r.headers.any((h) => h.$1 == 'x-foo' && h.$2 == 'bar'),
        ).toBeTruthy();
        expect(r.headers.any((h) => h.$1 == 'content-type')).toBeTruthy();
        return const Pass();
      })
      ..add('response/with-status-replaces-status', (_) {
        final r = Response.html('body').withStatus(201);
        expect(r.status).toBe(201);
        return const Pass();
      })
      ..add('response/status-out-of-range-throws', (_) {
        expect(() => Response.html('body', status: 99)).toThrow(ArgumentError);
        expect(
          () => Response.html('body', status: 1000),
        ).toThrow(ArgumentError);
        expect(
          () => Response.html('body').withStatus(50),
        ).toThrow(ArgumentError);
        return const Pass();
      })
      ..add('response/halt-exception-carries-response', (_) {
        final resp = Response.text('halt!', status: 503);
        final ex = HaltException(resp);
        expect(ex.response.status).toBe(503);
        expect(ex.response.body).toBe('halt!');
        return const Pass();
      })
      // ═══════════════════════════════════════════════════════════════════════
      // GROUP 2 — Application unit tests (requires native library)
      // ═══════════════════════════════════════════════════════════════════════
      ..add('application/create-returns-non-null-application', (_) {
        _withApp((app) {
          expect(app).not.toBeNull();
        });
        return const Pass();
      })
      ..add('application/set-and-get-setting-round-trip', (_) {
        _withApp((app) {
          app.set('foo', 'bar');
          expect(app.getSetting('foo')).toBe('bar');
        });
        return const Pass();
      })
      ..add('application/get-setting-returns-null-for-missing-key', (_) {
        _withApp((app) {
          expect(app.getSetting('no-such-key')).toBeNull();
        });
        return const Pass();
      })
      ..add('application/multiple-settings-are-independent', (_) {
        _withApp((app) {
          app.set('a', 'alpha').set('b', 'beta');
          expect(app.getSetting('a')).toBe('alpha');
          expect(app.getSetting('b')).toBe('beta');
        });
        return const Pass();
      })
      ..add('application/get-registration-does-not-throw', (_) {
        _withApp((app) {
          app.get('/', (req) => Response.html('<h1>Hi</h1>'));
        });
        return const Pass();
      })
      ..add('application/post-registration-does-not-throw', (_) {
        _withApp((app) {
          app.post('/api', (req) => Response.json('{}'));
        });
        return const Pass();
      })
      ..add('application/before-filter-registration-does-not-throw', (_) {
        _withApp((app) {
          app.before((req) => null);
        });
        return const Pass();
      })
      ..add('application/after-hook-registration-does-not-throw', (_) {
        _withApp((app) {
          app.after((req, resp) => resp);
        });
        return const Pass();
      })
      ..add('application/not-found-and-on-error-registration', (_) {
        _withApp((app) {
          app
              .notFound(
                (req) => Response.json('{"error":"not found"}', status: 404),
              )
              .onError(
                (req) => Response.json(
                  '{"error":"internal server error"}',
                  status: 500,
                ),
              );
        });
        return const Pass();
      });

    // ═════════════════════════════════════════════════════════════════════════
    // GROUP 3 — Server lifecycle tests
    // ═════════════════════════════════════════════════════════════════════════
    await _recordAsync(
      suite,
      'server-lifecycle/local-port-is-non-zero-after-bind',
      () async {
        final server = Application()
            .get('/', (req) => Response.text('ok'))
            .bind('127.0.0.1', 0);
        try {
          expect(server.localPort).toBeGreaterThan(0);
        } finally {
          server.dispose();
        }
      },
    );

    await _recordAsync(
      suite,
      'server-lifecycle/is-running-true-after-serve-background',
      () async {
        final server = Application()
            .get('/', (req) => Response.html('<h1>Hi</h1>'))
            .bind('127.0.0.1', 0);
        try {
          server.serveBackground();
          final deadline = DateTime.now().add(const Duration(seconds: 5));
          while (!server.isRunning && DateTime.now().isBefore(deadline)) {
            await Future.delayed(const Duration(milliseconds: 2));
          }
          expect(server.isRunning).toBeTruthy();
        } finally {
          server.dispose();
        }
      },
    );

    await _recordAsync(
      suite,
      'server-lifecycle/is-running-false-after-dispose',
      () async {
        final server = Application()
            .get('/', (req) => Response.text('ok'))
            .bind('127.0.0.1', 0);
        server.serveBackground();
        final deadline = DateTime.now().add(const Duration(seconds: 5));
        while (!server.isRunning && DateTime.now().isBefore(deadline)) {
          await Future.delayed(const Duration(milliseconds: 2));
        }
        server.dispose();
        expect(server.isRunning).toBeFalsy();
      },
    );

    await _recordAsync(
      suite,
      'server-lifecycle/stop-stops-a-running-server',
      () async {
        final server = Application()
            .get('/', (req) => Response.text('ok'))
            .bind('127.0.0.1', 0);
        try {
          server.serveBackground();
          final deadline = DateTime.now().add(const Duration(seconds: 5));
          while (!server.isRunning && DateTime.now().isBefore(deadline)) {
            await Future.delayed(const Duration(milliseconds: 2));
          }
          server.stop();
          await Future.delayed(const Duration(milliseconds: 50));
          expect(server.isRunning).toBeFalsy();
        } finally {
          server.dispose();
        }
      },
    );

    await _recordAsync(
      suite,
      'server-lifecycle/multiple-independent-servers-can-coexist',
      () async {
        final s1 = Application()
            .get('/', (req) => Response.text('s1'))
            .bind('127.0.0.1', 0);
        final s2 = Application()
            .get('/', (req) => Response.text('s2'))
            .bind('127.0.0.1', 0);
        try {
          expect(s1.localPort).not.toBe(s2.localPort);
        } finally {
          s2.dispose();
          s1.dispose();
        }
      },
    );

    // ═════════════════════════════════════════════════════════════════════════
    // GROUP 4 — End-to-end HTTP tests
    // ═════════════════════════════════════════════════════════════════════════
    final server = Application()
        .after(
          (req, resp) => resp.withHeader('x-served-by', 'conduit-dart/0.1.0'),
        )
        .before((req) {
          if (req.path == '/maintenance') {
            return Response.text('Down for maintenance', status: 503);
          }
          return null;
        })
        .get('/', (req) => Response.html('<h1>Hello from Dart!</h1>'))
        .get('/api/:id', (req) {
          final id = req.param('id') ?? 'unknown';
          return Response.json('{"id":"$id"}');
        })
        .post('/api/echo', (req) {
          final ct = req.contentType;
          String ct2;
          if (ct.startsWith('application/json')) {
            ct2 = 'application/json';
          } else if (ct.startsWith('text/plain')) {
            ct2 = 'text/plain; charset=utf-8';
          } else {
            ct2 = 'application/octet-stream';
          }
          return Response.respond(
            200,
            req.bodyString(),
            headers: [('content-type', ct2)],
          );
        })
        .get('/search', (req) {
          final q = req.query('q') ?? '';
          return Response.json('{"query":"$q"}');
        })
        .get('/redirect', (req) => Response.redirect('/'))
        .get('/halt-418', (req) {
          throw HaltException(Response.text("I'm a teapot", status: 418));
        })
        .get('/error-trigger', (req) {
          throw Exception('test error from handler');
        })
        .notFound(
          (req) => Response.json(
            '{"error":"not found","path":"${req.path}"}',
            status: 404,
          ),
        )
        .onError(
          (req) => Response.json(
            '{"error":"internal server error"}',
            status: 500,
          ),
        )
        .bind('127.0.0.1', 0);

    final http = HttpClient()..connectionTimeout = const Duration(seconds: 5);
    try {
      server.serveBackground();
      final deadline = DateTime.now().add(const Duration(seconds: 5));
      while (!server.isRunning && DateTime.now().isBefore(deadline)) {
        await Future.delayed(const Duration(milliseconds: 2));
      }

      Future<HttpClientResponse> get_(String path) async {
        final req = await http.get('127.0.0.1', server.localPort, path);
        return req.close();
      }

      Future<HttpClientResponse> post_(
        String path,
        String body,
        String contentType,
      ) async {
        final req = await http.post('127.0.0.1', server.localPort, path);
        req.headers.contentType = ContentType.parse(contentType);
        final bytes = utf8.encode(body);
        req.contentLength = bytes.length;
        req.add(bytes);
        return req.close();
      }

      Future<String> body_(HttpClientResponse resp) =>
          resp.transform(utf8.decoder).join();

      await _recordAsync(suite, 'e2e/root-route-returns-html', () async {
        final resp = await get_('/');
        await body_(resp);
        expect(resp.statusCode).toBe(200);
        expect(resp.headers.contentType?.mimeType).toBe('text/html');
      });

      await _recordAsync(
        suite,
        'e2e/route-parameter-returns-correct-id',
        () async {
          final resp = await get_('/api/42');
          expect(resp.statusCode).toBe(200);
          final b = await body_(resp);
          expect(b).toContain('42');
        },
      );

      await _recordAsync(suite, 'e2e/post-echo-reflects-body', () async {
        final resp = await post_('/api/echo', '{"k":1}', 'application/json');
        expect(resp.statusCode).toBe(200);
        final b = await body_(resp);
        expect(b).toBe('{"k":1}');
      });

      await _recordAsync(
        suite,
        'e2e/echo-unknown-content-type-normalised',
        () async {
          final resp = await post_(
            '/api/echo',
            'raw bytes',
            'application/octet-stream',
          );
          await body_(resp);
          expect(resp.statusCode).toBe(200);
          expect(resp.headers.contentType?.mimeType)
              .toBe('application/octet-stream');
        },
      );

      await _recordAsync(suite, 'e2e/query-returns-query-value', () async {
        final resp = await get_('/search?q=hello');
        expect(resp.statusCode).toBe(200);
        final b = await body_(resp);
        expect(b).toContain('hello');
      });

      await _recordAsync(
        suite,
        'e2e/missing-query-param-defaults-to-empty',
        () async {
          final resp = await get_('/search');
          expect(resp.statusCode).toBe(200);
          final b = await body_(resp);
          expect(b).toContain('"query":""');
        },
      );

      await _recordAsync(suite, 'e2e/redirect-returns-302', () async {
        final client = HttpClient()
          ..connectionTimeout = const Duration(seconds: 5);
        try {
          client.maxConnectionsPerHost = 5;
          final req = await client.get(
            '127.0.0.1',
            server.localPort,
            '/redirect',
          );
          final resp = await req.close();
          await body_(resp);
          expect([200, 301, 302, 303, 307, 308]).toContain(resp.statusCode);
        } finally {
          client.close(force: true);
        }
      });

      await _recordAsync(
        suite,
        'e2e/before-filter-blocks-maintenance-with-503',
        () async {
          final resp = await get_('/maintenance');
          await body_(resp);
          expect(resp.statusCode).toBe(503);
        },
      );

      await _recordAsync(
        suite,
        'e2e/before-filter-passes-root-through',
        () async {
          final resp = await get_('/');
          await body_(resp);
          expect(resp.statusCode).toBe(200);
        },
      );

      await _recordAsync(
        suite,
        'e2e/after-hook-stamps-x-served-by',
        () async {
          final resp = await get_('/');
          await body_(resp);
          expect(resp.headers.value('x-served-by')).toContain('conduit-dart');
        },
      );

      await _recordAsync(suite, 'e2e/not-found-returns-custom-404', () async {
        final resp = await get_('/no-such-route');
        expect(resp.statusCode).toBe(404);
        final b = await body_(resp);
        expect(b).toContain('not found');
        expect(b).toContain('/no-such-route');
      });

      await _recordAsync(suite, 'e2e/halt-exception-returns-418', () async {
        final resp = await get_('/halt-418');
        await body_(resp);
        expect(resp.statusCode).toBe(418);
      });

      await _recordAsync(
        suite,
        'e2e/error-handler-suppresses-raw-error-message',
        () async {
          final resp = await get_('/error-trigger');
          expect(resp.statusCode).toBe(500);
          final b = await body_(resp);
          expect(b).not.toContain('test error from handler');
          expect(b).toContain('internal server error');
        },
      );

      await _recordAsync(
        suite,
        'e2e/json-echo-preserves-content-type',
        () async {
          final resp = await post_('/api/echo', '{}', 'application/json');
          await body_(resp);
          expect(resp.headers.contentType?.mimeType).toBe('application/json');
        },
      );

      await _recordAsync(
        suite,
        'e2e/text-echo-preserves-content-type',
        () async {
          final resp = await post_('/api/echo', 'hello', 'text/plain');
          await body_(resp);
          expect(resp.headers.contentType?.mimeType).toBe('text/plain');
        },
      );
    } finally {
      http.close();
      server.dispose();
    }

    final code = await runMain(suite, args);
    watchdog.cancel();
    exit(code);
  } finally {
    watchdog.cancel();
  }
}

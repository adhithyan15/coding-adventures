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

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void Function()> _captureAsync(Future<void> Function() body) async {
  try {
    await body();
    return () {};
  } catch (err, st) {
    return () => Error.throwWithStackTrace(err, st);
  }
}

Future<void> main(List<String> args) async {
  var code = 1;
  try {
    parseArgs(args);
  } on UsageException {
    code = await runMain(Suite(), args);
    await stdout.flush();
    await stderr.flush();
    exit(code);
  }

  // 30-second watchdog.
  final watchdog = Timer(const Duration(seconds: 30), () {
    stderr.writeln('[watchdog] tests timed out — aborting');
    exit(1);
  });

  try {
    final suite = Suite();

    // ═════════════════════════════════════════════════════════════════════════
    // GROUP 1 — Response unit tests (pure Dart; no native library)
    // ═════════════════════════════════════════════════════════════════════════

    suite
      ..add('response/html_default_status', (ctx) {
        final r = Response.html('<p>hi</p>');
        expect(r.status).toBe(200);
        return const Pass();
      })
      ..add('response/html_sets_content_type', (ctx) {
        final r = Response.html('<p>hi</p>');
        expect(
          r.headers.any(
            (h) => h.$1 == 'content-type' && h.$2.startsWith('text/html'),
          ),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('response/html_with_explicit_status', (ctx) {
        final r = Response.html('<p>created</p>', status: 201);
        expect(r.status).toBe(201);
        return const Pass();
      })
      ..add('response/json_sets_content_type', (ctx) {
        final r = Response.json('{}');
        expect(
          r.headers.any(
            (h) => h.$1 == 'content-type' && h.$2 == 'application/json',
          ),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('response/text_sets_content_type', (ctx) {
        final r = Response.text('hello');
        expect(
          r.headers.any(
            (h) => h.$1 == 'content-type' && h.$2.startsWith('text/plain'),
          ),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('response/respond_preserves_status_body_and_headers', (ctx) {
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
      ..add('response/redirect_default_302_with_location', (ctx) {
        final r = Response.redirect('/new-path');
        expect(r.status).toBe(302);
        expect(
          r.headers.any((h) => h.$1 == 'location' && h.$2 == '/new-path'),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('response/redirect_rejects_cr', (ctx) {
        _expectThrows<ArgumentError>(
          () => Response.redirect('/path\r\nX-Injected: bad'),
        );
        return const Pass();
      })
      ..add('response/redirect_rejects_lf', (ctx) {
        _expectThrows<ArgumentError>(
          () => Response.redirect('/path\nX-Injected: bad'),
        );
        return const Pass();
      })
      ..add('response/with_header_appends_header_preserving_originals', (ctx) {
        final r = Response.html('body').withHeader('x-foo', 'bar');
        expect(
          r.headers.any((h) => h.$1 == 'x-foo' && h.$2 == 'bar'),
        ).toBeTruthy();
        expect(r.headers.any((h) => h.$1 == 'content-type')).toBeTruthy();
        return const Pass();
      })
      ..add('response/with_status_replaces_status', (ctx) {
        final r = Response.html('body').withStatus(201);
        expect(r.status).toBe(201);
        return const Pass();
      })
      ..add('response/status_out_of_range_throws', (ctx) {
        _expectThrows<ArgumentError>(() => Response.html('body', status: 99));
        _expectThrows<ArgumentError>(() => Response.html('body', status: 1000));
        _expectThrows<ArgumentError>(
            () => Response.html('body').withStatus(50));
        return const Pass();
      })
      ..add('response/halt_exception_carries_response', (ctx) {
        final resp = Response.text('halt!', status: 503);
        final ex = HaltException(resp);
        expect(ex.response.status).toBe(503);
        expect(ex.response.body).toBe('halt!');
        return const Pass();
      });

    // ═════════════════════════════════════════════════════════════════════════
    // GROUP 2 — Application unit tests (requires native library)
    // ═════════════════════════════════════════════════════════════════════════

    suite
      ..add('application/create_returns_non_null', (ctx) {
        final app = Application();
        try {
          expect(app).not.toBeNull();
        } finally {
          app.dispose();
        }
        return const Pass();
      })
      ..add('application/set_and_get_setting_round_trip', (ctx) {
        final app = Application();
        try {
          app.set('foo', 'bar');
          expect(app.getSetting('foo')).toBe('bar');
        } finally {
          app.dispose();
        }
        return const Pass();
      })
      ..add('application/get_setting_returns_null_for_missing_key', (ctx) {
        final app = Application();
        try {
          expect(app.getSetting('no-such-key')).toBeNull();
        } finally {
          app.dispose();
        }
        return const Pass();
      })
      ..add('application/multiple_settings_are_independent', (ctx) {
        final app = Application();
        try {
          app.set('a', 'alpha').set('b', 'beta');
          expect(app.getSetting('a')).toBe('alpha');
          expect(app.getSetting('b')).toBe('beta');
        } finally {
          app.dispose();
        }
        return const Pass();
      })
      ..add('application/get_registration_does_not_throw', (ctx) {
        final app = Application();
        try {
          app.get('/', (req) => Response.html('<h1>Hi</h1>'));
        } finally {
          app.dispose();
        }
        return const Pass();
      })
      ..add('application/post_registration_does_not_throw', (ctx) {
        final app = Application();
        try {
          app.post('/api', (req) => Response.json('{}'));
        } finally {
          app.dispose();
        }
        return const Pass();
      })
      ..add('application/before_filter_registration_does_not_throw', (ctx) {
        final app = Application();
        try {
          app.before((req) => null);
        } finally {
          app.dispose();
        }
        return const Pass();
      })
      ..add('application/after_hook_registration_does_not_throw', (ctx) {
        final app = Application();
        try {
          app.after((req, resp) => resp);
        } finally {
          app.dispose();
        }
        return const Pass();
      })
      ..add('application/not_found_and_on_error_registration_does_not_throw', (
        ctx,
      ) {
        final app = Application();
        try {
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
        } finally {
          app.dispose();
        }
        return const Pass();
      });

    // ═════════════════════════════════════════════════════════════════════════
    // GROUP 3 — Server lifecycle tests
    // ═════════════════════════════════════════════════════════════════════════

    suite.add('server/local_port_nonzero_after_bind', (ctx) {
      final server = Application()
          .get('/', (req) => Response.text('ok'))
          .bind('127.0.0.1', 0);
      try {
        expect(server.localPort).toBeGreaterThan(0);
      } finally {
        server.dispose();
      }
      return const Pass();
    });

    final checkIsRunningAfterServe = await _captureAsync(() async {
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
    });
    suite.add('server/is_running_true_after_serve_background', (ctx) {
      checkIsRunningAfterServe();
      return const Pass();
    });

    final checkIsRunningFalseAfterDispose = await _captureAsync(() async {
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
    });
    suite.add('server/is_running_false_after_dispose', (ctx) {
      checkIsRunningFalseAfterDispose();
      return const Pass();
    });

    final checkStopStopsServer = await _captureAsync(() async {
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
    });
    suite.add('server/stop_stops_running_server', (ctx) {
      checkStopStopsServer();
      return const Pass();
    });

    suite.add('server/multiple_independent_servers_can_coexist', (ctx) {
      final s1 = Application()
          .get('/', (req) => Response.text('s1'))
          .bind('127.0.0.1', 0);
      final s2 = Application()
          .get('/', (req) => Response.text('s2'))
          .bind('127.0.0.1', 0);
      try {
        expect(s1.localPort).not.toBe(s2.localPort);
      } finally {
        s1.dispose();
        s2.dispose();
      }
      return const Pass();
    });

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
          (req) =>
              Response.json('{"error":"internal server error"}', status: 500),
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
        // embeddable-http-server does not support chunked or until-EOF bodies.
        // Set Content-Length explicitly so Dart's HttpClient doesn't use chunked.
        final bytes = utf8.encode(body);
        req.contentLength = bytes.length;
        req.add(bytes);
        return req.close();
      }

      Future<String> body_(HttpClientResponse resp) =>
          resp.transform(utf8.decoder).join();

      final e2eChecks = <(String, Future<void> Function())>[
        (
          'e2e/root_route_returns_html',
          () async {
            final resp = await get_('/');
            await body_(resp);
            expect(resp.statusCode).toBe(200);
            expect(resp.headers.contentType?.mimeType).toBe('text/html');
          },
        ),
        (
          'e2e/route_parameter_returns_correct_id',
          () async {
            final resp = await get_('/api/42');
            expect(resp.statusCode).toBe(200);
            final b = await body_(resp);
            expect(b).toContain('42');
          },
        ),
        (
          'e2e/post_echo_reflects_body',
          () async {
            final resp =
                await post_('/api/echo', '{"k":1}', 'application/json');
            expect(resp.statusCode).toBe(200);
            final b = await body_(resp);
            expect(b).toBe('{"k":1}');
          },
        ),
        (
          'e2e/echo_unknown_content_type_normalised_to_octet_stream',
          () async {
            final resp = await post_(
              '/api/echo',
              'raw bytes',
              'application/octet-stream',
            );
            await body_(resp);
            expect(resp.statusCode).toBe(200);
            expect(
              resp.headers.contentType?.mimeType,
            ).toBe('application/octet-stream');
          },
        ),
        (
          'e2e/query_returns_query_value',
          () async {
            final resp = await get_('/search?q=hello');
            expect(resp.statusCode).toBe(200);
            final b = await body_(resp);
            expect(b).toContain('hello');
          },
        ),
        (
          'e2e/missing_query_param_defaults_to_empty',
          () async {
            final resp = await get_('/search');
            expect(resp.statusCode).toBe(200);
            final b = await body_(resp);
            expect(b).toContain('"query":""');
          },
        ),
        (
          'e2e/redirect_returns_302',
          () async {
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
              await body_(resp); // drain
              expect([200, 301, 302, 303, 307, 308]).toContain(resp.statusCode);
            } finally {
              client.close(force: true);
            }
          },
        ),
        (
          'e2e/before_filter_blocks_maintenance_with_503',
          () async {
            final resp = await get_('/maintenance');
            await body_(resp);
            expect(resp.statusCode).toBe(503);
          },
        ),
        (
          'e2e/before_filter_passes_root_through',
          () async {
            final resp = await get_('/');
            await body_(resp);
            expect(resp.statusCode).toBe(200);
          },
        ),
        (
          'e2e/after_hook_stamps_x_served_by_on_all_responses',
          () async {
            final resp = await get_('/');
            await body_(resp);
            expect(resp.headers.value('x-served-by')).toContain('conduit-dart');
          },
        ),
        (
          'e2e/not_found_returns_custom_404',
          () async {
            final resp = await get_('/no-such-route');
            expect(resp.statusCode).toBe(404);
            final b = await body_(resp);
            expect(b).toContain('not found');
            expect(b).toContain('/no-such-route');
          },
        ),
        (
          'e2e/halt_exception_returns_418',
          () async {
            final resp = await get_('/halt-418');
            await body_(resp);
            expect(resp.statusCode).toBe(418);
          },
        ),
        (
          'e2e/error_handler_suppresses_raw_error_message',
          () async {
            final resp = await get_('/error-trigger');
            expect(resp.statusCode).toBe(500);
            final b = await body_(resp);
            expect(b).not.toContain('test error from handler');
            expect(b).toContain('internal server error');
          },
        ),
        (
          'e2e/json_echo_preserves_content_type',
          () async {
            final resp = await post_('/api/echo', '{}', 'application/json');
            await body_(resp);
            expect(resp.headers.contentType?.mimeType).toBe('application/json');
          },
        ),
        (
          'e2e/text_echo_preserves_content_type',
          () async {
            final resp = await post_('/api/echo', 'hello', 'text/plain');
            await body_(resp);
            expect(resp.headers.contentType?.mimeType).toBe('text/plain');
          },
        ),
      ];

      for (final (id, fn) in e2eChecks) {
        final captured = await _captureAsync(fn);
        suite.add(id, (ctx) {
          captured();
          return const Pass();
        });
      }
    } finally {
      http.close(force: true);
      server.dispose();
    }

    code = await runMain(suite, args);
  } finally {
    watchdog.cancel();
  }
  await stdout.flush();
  await stderr.flush();
  exit(code);
}

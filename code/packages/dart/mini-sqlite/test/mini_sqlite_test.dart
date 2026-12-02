import 'dart:io';

import 'package:coding_adventures_mini_sqlite/mini_sqlite.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectMiniSqliteError(void Function() fn, String expectedKind) {
  try {
    fn();
  } on MiniSqliteException catch (error) {
    expect(error.kind).toBe(expectedKind);
    return;
  }
  throw BootstrapAssertionError(
    'expected MiniSqliteException($expectedKind) to be thrown',
  );
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('mini-sqlite/exposes-db-api-style-constants', (ctx) {
      expect(MiniSqlite.apiLevel).toBe('2.0');
      expect(MiniSqlite.threadSafety).toBe(1);
      expect(MiniSqlite.paramStyle).toBe('qmark');
      return const Pass();
    })
    ..add('mini-sqlite/creates-inserts-and-selects-rows', (ctx) {
      final conn = MiniSqlite.connect(':memory:');
      conn.execute(
        'CREATE TABLE users (id INTEGER, name TEXT, active BOOLEAN)',
      );
      conn.executeMany('INSERT INTO users VALUES (?, ?, ?)', [
        [1, 'Alice', true],
        [2, 'Bob', false],
        [3, 'Carol', true],
      ]);

      final cursor = conn.execute(
        'SELECT name FROM users WHERE active = ? ORDER BY id ASC',
        [true],
      );

      expect(cursor.description.single.name).toBe('name');
      final rows = cursor.fetchAll();
      expect(rows[0][0]).toBe('Alice');
      expect(rows[1][0]).toBe('Carol');
      return const Pass();
    })
    ..add('mini-sqlite/fetches-incrementally', (ctx) {
      final conn = MiniSqlite.connect(':memory:');
      conn.execute('CREATE TABLE nums (n INTEGER)');
      conn.executeMany('INSERT INTO nums VALUES (?)', [
        [1],
        [2],
        [3],
      ]);

      final cursor = conn.execute('SELECT n FROM nums ORDER BY n ASC');
      expect(cursor.fetchOne()![0]).toBe(1);
      expect(cursor.fetchMany(1)[0][0]).toBe(2);
      expect(cursor.fetchAll()[0][0]).toBe(3);
      expect(cursor.fetchOne()).toBeNull();
      return const Pass();
    })
    ..add('mini-sqlite/updates-and-deletes-rows', (ctx) {
      final conn = MiniSqlite.connect(':memory:');
      conn.execute('CREATE TABLE users (id INTEGER, name TEXT)');
      conn.executeMany('INSERT INTO users VALUES (?, ?)', [
        [1, 'Alice'],
        [2, 'Bob'],
        [3, 'Carol'],
      ]);

      final updated = conn.execute('UPDATE users SET name = ? WHERE id = ?', [
        'Bobby',
        2,
      ]);
      expect(updated.rowCount).toBe(1);

      final deleted = conn.execute('DELETE FROM users WHERE id IN (?, ?)', [
        1,
        3,
      ]);
      expect(deleted.rowCount).toBe(2);

      final rows = conn.execute('SELECT id, name FROM users').fetchAll();
      expect(rows[0][0]).toBe(2);
      expect(rows[0][1]).toBe('Bobby');
      return const Pass();
    })
    ..add('mini-sqlite/rolls-back-and-commits-snapshots', (ctx) {
      final conn = MiniSqlite.connect(':memory:');
      conn.execute('CREATE TABLE users (id INTEGER, name TEXT)');
      conn.commit();
      conn.execute('INSERT INTO users VALUES (?, ?)', [1, 'Alice']);
      conn.rollback();
      expect(conn.execute('SELECT * FROM users').fetchAll()).toHaveLength(0);

      conn.execute('INSERT INTO users VALUES (?, ?)', [1, 'Alice']);
      conn.commit();
      conn.rollback();
      expect(conn.execute('SELECT * FROM users').fetchAll()).toHaveLength(1);
      return const Pass();
    })
    ..add('mini-sqlite/supports-predicates-ordering-and-drop', (ctx) {
      final conn = MiniSqlite.connect(':memory:');
      conn.execute(
        'CREATE TABLE things (id INTEGER, label TEXT, score REAL, enabled BOOLEAN)',
      );
      conn.execute('INSERT INTO things VALUES (1, NULL, 1.5, TRUE)');
      conn.execute("INSERT INTO things VALUES (2, 'middle', 2.5, FALSE)");
      conn.execute("INSERT INTO things VALUES (3, 'tail', 3.5, TRUE)");

      final nullOrHigh = conn
          .execute(
            'SELECT id FROM things WHERE label IS NULL OR score >= 3 ORDER BY id DESC',
          )
          .fetchAll();
      expect(nullOrHigh.map((row) => row[0]).toList()).toEqual([3, 1]);

      final filtered = conn
          .execute(
            'SELECT id FROM things WHERE label IS NOT NULL AND id <> 2 ORDER BY id ASC',
          )
          .fetchAll();
      expect(filtered.single[0]).toBe(3);

      conn.execute('DROP TABLE things');
      _expectMiniSqliteError(
        () => conn.execute('SELECT * FROM things'),
        'OperationalError',
      );
      return const Pass();
    })
    ..add(
      'mini-sqlite/validates-parameters-cursor-lifecycle-and-unsupported-sql',
      (ctx) {
        final conn = MiniSqlite.connect(':memory:');
        conn.execute('CREATE TABLE notes (id INTEGER, text TEXT)');

        final inserted = conn.execute(
          "INSERT INTO notes VALUES (?, 'literal ? with ''quote''')",
          [1],
        );
        expect(inserted.rowCount).toBe(1);
        expect(inserted.lastRowId).toBe(1);

        final cursor = conn.execute('SELECT text FROM notes');
        cursor.arraySize = 1;
        final batch = cursor.fetchMany();
        expect(batch).toHaveLength(1);
        expect(batch.single.single).toBe("literal ? with 'quote'");
        cursor.close();
        _expectMiniSqliteError(cursor.fetchAll, 'ProgrammingError');

        _expectMiniSqliteError(
          () => conn.execute('SELECT * FROM notes WHERE id = ?', []),
          'ProgrammingError',
        );
        _expectMiniSqliteError(
          () => conn.execute('SELECT * FROM notes', [1]),
          'ProgrammingError',
        );
        _expectMiniSqliteError(
          () => conn.execute('PRAGMA user_version'),
          'OperationalError',
        );
        return const Pass();
      },
    )
    ..add('mini-sqlite/supports-sql-transaction-commands-and-autocommit', (
      ctx,
    ) {
      final conn = MiniSqlite.connect(':memory:');
      conn.execute('CREATE TABLE events (id INTEGER)');
      conn.commit();
      conn.execute('BEGIN');
      conn.execute('INSERT INTO events VALUES (1)');
      conn.execute('ROLLBACK');
      expect(conn.execute('SELECT * FROM events').fetchAll()).toHaveLength(0);

      conn.execute('BEGIN');
      conn.execute('INSERT INTO events VALUES (2)');
      conn.execute('COMMIT');
      conn.execute('ROLLBACK');
      expect(conn.execute('SELECT * FROM events').fetchAll()).toHaveLength(1);

      final autocommit = MiniSqlite.connect(
        ':memory:',
        options: const ConnectionOptions(autocommit: true),
      );
      autocommit.execute('CREATE TABLE events (id INTEGER)');
      autocommit.execute('INSERT INTO events VALUES (1)');
      autocommit.rollback();
      expect(
        autocommit.execute('SELECT * FROM events').fetchAll(),
        // autocommit persists immediately
      ).toHaveLength(1);
      return const Pass();
    })
    ..add('mini-sqlite/rejects-file-backed-connections', (ctx) {
      _expectMiniSqliteError(
        () => MiniSqlite.connect('app.db'),
        'NotSupportedError',
      );
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

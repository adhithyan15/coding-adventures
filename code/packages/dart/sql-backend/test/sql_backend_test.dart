import 'dart:io';

import 'package:coding_adventures_sql_backend/sql_backend.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

E _expectThrows<E extends Object>(void Function() body) {
  try {
    body();
  } on E catch (err) {
    return err;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('SqlValues/classifies-SQL-values', (_) {
      expect(SqlValues.typeName(null)).toBe('NULL');
      expect(SqlValues.typeName(true)).toBe('BOOLEAN');
      expect(SqlValues.typeName(42)).toBe('INTEGER');
      expect(SqlValues.typeName(1.5)).toBe('REAL');
      expect(SqlValues.typeName('hello')).toBe('TEXT');
      expect(SqlValues.typeName([1, 2])).toBe('BLOB');
      expect(SqlValues.isSqlValue(Object())).toBeFalsy();
      _expectThrows<ArgumentError>(() => SqlValues.typeName(Object()));
      return const Pass();
    })
    ..add('iterators/return-row-copies-and-track-current-cursor-rows', (_) {
      final source = [
        {'id': 1, 'name': 'Alice'},
      ];
      final iterator = ListRowIterator(source);
      final row = iterator.next()!;
      row['name'] = 'mutated';
      expect(source.single['name']).toBe('Alice');
      expect(iterator.next()).toBeNull();

      final backend = users();
      final cursor = backend.openCursor('users');
      expect(cursor.currentRow()).toBeNull();
      expect(cursor.next()!['id']).toBe(1);
      expect(cursor.currentRow()!['id']).toBe(1);
      cursor.close();
      expect(cursor.next()).toBeNull();
      return const Pass();
    })
    ..add('schema/exposes-column-metadata-and-schema-provider-adapter', (_) {
      const pk = ColumnDef('id', 'INTEGER', primaryKey: true);
      const unique = ColumnDef('email', 'TEXT', unique: true);
      final withNullDefault = ColumnDef.withDefault('middle', 'TEXT', null);

      expect(pk.effectiveNotNull).toBeTruthy();
      expect(pk.effectiveUnique).toBeTruthy();
      expect(unique.effectiveNotNull).toBeFalsy();
      expect(unique.effectiveUnique).toBeTruthy();
      expect(withNullDefault.hasDefault).toBeTruthy();
      expect(withNullDefault.defaultValue).toBeNull();

      final schema = BackendAdapters.asSchemaProvider(users());
      expect(schema.columns('users')).toEqual(['id', 'name', 'age', 'email']);
      _expectThrows<TableNotFound>(() => schema.columns('missing'));
      return const Pass();
    })
    ..add('InMemoryBackend/lists-tables-columns-and-scans-rows', (_) {
      final backend = users();
      expect(backend.tables()).toContain('users');
      expect(backend.columns('users')[1].name).toBe('name');
      expect(
        collect(backend.scan('users')).map((row) => row['id']).toList(),
      ).toEqual([1, 2, 3]);
      _expectThrows<TableNotFound>(() => backend.columns('missing'));
      return const Pass();
    })
    ..add('InMemoryBackend/insert-applies-defaults-and-validates-rows', (_) {
      final backend = InMemoryBackend();
      backend.createTable(
          'items',
          [
            const ColumnDef('id', 'INTEGER', primaryKey: true),
            ColumnDef.withDefault('status', 'TEXT', 'active'),
          ],
          false);

      backend.insert('items', {'id': 1});
      _expectThrows<ColumnNotFound>(
        () => backend.insert('items', {'id': 2, 'ghost': 'x'}),
      );
      expect(collect(backend.scan('items')).single['status']).toBe('active');
      return const Pass();
    })
    ..add(
      'InMemoryBackend/enforces-primary-key-not-null-and-unique-constraints',
      (_) {
        final backend = users();
        _expectThrows<ConstraintViolation>(
          () => backend.insert('users', {
            'id': 1,
            'name': 'Dup',
            'age': 9,
            'email': 'dup@example.com',
          }),
        );
        _expectThrows<ConstraintViolation>(
          () => backend.insert('users', {
            'id': 4,
            'name': null,
            'age': 9,
            'email': 'dup@example.com',
          }),
        );
        _expectThrows<ConstraintViolation>(
          () => backend.insert('users', {
            'id': 4,
            'name': 'Dup',
            'age': 9,
            'email': 'alice@example.com',
          }),
        );
        return const Pass();
      },
    )
    ..add('InMemoryBackend/allows-multiple-nulls-in-unique-columns', (_) {
      final backend = InMemoryBackend();
      backend.createTable(
          'users',
          const [
            ColumnDef('id', 'INTEGER', primaryKey: true),
            ColumnDef('email', 'TEXT', unique: true),
          ],
          false);
      backend.insert('users', {'id': 1, 'email': null});
      backend.insert('users', {'id': 2, 'email': null});
      expect(collect(backend.scan('users'))).toHaveLength(2);
      return const Pass();
    })
    ..add('InMemoryBackend/updates-and-deletes-positioned-cursor-rows', (_) {
      final backend = users();
      final cursor = backend.openCursor('users');
      expect(cursor.next()!['id']).toBe(1);

      backend.update('users', cursor, {'name': 'ALICE'});
      expect(backend.openCursor('users').next()!['name']).toBe('ALICE');

      backend.delete('users', cursor);
      expect(backend.openCursor('users').next()!['id']).toBe(2);
      _expectThrows<Unsupported>(
        () => backend.update('users', cursor, {'name': 'x'}),
      );
      return const Pass();
    })
    ..add('InMemoryBackend/creates-drops-and-alters-tables', (_) {
      final backend = InMemoryBackend();
      backend.createTable('t', const [ColumnDef('id', 'INTEGER')], false);
      backend.createTable('t', const [], true);
      _expectThrows<TableAlreadyExists>(
        () => backend.createTable('t', const [], false),
      );

      backend.addColumn('t', ColumnDef.withDefault('status', 'TEXT', 'new'));
      backend.insert('t', {'id': 1});
      expect(collect(backend.scan('t')).single['status']).toBe('new');
      _expectThrows<ColumnAlreadyExists>(
        () => backend.addColumn('t', const ColumnDef('status', 'TEXT')),
      );
      _expectThrows<ConstraintViolation>(
        () => backend.addColumn(
          't',
          const ColumnDef('required', 'TEXT', notNull: true),
        ),
      );

      backend.dropTable('t', false);
      backend.dropTable('t', true);
      _expectThrows<TableNotFound>(() => backend.dropTable('t', false));
      return const Pass();
    })
    ..add(
      'InMemoryBackend/commits-rolls-back-and-rejects-stale-transaction-handles',
      (_) {
        final backend = users();
        final handle = backend.beginTransaction();
        backend.insert('users', {
          'id': 4,
          'name': 'Dave',
          'age': 41,
          'email': 'dave@example.com',
        });
        backend.rollback(handle);
        expect(
          collect(backend.scan('users')).any((row) => row['id'] == 4),
        ).toBeFalsy();

        final committed = backend.beginTransaction();
        backend.insert('users', {
          'id': 4,
          'name': 'Dave',
          'age': 41,
          'email': 'dave@example.com',
        });
        backend.commit(committed);
        expect(
          collect(backend.scan('users')).any((row) => row['id'] == 4),
        ).toBeTruthy();

        final active = backend.beginTransaction();
        expect(backend.currentTransaction() == active).toBeTruthy();
        _expectThrows<Unsupported>(backend.beginTransaction);
        backend.commit(active);
        _expectThrows<Unsupported>(() => backend.commit(active));
        return const Pass();
      },
    )
    ..add('InMemoryBackend/lists-scans-and-drops-indexes', (_) {
      final backend = users();
      backend.createIndex(
        const IndexDef('idx_age', 'users', columns: ['age']),
      );

      expect(backend.listIndexes('users').single.name).toBe('idx_age');
      final rowids = backend.scanIndex('idx_age', [25], [30]).toList();
      expect(rowids).toEqual([1, 0]);
      expect(
        collect(
          backend.scanByRowids('users', rowids),
        ).map((row) => row['id']).toList(),
      ).toEqual([2, 1]);

      backend.dropIndex('idx_age');
      expect(backend.listIndexes()).toHaveLength(0);
      _expectThrows<IndexNotFound>(() => backend.dropIndex('idx_age'));
      backend.dropIndex('idx_age', ifExists: true);
      return const Pass();
    })
    ..add('InMemoryBackend/validates-index-inputs', (_) {
      final backend = users();
      backend.createIndex(
        const IndexDef('idx_email', 'users', columns: ['email'], unique: true),
      );

      _expectThrows<IndexAlreadyExists>(
        () => backend.createIndex(
          const IndexDef('idx_email', 'users', columns: ['email']),
        ),
      );
      _expectThrows<TableNotFound>(
        () => backend.createIndex(
          const IndexDef('idx_missing', 'missing', columns: ['id']),
        ),
      );
      _expectThrows<ColumnNotFound>(
        () => backend.createIndex(
          const IndexDef('idx_bad', 'users', columns: ['missing']),
        ),
      );
      _expectThrows<IndexNotFound>(
        () => backend.scanIndex('missing', null, null).toList(),
      );
      return const Pass();
    })
    ..add('InMemoryBackend/optional-savepoints-and-triggers-default-cleanly', (
      _,
    ) {
      final backend = users();
      _expectThrows<Unsupported>(() => backend.createSavepoint('s1'));
      _expectThrows<Unsupported>(
        () => backend.createTrigger(
          const TriggerDef('tr', 'users', 'AFTER', 'INSERT', 'SELECT 1'),
        ),
      );
      expect(backend.listTriggers('users')).toHaveLength(0);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

InMemoryBackend users() {
  final backend = InMemoryBackend();
  backend.createTable(
      'users',
      const [
        ColumnDef('id', 'INTEGER', primaryKey: true),
        ColumnDef('name', 'TEXT', notNull: true),
        ColumnDef('age', 'INTEGER'),
        ColumnDef('email', 'TEXT', unique: true),
      ],
      false);
  backend.insert('users', {
    'id': 1,
    'name': 'Alice',
    'age': 30,
    'email': 'alice@example.com',
  });
  backend.insert('users', {
    'id': 2,
    'name': 'Bob',
    'age': 25,
    'email': 'bob@example.com',
  });
  backend.insert('users', {
    'id': 3,
    'name': 'Carol',
    'age': null,
    'email': null,
  });
  return backend;
}

List<Row> collect(RowIterator iterator) {
  final rows = <Row>[];
  try {
    Row? row;
    while ((row = iterator.next()) != null) {
      rows.add(row!);
    }
  } finally {
    iterator.close();
  }
  return rows;
}

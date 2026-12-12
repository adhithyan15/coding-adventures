import 'dart:io';

import 'package:coding_adventures_sql_execution_engine/sql_execution_engine.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

E _expectThrows<E extends Object>(void Function() body) {
  try {
    body();
  } on E catch (err) {
    return err;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

DataSource _dataSource() => InMemoryDataSource()
  ..addTable(
    'employees',
    ['id', 'name', 'dept', 'salary', 'active'],
    [
      {
        'id': 1,
        'name': 'Alice',
        'dept': 'Engineering',
        'salary': 95000,
        'active': true,
      },
      {
        'id': 2,
        'name': 'Bob',
        'dept': 'Marketing',
        'salary': 72000,
        'active': true,
      },
      {
        'id': 3,
        'name': 'Carol',
        'dept': 'Engineering',
        'salary': 88000,
        'active': false,
      },
      {'id': 4, 'name': 'Dave', 'dept': null, 'salary': 60000, 'active': true},
      {'id': 5, 'name': 'Eve', 'dept': 'HR', 'salary': 70000, 'active': false},
    ],
  )
  ..addTable(
    'departments',
    ['dept', 'budget'],
    [
      {'dept': 'Engineering', 'budget': 500000},
      {'dept': 'Marketing', 'budget': 200000},
      {'dept': 'HR', 'budget': 150000},
    ],
  );

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('SqlExecutionEngine/scans-in-memory-tables', (_) {
      final source = _dataSource();
      expect(
        source.schema('employees'),
      ).toEqual(['id', 'name', 'dept', 'salary', 'active']);
      expect(source.scan('employees')).toHaveLength(5);
      _expectThrows<SqlExecutionException>(() => source.schema('missing'));
      return const Pass();
    })
    ..add('SqlExecutionEngine/selects-and-filters-rows', (_) {
      final result = SqlExecutionEngine.execute(
        'SELECT name, salary FROM employees WHERE active = true AND salary >= 70000 ORDER BY salary DESC',
        _dataSource(),
      );

      expect(result.columns).toEqual(['name', 'salary']);
      expect(result.rows[0]).toEqual(['Alice', 95000]);
      expect(result.rows[1]).toEqual(['Bob', 72000]);
      return const Pass();
    })
    ..add('SqlExecutionEngine/supports-null-predicates-and-like', (_) {
      final nullResult = SqlExecutionEngine.execute(
        'SELECT name FROM employees WHERE dept IS NULL',
        _dataSource(),
      );
      expect(nullResult.rows[0]).toEqual(['Dave']);

      final likeResult = SqlExecutionEngine.execute(
        "SELECT name FROM employees WHERE name LIKE 'A%'",
        _dataSource(),
      );
      expect(likeResult.rows[0]).toEqual(['Alice']);
      return const Pass();
    })
    ..add('SqlExecutionEngine/supports-joins', (_) {
      final result = SqlExecutionEngine.execute(
        'SELECT e.name, d.budget FROM employees AS e INNER JOIN departments AS d ON e.dept = d.dept ORDER BY e.id',
        _dataSource(),
      );

      expect(result.columns).toEqual(['name', 'budget']);
      expect(result.rows).toHaveLength(4);
      expect(result.rows[0]).toEqual(['Alice', 500000]);
      expect(result.rows[3]).toEqual(['Eve', 150000]);
      return const Pass();
    })
    ..add('SqlExecutionEngine/supports-grouping-aggregates-and-having', (_) {
      final result = SqlExecutionEngine.execute(
        'SELECT dept, COUNT(*) AS cnt, SUM(salary) AS total FROM employees WHERE dept IS NOT NULL GROUP BY dept HAVING COUNT(*) >= 1 ORDER BY dept',
        _dataSource(),
      );

      expect(result.columns).toEqual(['dept', 'cnt', 'total']);
      expect(result.rows[0]).toEqual(['Engineering', 2, 183000.0]);
      expect(result.rows[1]).toEqual(['HR', 1, 70000.0]);
      expect(result.rows[2]).toEqual(['Marketing', 1, 72000.0]);
      return const Pass();
    })
    ..add('SqlExecutionEngine/supports-distinct-limit-and-offset', (_) {
      final result = SqlExecutionEngine.execute(
        'SELECT DISTINCT dept FROM employees WHERE dept IS NOT NULL ORDER BY dept LIMIT 2 OFFSET 1',
        _dataSource(),
      );

      expect(result.columns).toEqual(['dept']);
      expect(result.rows[0]).toEqual(['HR']);
      expect(result.rows[1]).toEqual(['Marketing']);
      return const Pass();
    })
    ..add('SqlExecutionEngine/reports-errors-through-tryExecute', (_) {
      final result = SqlExecutionEngine.tryExecute(
        'SELECT * FROM ghosts',
        _dataSource(),
      );

      expect(result.ok).toBeFalsy();
      expect(result.error).not.toBeNull();
      expect(result.error!).toContain('table not found: ghosts');
      return const Pass();
    })
    ..add('SqlExecutionEngine/select-star-uses-bare-columns', (_) {
      final result = SqlExecutionEngine.execute(
        'SELECT * FROM employees WHERE id = 1',
        _dataSource(),
      );

      expect(
        result.columns,
      ).toEqual(['active', 'dept', 'id', 'name', 'salary']);
      expect(result.rows[0]).toEqual([true, 'Engineering', 1, 'Alice', 95000]);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

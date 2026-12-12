import 'dart:io';

import 'package:coding_adventures_heap/coding_adventures_heap.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Validate that [values] satisfies the min-heap property.
bool isValidMinHeap(List<int> values) {
  for (var i = 0; i < values.length; i++) {
    final l = 2 * i + 1, r = 2 * i + 2;
    if (l < values.length && values[i] > values[l]) return false;
    if (r < values.length && values[i] > values[r]) return false;
  }
  return true;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    // =========================================================================
    // MinHeap
    // =========================================================================
    ..add('min-heap/pops-ascending', (ctx) {
      final h = MinHeap<int>();
      for (final v in [5, 3, 8, 1, 9, 2, 7]) {
        h.push(v);
      }
      final out = <int>[];
      while (!h.isEmpty) {
        out.add(h.pop()!);
      }
      expect(out).toEqual([1, 2, 3, 5, 7, 8, 9]);
      return const Pass();
    })
    ..add('min-heap/peek-non-destructive', (ctx) {
      final h = MinHeap<int>()..push(4)..push(2)..push(6);
      expect(h.peek()).toBe(2);
      expect(h.length).toBe(3);
      return const Pass();
    })
    ..add('min-heap/empty-pop-and-peek', (ctx) {
      final h = MinHeap<int>();
      expect(h.isEmpty).toBeTruthy();
      expect(h.pop()).toBeNull();
      expect(h.peek()).toBeNull();
      return const Pass();
    })
    ..add('min-heap/single-element', (ctx) {
      final h = MinHeap<int>()..push(42);
      expect(h.pop()).toBe(42);
      expect(h.isEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('min-heap/from-iterable', (ctx) {
      final h = MinHeap<int>.fromIterable([9, 4, 7, 1, 8, 2, 6, 3, 5]);
      expect(h.peek()).toBe(1);
      expect(isValidMinHeap(h.toList())).toBeTruthy();
      expect(h.length).toBe(9);
      return const Pass();
    })
    ..add('min-heap/handles-duplicates', (ctx) {
      final h = MinHeap<int>.fromIterable([3, 1, 3, 1, 2, 2]);
      final out = <int>[];
      while (!h.isEmpty) {
        out.add(h.pop()!);
      }
      expect(out).toEqual([1, 1, 2, 2, 3, 3]);
      return const Pass();
    })
    ..add('min-heap/to-string', (ctx) {
      expect(MinHeap<int>().toString()).toBe('MinHeap(size=0, root=empty)');
      expect((MinHeap<int>()..push(7)).toString())
          .toBe('MinHeap(size=1, root=7)');
      return const Pass();
    })
    // =========================================================================
    // MaxHeap
    // =========================================================================
    ..add('max-heap/pops-descending', (ctx) {
      final h = MaxHeap<int>();
      for (final v in [5, 3, 8, 1, 9, 2, 7]) {
        h.push(v);
      }
      final out = <int>[];
      while (!h.isEmpty) {
        out.add(h.pop()!);
      }
      expect(out).toEqual([9, 8, 7, 5, 3, 2, 1]);
      return const Pass();
    })
    ..add('max-heap/from-iterable', (ctx) {
      final h = MaxHeap<int>.fromIterable([9, 4, 7, 1, 8]);
      expect(h.peek()).toBe(9);
      return const Pass();
    })
    // =========================================================================
    // Custom comparator & other element types
    // =========================================================================
    ..add('ordering/strings-natural-order', (ctx) {
      final h = MinHeap<String>.fromIterable(['pear', 'apple', 'fig']);
      expect(h.pop()).toBe('apple');
      expect(h.pop()).toBe('fig');
      return const Pass();
    })
    ..add('ordering/custom-comparator-string-length', (ctx) {
      final h = MinHeap<String>((a, b) => a.length.compareTo(b.length))
        ..push('ccc')
        ..push('a')
        ..push('bb');
      expect(h.pop()).toBe('a');
      expect(h.pop()).toBe('bb');
      expect(h.pop()).toBe('ccc');
      return const Pass();
    })
    // =========================================================================
    // Companion algorithms
    // =========================================================================
    ..add('heapify/valid-min-heap-array', (ctx) {
      final arr = heapify([9, 4, 7, 1, 8, 2]);
      expect(isValidMinHeap(arr)).toBeTruthy();
      expect(arr.length).toBe(6);
      expect(arr.first).toBe(1);
      return const Pass();
    })
    ..add('heapify/empty-input', (ctx) {
      expect(heapify(<int>[])).toHaveLength(0);
      return const Pass();
    })
    ..add('heap-sort/sorts-ascending', (ctx) {
      expect(heapSort([3, 1, 4, 1, 5, 9, 2, 6]))
          .toEqual([1, 1, 2, 3, 4, 5, 6, 9]);
      return const Pass();
    })
    ..add('heap-sort/empty-and-single', (ctx) {
      expect(heapSort(<int>[])).toHaveLength(0);
      expect(heapSort([7])).toEqual([7]);
      return const Pass();
    })
    ..add('heap-sort/sorted-and-reversed', (ctx) {
      expect(heapSort([1, 2, 3, 4])).toEqual([1, 2, 3, 4]);
      expect(heapSort([4, 3, 2, 1])).toEqual([1, 2, 3, 4]);
      return const Pass();
    })
    ..add('n-largest/n-largest-descending', (ctx) {
      expect(nLargest([5, 1, 4, 2, 3], 2)).toEqual([5, 4]);
      expect(nLargest([5, 1, 4, 2, 3], 3)).toEqual([5, 4, 3]);
      return const Pass();
    })
    ..add('n-largest/zero-and-over-length', (ctx) {
      expect(nLargest([3, 1, 2], 0)).toHaveLength(0);
      expect(nLargest([3, 1, 2], 5)).toEqual([3, 2, 1]);
      return const Pass();
    })
    ..add('n-largest/matches-manual-sort', (ctx) {
      final data = [42, 7, 19, 88, 3, 61, 25, 88, 7];
      final sortedDesc = [...data]..sort((a, b) => b.compareTo(a));
      expect(nLargest(data, 4)).toEqual(sortedDesc.take(4).toList());
      return const Pass();
    })
    ..add('n-smallest/n-smallest-ascending', (ctx) {
      expect(nSmallest([5, 1, 4, 2, 3], 2)).toEqual([1, 2]);
      expect(nSmallest([5, 1, 4, 2, 3], 3)).toEqual([1, 2, 3]);
      return const Pass();
    })
    ..add('n-smallest/zero-and-over-length', (ctx) {
      expect(nSmallest([3, 1, 2], 0)).toHaveLength(0);
      expect(nSmallest([3, 1, 2], 5)).toEqual([1, 2, 3]);
      return const Pass();
    })
    ..add('n-smallest/matches-manual-sort', (ctx) {
      final data = [42, 7, 19, 88, 3, 61, 25, 88, 7];
      final sortedAsc = [...data]..sort();
      expect(nSmallest(data, 4)).toEqual(sortedAsc.take(4).toList());
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

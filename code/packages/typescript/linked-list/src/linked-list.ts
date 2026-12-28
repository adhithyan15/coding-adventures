/** Shared public operations implemented by both linked-list variants. */
export interface LinkedList<T> extends Iterable<T> {
  readonly length: number;
  len(): number;
  get(index: number): T;
  set(index: number, value: T): void;
  prepend(value: T): void;
  append(value: T): void;
  insert(index: number, value: T): void;
  remove(index: number): T;
  popFront(): T;
  popBack(): T;
  clear(): void;
}

interface SinglyNode<T> {
  value: T;
  next: SinglyNode<T> | null;
}

interface DoublyNode<T> {
  value: T;
  prev: DoublyNode<T> | null;
  next: DoublyNode<T> | null;
}

function assertElementIndex(index: number, length: number): void {
  if (!Number.isInteger(index) || index < 0 || index >= length) {
    throw new RangeError(`index ${index} is outside [0, ${length})`);
  }
}

function assertInsertIndex(index: number, length: number): void {
  if (!Number.isInteger(index) || index < 0 || index > length) {
    throw new RangeError(`index ${index} is outside [0, ${length}]`);
  }
}

/**
 * Singly linked implementation. Nodes and links are runtime-private.
 * Iterator snapshots are copied at iterator acquisition.
 */
export class SinglyLinkedList<T> implements LinkedList<T> {
  #head: SinglyNode<T> | null = null;
  #tail: SinglyNode<T> | null = null;
  #length = 0;

  get length(): number {
    return this.#length;
  }

  len(): number {
    return this.#length;
  }

  get(index: number): T {
    return this.#nodeAt(index).value;
  }

  set(index: number, value: T): void {
    this.#nodeAt(index).value = value;
  }

  prepend(value: T): void {
    const node: SinglyNode<T> = { value, next: this.#head };
    this.#head = node;
    if (this.#tail === null) this.#tail = node;
    this.#length++;
  }

  append(value: T): void {
    const node: SinglyNode<T> = { value, next: null };
    if (this.#tail === null) this.#head = node;
    else this.#tail.next = node;
    this.#tail = node;
    this.#length++;
  }

  insert(index: number, value: T): void {
    assertInsertIndex(index, this.#length);
    if (index === 0) {
      this.prepend(value);
      return;
    }
    if (index === this.#length) {
      this.append(value);
      return;
    }
    const previous = this.#nodeAt(index - 1);
    previous.next = { value, next: previous.next };
    this.#length++;
  }

  remove(index: number): T {
    assertElementIndex(index, this.#length);
    if (index === 0) return this.popFront();
    const previous = this.#nodeAt(index - 1);
    const removed = previous.next!;
    previous.next = removed.next;
    if (removed === this.#tail) this.#tail = previous;
    removed.next = null;
    this.#length--;
    return removed.value;
  }

  popFront(): T {
    if (this.#head === null) throw new RangeError("cannot popFront from an empty LinkedList");
    const removed = this.#head;
    this.#head = removed.next;
    removed.next = null;
    this.#length--;
    if (this.#length === 0) this.#tail = null;
    return removed.value;
  }

  popBack(): T {
    if (this.#tail === null) throw new RangeError("cannot popBack from an empty LinkedList");
    if (this.#length === 1) return this.popFront();
    const previous = this.#nodeAt(this.#length - 2);
    const removed = this.#tail;
    previous.next = null;
    this.#tail = previous;
    this.#length--;
    return removed.value;
  }

  clear(): void {
    this.#head = null;
    this.#tail = null;
    this.#length = 0;
  }

  [Symbol.iterator](): Iterator<T> {
    const snapshot: T[] = [];
    let node = this.#head;
    while (node !== null) {
      snapshot.push(node.value);
      node = node.next;
    }
    return snapshot[Symbol.iterator]();
  }

  #nodeAt(index: number): SinglyNode<T> {
    assertElementIndex(index, this.#length);
    let node = this.#head!;
    for (let position = 0; position < index; position++) node = node.next!;
    return node;
  }
}

/**
 * Doubly linked implementation. Nodes and links are runtime-private.
 * Iterator snapshots are copied at iterator acquisition.
 */
export class DoublyLinkedList<T> implements LinkedList<T> {
  #head: DoublyNode<T> | null = null;
  #tail: DoublyNode<T> | null = null;
  #length = 0;

  get length(): number {
    return this.#length;
  }

  len(): number {
    return this.#length;
  }

  get(index: number): T {
    return this.#nodeAt(index).value;
  }

  set(index: number, value: T): void {
    this.#nodeAt(index).value = value;
  }

  prepend(value: T): void {
    const node: DoublyNode<T> = { value, prev: null, next: this.#head };
    if (this.#head === null) this.#tail = node;
    else this.#head.prev = node;
    this.#head = node;
    this.#length++;
  }

  append(value: T): void {
    const node: DoublyNode<T> = { value, prev: this.#tail, next: null };
    if (this.#tail === null) this.#head = node;
    else this.#tail.next = node;
    this.#tail = node;
    this.#length++;
  }

  insert(index: number, value: T): void {
    assertInsertIndex(index, this.#length);
    if (index === 0) {
      this.prepend(value);
      return;
    }
    if (index === this.#length) {
      this.append(value);
      return;
    }
    const next = this.#nodeAt(index);
    const previous = next.prev!;
    const node: DoublyNode<T> = { value, prev: previous, next };
    previous.next = node;
    next.prev = node;
    this.#length++;
  }

  remove(index: number): T {
    const removed = this.#nodeAt(index);
    this.#unlink(removed);
    return removed.value;
  }

  popFront(): T {
    if (this.#head === null) throw new RangeError("cannot popFront from an empty LinkedList");
    const removed = this.#head;
    this.#unlink(removed);
    return removed.value;
  }

  popBack(): T {
    if (this.#tail === null) throw new RangeError("cannot popBack from an empty LinkedList");
    const removed = this.#tail;
    this.#unlink(removed);
    return removed.value;
  }

  clear(): void {
    this.#head = null;
    this.#tail = null;
    this.#length = 0;
  }

  [Symbol.iterator](): Iterator<T> {
    const snapshot: T[] = [];
    let node = this.#head;
    while (node !== null) {
      snapshot.push(node.value);
      node = node.next;
    }
    return snapshot[Symbol.iterator]();
  }

  #nodeAt(index: number): DoublyNode<T> {
    assertElementIndex(index, this.#length);
    if (index <= Math.floor((this.#length - 1) / 2)) {
      let node = this.#head!;
      for (let position = 0; position < index; position++) node = node.next!;
      return node;
    }
    let node = this.#tail!;
    for (let position = this.#length - 1; position > index; position--) node = node.prev!;
    return node;
  }

  #unlink(node: DoublyNode<T>): void {
    if (node.prev === null) this.#head = node.next;
    else node.prev.next = node.next;
    if (node.next === null) this.#tail = node.prev;
    else node.next.prev = node.prev;
    node.prev = null;
    node.next = null;
    this.#length--;
  }
}

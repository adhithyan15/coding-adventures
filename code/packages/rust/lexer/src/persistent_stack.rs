//! # Persistent stack — a stack whose copies share structure (F12).
//!
//! F12's parser-driven lexing takes a [`LexerSnapshot`] before *every*
//! token. A snapshot has to remember two stacks: the group (mode) stack and
//! the template-substitution depths. With a `Vec`, every snapshot copies both
//! stacks, so `t` snapshots at nesting depth `d` cost `t × d` memory. Deeply
//! nested `${ … }` input with one snapshot per token reached hundreds of
//! megabytes from a few kilobytes of source.
//!
//! A *persistent* stack never changes a node once it is built. A push puts a
//! new node on top that points at the old top; a pop just moves the "top"
//! pointer down. Copying the stack copies one pointer:
//!
//! ```text
//!   s1 = [a, b]        s1.top ──▶ b ──▶ a
//!   s2 = s1.clone()    s2.top ──┘              (O(1): shares every node)
//!   s2.push(c)         s2.top ──▶ c ──▶ b ──▶ a
//!   s1.pop()           s1.top ──────────────▶ a
//! ```
//!
//! Each operation the lexer uses (`push`, `pop`, `last`, `len`, replacing
//! the top, `clone`) is O(1). Nodes are reference counted (`Rc`), so a node
//! lives as long as some stack can still reach it.
//!
//! One trap: dropping a long, unshared list through `Rc`'s own `Drop`
//! recurses once per node and overflows the call stack at a few hundred
//! thousand entries. [`PersistentStack`]'s `Drop` therefore unlinks the
//! nodes it owns alone in a loop, and stops at the first node another stack
//! still shares.
//!
//! [`LexerSnapshot`]: crate::grammar_lexer::LexerSnapshot

use std::fmt;
use std::rc::Rc;

/// One immutable cell: a value and the rest of the stack below it.
struct Node<T> {
    value: T,
    below: Option<Rc<Node<T>>>,
}

/// A stack with O(1) clone, push, pop and top access. See the module docs.
pub(crate) struct PersistentStack<T> {
    top: Option<Rc<Node<T>>>,
    /// Cached so `len()` is O(1); the list itself has no length field.
    len: usize,
}

impl<T> PersistentStack<T> {
    /// An empty stack.
    pub(crate) fn new() -> Self {
        PersistentStack { top: None, len: 0 }
    }

    /// A stack holding just `value`.
    pub(crate) fn single(value: T) -> Self {
        let mut stack = Self::new();
        stack.push(value);
        stack
    }

    /// Put `value` on top.
    pub(crate) fn push(&mut self, value: T) {
        let below = self.top.take();
        self.top = Some(Rc::new(Node { value, below }));
        self.len += 1;
    }

    /// Remove the top value; a no-op on an empty stack.
    ///
    /// A top node no other stack shares is unlinked before it is dropped,
    /// so dropping it never cascades down the list.
    pub(crate) fn pop(&mut self) {
        if let Some(node) = self.top.take() {
            self.top = match Rc::try_unwrap(node) {
                Ok(mut owned) => owned.below.take(),
                Err(shared) => shared.below.clone(),
            };
            self.len -= 1;
        }
    }

    /// The top value, if any.
    pub(crate) fn last(&self) -> Option<&T> {
        self.top.as_deref().map(|node| &node.value)
    }

    /// The number of values.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Whether the stack holds no values.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Remove every value.
    pub(crate) fn clear(&mut self) {
        // Assigning drops the old list through `Drop`, which is iterative.
        *self = Self::new();
    }

    /// The values from the top down.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        let mut next = self.top.as_deref();
        std::iter::from_fn(move || {
            let node = next?;
            next = node.below.as_deref();
            Some(&node.value)
        })
    }

    /// The address of every node, top down: lets tests prove that copies
    /// share their nodes instead of duplicating them.
    #[cfg(test)]
    pub(crate) fn node_addresses(&self) -> Vec<*const ()> {
        let mut out = Vec::with_capacity(self.len);
        let mut next = self.top.as_ref();
        while let Some(node) = next {
            out.push(Rc::as_ptr(node).cast::<()>());
            next = node.below.as_ref();
        }
        out
    }
}

impl<T: PartialEq> PersistentStack<T> {
    /// Replace the top value (F10 `set-mode`); a no-op on an empty stack.
    /// Setting the value already on top allocates nothing.
    pub(crate) fn replace_top(&mut self, value: T) {
        if self.last().is_some_and(|top| *top != value) {
            self.pop();
            self.push(value);
        }
    }
}

impl<T: Clone> PersistentStack<T> {
    /// The values bottom first, as a `Vec` would hold them (for tests).
    #[cfg(test)]
    pub(crate) fn to_vec(&self) -> Vec<T> {
        let mut out: Vec<T> = self.iter().cloned().collect();
        out.reverse();
        out
    }
}

impl<T> Clone for PersistentStack<T> {
    /// O(1): the copy shares every node.
    fn clone(&self) -> Self {
        PersistentStack {
            top: self.top.clone(),
            len: self.len,
        }
    }
}

impl<T> Default for PersistentStack<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Drop for PersistentStack<T> {
    /// Unlink the nodes this stack owns alone, one per loop turn, instead of
    /// letting `Rc` recurse down the list. Stops at the first shared node:
    /// its other owners still need it (and their own drop continues here).
    fn drop(&mut self) {
        let mut next = self.top.take();
        while let Some(node) = next {
            next = match Rc::try_unwrap(node) {
                Ok(mut owned) => owned.below.take(),
                Err(_shared) => None,
            };
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for PersistentStack<T> {
    /// Printed bottom first, like the `Vec` it replaces.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut values: Vec<&T> = self.iter().collect();
        values.reverse();
        f.debug_list().entries(values).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::PersistentStack;

    #[test]
    fn behaves_like_a_vec() {
        let mut s = PersistentStack::new();
        assert!(s.is_empty());
        s.pop(); // no-op
        s.push(1);
        s.push(2);
        s.push(3);
        assert_eq!((s.len(), s.last()), (3, Some(&3)));
        s.pop();
        assert_eq!(s.to_vec(), [1, 2]);
        s.replace_top(9);
        assert_eq!(s.to_vec(), [1, 9]);
        assert_eq!(format!("{s:?}"), "[1, 9]");
        s.clear();
        assert!(s.is_empty() && s.last().is_none());
        let mut empty: PersistentStack<i32> = PersistentStack::default();
        empty.replace_top(1); // no top to replace
        assert!(empty.is_empty());
    }

    #[test]
    fn copies_share_nodes_and_never_see_each_others_changes() {
        let mut a = PersistentStack::single("x");
        a.push("y");
        let b = a.clone();
        assert_eq!(a.node_addresses(), b.node_addresses());
        a.pop();
        a.push("z");
        assert_eq!(a.to_vec(), ["x", "z"]);
        assert_eq!(b.to_vec(), ["x", "y"]);
        // Only the new top is new; the bottom node is still shared.
        assert_eq!(a.node_addresses()[1], b.node_addresses()[1]);
        // Replacing the top with the value already there allocates nothing.
        let before = a.node_addresses();
        a.replace_top("z");
        assert_eq!(a.node_addresses(), before);
    }

    #[test]
    fn dropping_a_million_deep_stack_does_not_overflow() {
        // `Rc`'s own drop would recurse a million frames deep here, far past
        // a test thread's 2 MiB stack. (No thread with a smaller stack is
        // spawned: the capability analyzer counts that as `thread:spawn`.)
        let mut s = PersistentStack::new();
        for i in 0..1_000_000u32 {
            s.push(i);
        }
        let shared = s.clone();
        let mut half = s.clone();
        for _ in 0..500_000 {
            half.pop();
        }
        drop(s); // shares its top with `shared`: stops at once
        drop(shared); // unlinks the 500,000 nodes only it still holds
        assert_eq!(half.len(), 500_000);
        drop(half); // unlinks the rest
    }
}

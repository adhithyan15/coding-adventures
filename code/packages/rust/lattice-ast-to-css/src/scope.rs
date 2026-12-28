//! # Scope chain — lexical scoping for Lattice variables, mixins, and functions.
//!
//! # Why Scoping?
//!
//! CSS has no concept of scope — everything is global. But Lattice adds
//! variables, mixins, and functions, which need scoping rules to prevent
//! name collisions and enable local reasoning.
//!
//! Lattice uses **lexical (static) scoping**, meaning a variable's scope is
//! determined by where it appears in the source text, not by runtime call order.
//! This is the same model used by JavaScript, Python, and most modern languages.
//!
//! # How It Works
//!
//! Each `{ }` block in the source creates a new child scope. Variables declared
//! inside a block are local to that scope and its descendants. Looking up a
//! variable walks up the parent chain until the name is found:
//!
//! ```text
//! $color: red;               ← global scope (depth 0)
//! .parent {                  ← child scope (depth 1)
//!     $color: blue;          ← shadows the global $color
//!     color: $color;         → blue (found at depth 1)
//!     .child {               ← grandchild scope (depth 2)
//!         color: $color;     → blue (inherited from depth 1)
//!     }
//! }
//! .sibling {                 ← another child scope (depth 1)
//!     color: $color;         → red (global scope, not affected by .parent)
//! }
//! ```
//!
//! # Rust Implementation Notes: a persistent chain
//!
//! A child scope must see its parent's bindings as they were when the child
//! was made, and must be able to add its own without disturbing the parent.
//! Copying the whole chain gives that, but then every nested block costs as
//! much memory as everything declared above it: an 80 KB stylesheet with
//! large variables and a few dozen nested blocks asked for gigabytes, and the
//! process aborted.
//!
//! So the chain is **persistent**.  Each frame holds only its own bindings and
//! an `Arc` to its parent frame, and each binding is itself behind an `Arc`:
//!
//! ```text
//!   global ◀── .parent ◀── .child          child()  = one new empty frame
//!              ▲                           clone()  = one reference count
//!              └────────── .sibling        get()    = walk towards global
//! ```
//!
//! Writing to a frame that somebody else still refers to copies that one frame
//! first (copy-on-write, `Arc::make_mut`).  The other holders keep the old
//! frame, so they observe exactly what a deep copy would have shown them.  The
//! copy duplicates pointers, never values.
//!
//! An empty frame contributes nothing to any lookup, so `child()` links past
//! it.  A lookup therefore visits at most one frame per level that actually
//! declared something.
//!
//! # Bounding what is alive
//!
//! Sharing stops scopes from multiplying memory, but a stylesheet can still
//! declare many large variables.  A [`ScopeMeter`] counts the bytes of every
//! binding that is currently alive.  Each metered binding holds a lease which
//! gives its bytes back when the last frame referring to it is dropped.
//!
//! # Special Scoping Rules
//!
//! - **Mixin expansion**: creates a child scope of the caller's scope. Mixins
//!   can see the caller's variables, like closures in JavaScript.
//!
//! - **Function evaluation**: creates an **isolated** scope whose parent is the
//!   global scope, NOT the caller's scope. This prevents functions from
//!   accidentally depending on the call site.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::values::LatticeValue;

// ===========================================================================
// ScopeMeter
// ===========================================================================

/// What one binding costs beyond the text of its name and value: the map
/// slot, two reference-counted allocations and their headers.  Charging it
/// means that the byte limit also bounds the *number* of bindings.
pub(crate) const BINDING_OVERHEAD_BYTES: usize = 64;

/// Counts the bytes held by live scope bindings.
///
/// The transformer owns one and passes it to every binding it makes.  Clones
/// share the same counters.
#[derive(Debug, Clone, Default)]
pub(crate) struct ScopeMeter(Arc<MeterCounters>);

#[derive(Debug, Default)]
struct MeterCounters {
    live: AtomicUsize,
    peak: AtomicUsize,
}

impl ScopeMeter {
    /// Reserve `bytes`, or return `None` (reserving nothing) if that would
    /// take the live total over `limit`.
    pub(crate) fn lease(&self, bytes: usize, limit: usize) -> Option<Lease> {
        let live = self.0.live.load(Ordering::Relaxed).checked_add(bytes)?;
        if live > limit {
            return None;
        }
        self.0.live.store(live, Ordering::Relaxed);
        self.0.peak.fetch_max(live, Ordering::Relaxed);
        Some(Lease { meter: self.clone(), bytes })
    }

    /// The largest live total seen so far.
    pub(crate) fn peak(&self) -> usize {
        self.0.peak.load(Ordering::Relaxed)
    }
}

/// Bytes reserved on a [`ScopeMeter`]; dropping it returns them.
#[derive(Debug)]
pub(crate) struct Lease {
    meter: ScopeMeter,
    bytes: usize,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.meter.0.live.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

// ===========================================================================
// ScopeChain
// ===========================================================================

/// A node in the lexical scope chain.
///
/// A `ScopeChain` is a handle on one frame.  The frame holds:
/// - `bindings`: the names declared at this level, and nothing inherited.
/// - `parent`: the nearest enclosing frame that declared anything.
///
/// Cloning the handle and creating a child are both constant-time.  See the
/// module documentation for why the frames are shared.
#[derive(Debug, Clone)]
pub struct ScopeChain {
    frame: Arc<Frame>,
    /// Lexical nesting level.  Stored, because empty frames are linked past.
    depth: usize,
}

/// One level of the chain.  `Clone` is what copy-on-write runs: it duplicates
/// the map of pointers, not the names or values behind them.
#[derive(Debug, Clone, Default)]
struct Frame {
    bindings: HashMap<Arc<str>, Arc<Binding>>,
    parent: Option<Arc<Frame>>,
}

/// A bound value, shared by every frame copy that still holds it.
#[derive(Debug)]
struct Binding {
    value: ScopeValue,
    /// Present for bindings the transformer made; released on drop.
    _lease: Option<Lease>,
}

/// A value stored in a scope binding.
///
/// Scope bindings can hold either a fully-evaluated `LatticeValue` or an
/// unevaluated AST node (when a variable is bound to a complex value_list
/// that hasn't been evaluated yet). In the Rust port, we primarily use
/// `Evaluated` since we resolve values eagerly during expansion.
#[derive(Debug, Clone)]
pub enum ScopeValue {
    /// A fully evaluated Lattice value (number, dimension, string, etc.)
    Evaluated(LatticeValue),
    /// A raw CSS text string (used for value lists that couldn't be evaluated)
    Raw(String),
}

impl ScopeValue {
    /// Convert this scope value to a CSS text string for substitution.
    pub fn to_css_text(&self) -> String {
        self.css_text().into_owned()
    }

    /// The CSS text, borrowed when it is already stored as text.
    pub(crate) fn css_text(&self) -> Cow<'_, str> {
        match self {
            ScopeValue::Evaluated(v) => Cow::Owned(v.to_css_string()),
            ScopeValue::Raw(s) => Cow::Borrowed(s),
        }
    }

    /// About how many bytes a copy of this value takes, computed without
    /// making one, so that the copy can be paid for first.
    pub(crate) fn text_len(&self) -> usize {
        fn of(value: &LatticeValue) -> usize {
            match value {
                LatticeValue::String(s) | LatticeValue::Ident(s) | LatticeValue::Color(s) => {
                    s.len() + 2
                }
                LatticeValue::Dimension { unit, .. } => unit.len() + 24,
                LatticeValue::List(items) => items.iter().map(|v| of(v) + 2).sum(),
                LatticeValue::Map(entries) => {
                    entries.iter().map(|(k, v)| k.len() + of(v) + 4).sum()
                }
                LatticeValue::Number(_)
                | LatticeValue::Percentage(_)
                | LatticeValue::Bool(_)
                | LatticeValue::Null => 24,
            }
        }
        match self {
            ScopeValue::Evaluated(v) => of(v),
            ScopeValue::Raw(s) => s.len(),
        }
    }

    /// Get the LatticeValue if this is an Evaluated binding.
    pub fn as_lattice_value(&self) -> Option<&LatticeValue> {
        match self {
            ScopeValue::Evaluated(v) => Some(v),
            ScopeValue::Raw(_) => None,
        }
    }
}

impl ScopeChain {
    /// Create a new global scope (depth 0, no parent).
    ///
    /// The global scope holds all top-level variable declarations.
    /// All child scopes inherit from this scope via the parent chain.
    pub fn new() -> Self {
        ScopeChain {
            frame: Arc::new(Frame::default()),
            depth: 0,
        }
    }

    /// Create a child scope with `self` as parent.
    ///
    /// The child inherits all bindings from the parent chain via `get()`,
    /// but `set()` calls on the child only affect the child. This is how
    /// inner blocks get their own variables without affecting the outer scope.
    /// A later `set()` on the parent does not show through to the child.
    ///
    /// This takes constant time and memory however much the chain holds.
    ///
    /// # Example
    ///
    /// ```
    /// use coding_adventures_lattice_ast_to_css::scope::{ScopeChain, ScopeValue};
    /// use coding_adventures_lattice_ast_to_css::values::LatticeValue;
    ///
    /// let mut global = ScopeChain::new();
    /// global.set("$color".to_string(), ScopeValue::Raw("red".to_string()));
    ///
    /// let mut block = global.child();
    /// block.set("$color".to_string(), ScopeValue::Raw("blue".to_string()));
    ///
    /// assert_eq!(block.get("$color").unwrap().to_css_text(), "blue");  // local
    /// assert_eq!(global.get("$color").unwrap().to_css_text(), "red");  // unchanged
    /// ```
    pub fn child(&self) -> ScopeChain {
        // An empty frame can never answer a lookup, and copy-on-write means it
        // never will on this child's behalf, so link straight past it.
        let parent = if self.frame.bindings.is_empty() {
            self.frame.parent.clone()
        } else {
            Some(Arc::clone(&self.frame))
        };
        ScopeChain {
            frame: Arc::new(Frame { bindings: HashMap::new(), parent }),
            depth: self.depth + 1,
        }
    }

    /// Look up a name in this scope or any ancestor scope.
    ///
    /// Walks up the parent chain until the name is found. Returns `None`
    /// if the name isn't bound anywhere in the chain.
    ///
    /// This implements lexical scoping: a variable declared in an outer
    /// scope is visible in all inner scopes unless shadowed by a local binding.
    pub fn get(&self, name: &str) -> Option<&ScopeValue> {
        let mut frame: &Frame = &self.frame;
        loop {
            if let Some(binding) = frame.bindings.get(name) {
                return Some(&binding.value);
            }
            frame = frame.parent.as_deref()?;
        }
    }

    /// Bind a name to a value in **this** scope (not the parent's).
    ///
    /// Always creates or updates the binding at the current scope level.
    /// A child scope binding with the same name as a parent binding
    /// "shadows" the parent — the parent's binding is unchanged.
    pub fn set(&mut self, name: String, value: ScopeValue) {
        self.insert(&name, value, None);
    }

    /// [`set`](Self::set) for a binding whose bytes are already leased.
    pub(crate) fn set_leased(&mut self, name: &str, value: ScopeValue, lease: Lease) {
        self.insert(name, value, Some(lease));
    }

    fn insert(&mut self, name: &str, value: ScopeValue, lease: Option<Lease>) {
        // Copies this one frame if a child, clone or snapshot still holds it.
        Arc::make_mut(&mut self.frame)
            .bindings
            .insert(Arc::from(name), Arc::new(Binding { value, _lease: lease }));
    }

    /// How many entries the next write will have to copy: the size of this
    /// frame if it is shared, otherwise nothing.
    pub(crate) fn pending_copy_len(&self) -> usize {
        if Arc::strong_count(&self.frame) > 1 {
            self.frame.bindings.len()
        } else {
            0
        }
    }

    /// Check if a name exists anywhere in the scope chain.
    ///
    /// Returns `true` if the name is bound in this scope or any ancestor.
    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Check if a name exists in **this** scope only (not parents).
    ///
    /// Useful for detecting re-declarations and shadowing.
    pub fn has_local(&self, name: &str) -> bool {
        self.frame.bindings.contains_key(name)
    }

    /// Bind a name for a `!global` declaration.
    ///
    /// This writes to the frame it is called on, exactly like [`set`]: a child
    /// cannot reach back and change a frame it shares with its parent.  The
    /// transformer implements `!global` by calling this kind of write on the
    /// scope it keeps as the authoritative root.
    ///
    /// [`set`]: Self::set
    pub fn set_global(&mut self, name: String, value: ScopeValue) {
        self.set(name, value);
    }

    /// The nesting depth of this scope (0 = global).
    ///
    /// The global scope has depth 0. Each `child()` call adds 1.
    pub fn depth(&self) -> usize {
        self.depth
    }
}

impl Default for ScopeChain {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::LatticeValue;

    fn raw(s: &str) -> ScopeValue {
        ScopeValue::Raw(s.to_string())
    }

    #[test]
    fn test_global_scope_empty() {
        let scope = ScopeChain::new();
        assert!(scope.get("$x").is_none());
        assert_eq!(scope.depth(), 0);
    }

    #[test]
    fn test_set_and_get() {
        let mut scope = ScopeChain::new();
        scope.set("$color".to_string(), raw("red"));
        assert_eq!(scope.get("$color").unwrap().to_css_text(), "red");
    }

    #[test]
    fn test_child_inherits_parent() {
        let mut parent = ScopeChain::new();
        parent.set("$color".to_string(), raw("red"));

        let child = parent.child();
        // Child sees the parent's binding
        assert_eq!(child.get("$color").unwrap().to_css_text(), "red");
    }

    #[test]
    fn test_child_shadows_parent() {
        let mut parent = ScopeChain::new();
        parent.set("$color".to_string(), raw("red"));

        let mut child = parent.child();
        child.set("$color".to_string(), raw("blue"));

        // Child sees its own binding
        assert_eq!(child.get("$color").unwrap().to_css_text(), "blue");
        // Parent is unchanged
        assert_eq!(parent.get("$color").unwrap().to_css_text(), "red");
    }

    #[test]
    fn test_sibling_scopes_independent() {
        let mut parent = ScopeChain::new();
        parent.set("$color".to_string(), raw("red"));

        let mut sibling1 = parent.child();
        sibling1.set("$color".to_string(), raw("blue"));

        let mut sibling2 = parent.child();
        sibling2.set("$size".to_string(), raw("16px"));

        // Sibling2 sees parent's $color, not sibling1's
        assert_eq!(sibling2.get("$color").unwrap().to_css_text(), "red");
        // Sibling1 cannot see sibling2's $size
        assert!(sibling1.get("$size").is_none());
    }

    #[test]
    fn test_depth_tracking() {
        let parent = ScopeChain::new();
        assert_eq!(parent.depth(), 0);

        let child = parent.child();
        assert_eq!(child.depth(), 1);

        let grandchild = child.child();
        assert_eq!(grandchild.depth(), 2);
    }

    #[test]
    fn test_has_and_has_local() {
        let mut parent = ScopeChain::new();
        parent.set("$x".to_string(), raw("1"));

        let mut child = parent.child();
        child.set("$y".to_string(), raw("2"));

        // has() walks the chain
        assert!(child.has("$x"));
        assert!(child.has("$y"));
        assert!(!child.has("$z"));

        // has_local() only checks this scope
        assert!(!child.has_local("$x"));
        assert!(child.has_local("$y"));
    }

    #[test]
    fn test_evaluated_scope_value() {
        let v = ScopeValue::Evaluated(LatticeValue::Number(42.0));
        assert_eq!(v.to_css_text(), "42");
        assert!(v.as_lattice_value().is_some());
    }

    // The properties that keep hostile input cheap.  They are checked by
    // identity rather than by timing, so they cannot pass by being fast.

    #[test]
    fn test_child_and_clone_share_frames_and_values() {
        let mut root = ScopeChain::new();
        root.set("$big".to_string(), raw(&"a".repeat(1000)));
        let child = root.child();
        let copy = root.clone();
        assert!(Arc::ptr_eq(&root.frame, child.frame.parent.as_ref().unwrap()));
        assert!(Arc::ptr_eq(&root.frame, &copy.frame));
        assert!(std::ptr::eq(root.get("$big").unwrap(), child.get("$big").unwrap()));
    }

    #[test]
    fn test_write_after_sharing_is_invisible_to_earlier_holders() {
        let mut root = ScopeChain::new();
        root.set("$x".to_string(), raw("old"));
        root.set("$y".to_string(), raw("kept"));
        let child = root.child();
        let copy = root.clone();
        assert_eq!(root.pending_copy_len(), 2);
        root.set("$x".to_string(), raw("new"));
        root.set("$z".to_string(), raw("late"));

        assert_eq!(root.get("$x").unwrap().to_css_text(), "new");
        for earlier in [&child, &copy] {
            assert_eq!(earlier.get("$x").unwrap().to_css_text(), "old");
            assert!(!earlier.has("$z"));
        }
        // The frame was copied, the untouched value was not.
        assert!(std::ptr::eq(root.get("$y").unwrap(), copy.get("$y").unwrap()));
    }

    #[test]
    fn test_empty_frames_are_linked_past_but_still_counted() {
        let mut scope = ScopeChain::new();
        for _ in 0..50 {
            scope = scope.child();
        }
        assert_eq!(scope.depth(), 50);
        assert!(scope.frame.parent.is_none());
    }

    #[test]
    fn test_meter_releases_bytes_with_the_last_holder() {
        let meter = ScopeMeter::default();
        let mut scope = ScopeChain::new();
        scope.set_leased("$a", raw("1"), meter.lease(60, 100).unwrap());
        assert!(meter.lease(41, 100).is_none());
        let copy = scope.clone();
        scope.set_leased("$a", raw("2"), meter.lease(40, 100).unwrap());
        assert!(meter.lease(1, 100).is_none()); // the copy still holds 60
        drop(copy);
        drop(meter.lease(60, 100).expect("released"));
        assert_eq!(meter.peak(), 100);
    }
}

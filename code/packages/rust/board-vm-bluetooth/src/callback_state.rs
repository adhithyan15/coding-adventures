//! Reference-counted state shared with a foreign callback.
//!
//! The Objective-C delegate stores an opaque pointer while a registration
//! guard owns the corresponding `Rc::into_raw` count. A callback may acquire a
//! temporary strong count only while that registration count is still live.
//! This module does not know about Objective-C or decide when the foreign
//! registration is cleared; its caller must clear the foreign pointer before
//! dropping the registration guard.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Owns the strong count represented by a pointer installed in a foreign
/// callback slot.
pub(crate) struct CallbackRegistration<T> {
    raw: *const T,
}

impl<T> CallbackRegistration<T> {
    /// Create a foreign registration count from a live Rust owner.
    pub(crate) fn new(owner: &Rc<T>) -> Self {
        Self {
            raw: Rc::into_raw(Rc::clone(owner)),
        }
    }

    /// The opaque pointer to install in the foreign callback slot.
    pub(crate) const fn as_ptr(&self) -> *const T {
        self.raw
    }
}

impl<T> Drop for CallbackRegistration<T> {
    fn drop(&mut self) {
        // SAFETY: `new` created exactly one raw strong count. The caller must
        // clear the foreign registration before dropping this guard, and this
        // guard is not cloned, so the count is reclaimed exactly once.
        unsafe { drop(Rc::from_raw(self.raw)) };
    }
}

/// Acquire a callback-local owner from the pointer installed by a live
/// `CallbackRegistration`.
///
/// # Safety
///
/// `raw` must be the pointer from a `CallbackRegistration<T>` whose strong
/// count has not been reclaimed. The caller must serialize this operation
/// against registration teardown and must not use the pointer after the
/// registration becomes unavailable.
pub(crate) unsafe fn callback_owner<T>(raw: *const T) -> Option<Rc<T>> {
    if raw.is_null() {
        return None;
    }

    // SAFETY: the caller guarantees a live registration count for this exact
    // `Rc::into_raw` pointer. Incrementing creates the count that from_raw
    // below reconstructs for this callback's local Rc.
    unsafe { Rc::increment_strong_count(raw) };
    // SAFETY: increment_strong_count above created one raw strong count.
    Some(unsafe { Rc::from_raw(raw) })
}

/// Compare a freshly loaded foreign registration pointer with a live owner.
/// This deliberately does not dereference `current`; it is safe to use after
/// nested teardown has cleared the foreign slot.
pub(crate) fn callback_registration_matches<T>(current: *const T, owner: &Rc<T>) -> bool {
    current == Rc::as_ptr(owner)
}

/// Mutable callback state with short, fallible borrow scopes.
pub(crate) struct CallbackState<T> {
    value: RefCell<T>,
    borrow_conflict: Cell<bool>,
}

impl<T> CallbackState<T> {
    pub(crate) fn new(value: T) -> Self {
        Self {
            value: RefCell::new(value),
            borrow_conflict: Cell::new(false),
        }
    }

    /// Run a read-only operation without allowing the borrow to escape.
    pub(crate) fn with<R>(&self, operation: impl FnOnce(&T) -> R) -> Option<R> {
        match self.value.try_borrow() {
            Ok(value) => Some(operation(&value)),
            Err(_) => {
                self.borrow_conflict.set(true);
                None
            }
        }
    }

    /// Run a mutation without allowing the borrow to escape.
    pub(crate) fn with_mut<R>(&self, operation: impl FnOnce(&mut T) -> R) -> Option<R> {
        match self.value.try_borrow_mut() {
            Ok(mut value) => Some(operation(&mut value)),
            Err(_) => {
                self.borrow_conflict.set(true);
                None
            }
        }
    }

    /// Read and clear a borrow-conflict signal without borrowing `value`.
    pub(crate) fn take_borrow_conflict(&self) -> bool {
        self.borrow_conflict.replace(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell as TestCell;
    use std::rc::Weak;

    #[test]
    fn registration_and_callback_transfer_one_strong_count_each() {
        let owner = Rc::new(String::from("state"));
        let weak = Rc::downgrade(&owner);
        let registration = CallbackRegistration::new(&owner);
        assert_eq!(Rc::strong_count(&owner), 2);

        let callback = unsafe { callback_owner(registration.as_ptr()) }.unwrap();
        assert_eq!(Rc::strong_count(&owner), 3);
        assert_eq!(&*callback, "state");

        drop(registration);
        assert_eq!(Rc::strong_count(&owner), 2);
        drop(owner);
        assert!(weak.upgrade().is_some());
        drop(callback);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn callback_owner_refuses_null_without_touching_reference_counts() {
        let before = Rc::new(17usize);
        assert!(unsafe { callback_owner::<usize>(std::ptr::null()) }.is_none());
        assert_eq!(Rc::strong_count(&before), 1);
    }

    #[test]
    fn callback_state_scopes_borrows_and_latches_conflicts_without_panicking() {
        let state = Rc::new(CallbackState::new(0usize));
        let nested = Rc::clone(&state);
        let outer = state.with_mut(|value| {
            *value += 1;
            assert!(nested.with_mut(|inner| *inner += 100).is_none());
            *value
        });

        assert_eq!(outer, Some(1));
        assert!(state.take_borrow_conflict());
        assert!(!state.take_borrow_conflict());
        assert_eq!(state.with(|value| *value), Some(1));
    }

    #[test]
    fn owner_releases_its_borrow_before_a_callback_updates_state() {
        let owner = Rc::new(CallbackState::new(0usize));
        let registration = CallbackRegistration::new(&owner);

        // The owner snapshots/mutates state in a short closure, just as the
        // run-loop waiter does before dispatching a foreign callback.
        assert_eq!(owner.with_mut(|value| *value += 1), Some(()));
        let callback = unsafe { callback_owner(registration.as_ptr()) }.unwrap();
        assert_eq!(callback.with_mut(|value| *value += 10), Some(()));
        assert!(!owner.take_borrow_conflict());
        assert_eq!(owner.with(|value| *value), Some(11));
    }

    #[test]
    fn callback_owner_survives_registration_clear_until_callback_returns() {
        struct DropProbe(Rc<TestCell<usize>>);

        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }

        let drops = Rc::new(TestCell::new(0));
        let owner = Rc::new(DropProbe(Rc::clone(&drops)));
        let weak: Weak<DropProbe> = Rc::downgrade(&owner);
        let registration = CallbackRegistration::new(&owner);
        let callback = unsafe { callback_owner(registration.as_ptr()) }.unwrap();

        // Clearing the foreign slot precedes reclaiming its registration
        // count. The callback-local count keeps the allocation alive while
        // the owner is dropped, just as an outer selector can survive nested
        // teardown.
        assert!(callback_registration_matches(
            registration.as_ptr(),
            &callback
        ));
        drop(registration);
        assert!(!callback_registration_matches(std::ptr::null(), &callback));
        assert!(callback_registration_matches(
            Rc::as_ptr(&callback),
            &callback
        ));
        drop(owner);
        assert!(weak.upgrade().is_some());
        assert_eq!(drops.get(), 0);
        drop(callback);
        assert!(weak.upgrade().is_none());
    }
}

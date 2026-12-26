//! One copy of every name, however often a class file uses it (LANG110 SM18).
//!
//! A class file names things by constant-pool index, so a few bytes of code can
//! refer to 65535 characters of text:
//!
//! ```text
//!   ldc_w #7      3 bytes of code  ->  #7  String  -> #8  Utf8 (65535 chars)
//! ```
//!
//! If every such instruction (or every verifier type state) kept its own copy,
//! a 130 KB file would need gigabytes. So the loader keeps **one** `Rc<str>` per
//! distinct text and hands out clones of the pointer, which are 16 bytes each.
//!
//! Interning by *content* gives a second property the verifier relies on: two
//! equal names are the same allocation, so comparing them is a pointer
//! comparison. Parsed descriptors and derived array names are remembered for
//! the same reason: each is worked out once, not once per use.

use crate::types::{self, Type};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A parsed method descriptor, shared by every method and call that names it.
#[derive(Debug)]
pub(crate) struct Sig {
    pub params: Vec<Type>,
    /// `None` for `V`.
    pub ret: Option<Type>,
}

/// The identity of an interned name. Only meaningful for names from one
/// [`Names`], which keeps every one of them alive, so an address is not reused.
pub(crate) fn key(name: &Rc<str>) -> usize {
    Rc::as_ptr(name).cast::<u8>() as usize
}

#[derive(Debug, Default)]
pub(crate) struct Names {
    texts: HashSet<Rc<str>>,
    /// Descriptor identity to its parse; `None` for a bad descriptor.
    fields: HashMap<usize, Option<Type>>,
    methods: HashMap<usize, Option<Rc<Sig>>>,
    /// Array name identity to its reference element.
    elements: HashMap<usize, Option<Rc<str>>>,
    /// Element name identity to the array name.
    arrays: HashMap<usize, Rc<str>>,
}

impl Names {
    /// The one shared copy of `text`.
    pub(crate) fn intern(&mut self, text: &str) -> Rc<str> {
        if let Some(found) = self.texts.get(text) {
            return found.clone();
        }
        let made: Rc<str> = Rc::from(text);
        self.texts.insert(made.clone());
        made
    }

    pub(crate) fn field(&mut self, descriptor: &Rc<str>) -> Option<Type> {
        if let Some(known) = self.fields.get(&key(descriptor)) {
            return known.clone();
        }
        let parsed = types::parse_field(descriptor, self);
        self.fields.insert(key(descriptor), parsed.clone());
        parsed
    }

    pub(crate) fn method(&mut self, descriptor: &Rc<str>) -> Option<Rc<Sig>> {
        if let Some(known) = self.methods.get(&key(descriptor)) {
            return known.clone();
        }
        let parsed = types::parse_method(descriptor, self).map(Rc::new);
        self.methods.insert(key(descriptor), parsed.clone());
        parsed
    }

    /// The element class of the reference array `array` (`[J` and `Foo` have
    /// none), and the bytes newly kept to answer.
    pub(crate) fn element(&mut self, array: &Rc<str>) -> (Option<Rc<str>>, usize) {
        if let Some(known) = self.elements.get(&key(array)) {
            return (known.clone(), 0);
        }
        let element = types::element(array).map(|e| self.intern(e));
        self.elements.insert(key(array), element.clone());
        let bytes = element.as_ref().map_or(0, |e| e.len());
        (element, bytes)
    }

    /// The array class whose elements are `element`.
    pub(crate) fn array_of(&mut self, element: &Rc<str>) -> Rc<str> {
        if let Some(known) = self.arrays.get(&key(element)) {
            return known.clone();
        }
        let array = self.intern(&types::array_of(element));
        self.arrays.insert(key(element), array.clone());
        array
    }
}

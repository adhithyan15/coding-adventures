//! Descriptors, the shim class hierarchy, and reference assignability.
//!
//! The loader cannot read the real Java library, so every library class it may
//! meet has a row here naming its direct superclass (LANG110 SM11a). A merge or
//! check that needs a class with no row is `Unmodelled`.

use crate::intern::{Names, Sig};
use std::rc::Rc;

/// A field type from a descriptor (§4.3.2). `Ref` holds an internal class name
/// (`java/lang/String`) or an array descriptor (`[J`), which is also how a
/// `CONSTANT_Class` entry spells an array. The name is interned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Type {
    /// `int`, and the four types the verifier treats as `int` (§4.10.2).
    Int(u8),
    Float,
    Long,
    Double,
    Ref(Rc<str>),
}

impl Type {
    /// How many stack words or local slots a value takes.
    pub(crate) fn words(&self) -> usize {
        match self {
            Type::Long | Type::Double => 2,
            _ => 1,
        }
    }
}

/// The most dimensions an array type may have (§4.3.2).
const MAX_DIMENSIONS: usize = 255;

/// Is `s` a binary class name in internal form (§4.2.1): non-empty unqualified
/// names joined by `/`?
pub(crate) fn binary_name(s: &str) -> bool {
    s.split('/').all(|part| !part.is_empty() && !part.contains(['.', ';', '[']))
}

/// How many `[` a name starts with.
pub(crate) fn dimensions(name: &str) -> usize {
    name.bytes().take_while(|b| *b == b'[').count()
}

/// The element class of a reference array: `[Lx;` gives `x`, `[[I` gives `[I`,
/// and `[I` or a class name give nothing. A slice of the name: no copy.
pub(crate) fn element(array: &str) -> Option<&str> {
    let rest = array.strip_prefix('[')?;
    if rest.starts_with('[') {
        return Some(rest);
    }
    rest.strip_prefix('L')?.strip_suffix(';')
}

/// Parse one field type from the front of `s`, returning the rest.
fn field_type<'a>(s: &'a str, names: &mut Names) -> Option<(Type, &'a str)> {
    let first = *s.as_bytes().first()?;
    let rest = s.get(1..)?;
    Some(match first {
        b'B' | b'C' | b'S' | b'Z' | b'I' => (Type::Int(first), rest),
        b'F' => (Type::Float, rest),
        b'J' => (Type::Long, rest),
        b'D' => (Type::Double, rest),
        b'L' => {
            let (name, rest) = rest.split_once(';')?;
            binary_name(name).then_some(())?;
            (Type::Ref(names.intern(name)), rest)
        }
        b'[' => {
            let depth = dimensions(s);
            (depth <= MAX_DIMENSIONS).then_some(())?;
            let (_, after) = field_type(s.get(depth..)?, names)?;
            let length = s.len() - after.len();
            (Type::Ref(names.intern(s.get(..length)?)), after)
        }
        _ => return None,
    })
}

/// A whole field descriptor.
pub(crate) fn parse_field(s: &str, names: &mut Names) -> Option<Type> {
    field_type(s, names).filter(|(_, rest)| rest.is_empty()).map(|(t, _)| t)
}

/// A method descriptor.
pub(crate) fn parse_method(s: &str, names: &mut Names) -> Option<Sig> {
    let (mut inside, ret) = s.strip_prefix('(')?.split_once(')')?;
    let mut params = Vec::new();
    let mut words = 0;
    while !inside.is_empty() {
        let (t, rest) = field_type(inside, names)?;
        // §4.3.3: parameters take at most 255 words.
        words += t.words();
        (words <= 255).then_some(())?;
        params.push(t);
        inside = rest;
    }
    let ret = if ret == "V" { None } else { Some(parse_field(ret, names)?) };
    Some(Sig { params, ret })
}

pub(crate) const OBJECT: &str = "java/lang/Object";
pub(crate) const STRING: &str = "java/lang/String";
pub(crate) const THROWABLE: &str = "java/lang/Throwable";
pub(crate) const RUNTIME_EXCEPTION: &str = "java/lang/RuntimeException";
pub(crate) const INTEGER: &str = "java/lang/Integer";
pub(crate) const PRINT_STREAM: &str = "java/io/PrintStream";

/// `(class, direct superclass)`. Every chain ends at `java/lang/Object`.
const SUPERCLASSES: &[(&str, &str)] = &[
    (STRING, OBJECT),
    (THROWABLE, OBJECT),
    ("java/lang/Exception", THROWABLE),
    (RUNTIME_EXCEPTION, "java/lang/Exception"),
    // Platform exceptions the machine can raise, so a handler can match them.
    ("java/lang/ArithmeticException", RUNTIME_EXCEPTION),
    ("java/lang/ArrayStoreException", RUNTIME_EXCEPTION),
    ("java/lang/ClassCastException", RUNTIME_EXCEPTION),
    ("java/lang/NegativeArraySizeException", RUNTIME_EXCEPTION),
    ("java/lang/NullPointerException", RUNTIME_EXCEPTION),
    ("java/lang/IndexOutOfBoundsException", RUNTIME_EXCEPTION),
    ("java/lang/ArrayIndexOutOfBoundsException", "java/lang/IndexOutOfBoundsException"),
    ("java/lang/StringIndexOutOfBoundsException", "java/lang/IndexOutOfBoundsException"),
    ("java/lang/Number", OBJECT),
    (INTEGER, "java/lang/Number"),
    ("java/lang/System", OBJECT),
    ("java/lang/Math", OBJECT),
    ("java/lang/Double", "java/lang/Number"),
    ("java/io/OutputStream", OBJECT),
    ("java/io/FilterOutputStream", "java/io/OutputStream"),
    (PRINT_STREAM, "java/io/FilterOutputStream"),
    ("env/BasicRuntime", OBJECT),
    ("env/BFRuntime", OBJECT),
];

pub(crate) fn superclass(name: &str) -> Option<&'static str> {
    SUPERCLASSES.iter().find(|(c, _)| *c == name).map(|(_, s)| *s)
}

/// Equal names. Interned names are the same allocation, so the address test
/// usually answers without reading a name that may be 65535 bytes long.
fn same(a: &str, b: &str) -> bool {
    std::ptr::eq(a, b) || a == b
}

/// The class and its superclasses, ending at `Object`; `None` if any is unknown.
fn chain<'a>(name: &'a str, this: &str) -> Option<Vec<&'a str>> {
    let mut out = vec![name];
    if same(name, this) {
        out.push(OBJECT);
        return Some(out);
    }
    let mut at = name;
    while at != OBJECT {
        at = superclass(at)?;
        out.push(at);
    }
    Some(out)
}

/// May `to`, a class that is not a supertype by any row, be ruled out?
///
/// Only when `to` has a row (or is `Object`, or is the class being loaded, which
/// nothing else extends). A name with no row may be an **interface**, which
/// HotSpot's inferring verifier treats as `Object` and which a value may well
/// implement, so the answer there is "unknown" (SM11a).
fn not_a(to: &str, this: &str) -> Option<bool> {
    (to == OBJECT || same(to, this) || superclass(to).is_some()).then_some(false)
}

/// Can a reference of class `from` be used where `to` is wanted?
/// `None` when the answer needs a class the machine has no row for.
///
/// Arrays of references are covariant; primitive arrays are exact. The common
/// dimensions are stripped in one step, so a 255-dimensional array of a very
/// long name costs one comparison, not 255.
///
/// | `from`   | `to`      | after stripping     | answer          |
/// |----------|-----------|---------------------|-----------------|
/// | `[[I`    | `[Object` | `[I` vs `Object`    | yes             |
/// | `[I`     | `[Object` | `I` vs `Object`     | no              |
/// | `[x`     | `[[x`     | `x` vs `[x`         | no              |
/// | `[x`     | `[y`      | `x` vs `y`          | as for classes  |
pub(crate) fn assignable(from: &str, to: &str, this: &str) -> Option<bool> {
    if same(from, to) || to == OBJECT {
        return Some(true);
    }
    let (depth_from, depth_to) = (dimensions(from), dimensions(to));
    if depth_from == 0 {
        // A class is never an array.
        if depth_to > 0 {
            return Some(false);
        }
        return if chain(from, this)?.iter().any(|c| same(c, to)) { Some(true) } else { not_a(to, this) };
    }
    if depth_to == 0 {
        return not_a(to, this);
    }
    let common = depth_from.min(depth_to);
    let (from, to) = (from.get(common..)?, to.get(common..)?);
    // One letter left over is a primitive element type.
    if from.len() == 1 || to.len() == 1 || to.starts_with('[') {
        return Some(same(from, to));
    }
    let wanted = to.strip_prefix('L')?.strip_suffix(';')?;
    if from.starts_with('[') {
        return if wanted == OBJECT { Some(true) } else { not_a(wanted, this) };
    }
    assignable(from.strip_prefix('L')?.strip_suffix(';')?, wanted, this)
}

/// The array class whose elements are `element`.
pub(crate) fn array_of(element: &str) -> String {
    if element.starts_with('[') {
        format!("[{element}")
    } else {
        format!("[L{element};")
    }
}

/// The first common superclass of two class names (not arrays).
fn common_class<'a>(a: &'a str, b: &'a str, this: &str) -> Option<&'a str> {
    let other = chain(b, this)?;
    chain(a, this)?.into_iter().find(|c| other.iter().any(|o| same(o, c)))
}

/// The first common superclass of two reference types (§4.10.2.2). Reference
/// arrays merge element by element; other unequal array types give `Object`.
pub(crate) fn merge(a: &Rc<str>, b: &Rc<str>, this: &str, names: &mut Names) -> Option<Rc<str>> {
    if same(a, b) {
        return Some(a.clone());
    }
    let common = dimensions(a).min(dimensions(b));
    let (x, y) = (a.get(common..)?, b.get(common..)?);
    let (depth, base) = if common == 0 {
        let arrays = x.starts_with('[') || y.starts_with('[');
        (0, if arrays { OBJECT } else { common_class(x, y, this)? })
    } else if x.len() == 1 || y.len() == 1 {
        // A primitive array meets something else one level up.
        (common - 1, OBJECT)
    } else if x.starts_with('[') || y.starts_with('[') {
        (common, OBJECT)
    } else {
        let (x, y) = (x.strip_prefix('L')?.strip_suffix(';')?, y.strip_prefix('L')?.strip_suffix(';')?);
        (common, common_class(x, y, this)?)
    };
    if depth == 0 {
        return Some(names.intern(base));
    }
    let mut merged = "[".repeat(depth - 1);
    merged.push_str(&array_of(base));
    Some(names.intern(&merged))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignability_by_shape() {
        let cases: &[(&str, &str, Option<bool>)] = &[
            (STRING, OBJECT, Some(true)),
            (STRING, THROWABLE, Some(false)),
            (STRING, "T", Some(false)),
            // A target with no row may be an interface.
            (STRING, "java/lang/CharSequence", None),
            ("T", "x/Y", None),
            ("x/Y", THROWABLE, None),
            (STRING, "[I", Some(false)),
            ("[I", "java/lang/Cloneable", None),
            ("[I", STRING, Some(false)),
            ("[I", OBJECT, Some(true)),
            ("[I", "[J", Some(false)),
            ("[I", "[Ljava/lang/Object;", Some(false)),
            ("[[I", "[Ljava/lang/Object;", Some(true)),
            ("[[I", "[Ljava/lang/String;", Some(false)),
            ("[[I", "[[Ljava/lang/Object;", Some(false)),
            ("[Ljava/lang/String;", "[Ljava/lang/Object;", Some(true)),
            ("[Ljava/lang/Object;", "[[Ljava/lang/Object;", Some(false)),
            ("[Ljava/lang/String;", "[Ljava/lang/CharSequence;", None),
            ("[[I", "[Ljava/lang/Cloneable;", None),
        ];
        for (from, to, want) in cases {
            assert_eq!(assignable(from, to, "T"), *want, "{from} to {to}");
        }
    }

    #[test]
    fn merging_by_shape() {
        let cases: &[(&str, &str, &str)] = &[
            (STRING, INTEGER, OBJECT),
            ("[I", "[J", OBJECT),
            ("[I", STRING, OBJECT),
            ("[[I", "[[J", "[Ljava/lang/Object;"),
            ("[[I", "[Ljava/lang/String;", "[Ljava/lang/Object;"),
            ("[[Ljava/lang/String;", "[Ljava/lang/String;", "[Ljava/lang/Object;"),
            ("[Ljava/lang/String;", "[Ljava/lang/Integer;", "[Ljava/lang/Object;"),
            ("[[Ljava/lang/String;", "[[Ljava/lang/Integer;", "[[Ljava/lang/Object;"),
        ];
        let mut names = Names::default();
        for (a, b, want) in cases {
            let (a_name, b_name) = (names.intern(a), names.intern(b));
            for (x, y) in [(&a_name, &b_name), (&b_name, &a_name)] {
                assert_eq!(merge(x, y, "T", &mut names).as_deref(), Some(*want), "{a} and {b}");
            }
        }
    }
}

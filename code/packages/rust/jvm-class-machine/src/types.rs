//! Descriptors, the shim class hierarchy, and reference assignability.
//!
//! The loader cannot read the real Java library, so every library class it may
//! meet has a row here naming its direct superclass (LANG110 SM11a). A merge or
//! check that needs a class with no row is `Unmodelled`.

/// A field type from a descriptor (§4.3.2). `Ref` holds an internal class name
/// (`java/lang/String`) or an array descriptor (`[J`), which is also how a
/// `CONSTANT_Class` entry spells an array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Type {
    /// `int`, and the four types the verifier treats as `int` (§4.10.2).
    Int(u8),
    Float,
    Long,
    Double,
    Ref(String),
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

/// Parse one field type from the front of `s`, returning the rest.
fn field_type(s: &str) -> Option<(Type, &str)> {
    let first = *s.as_bytes().first()?;
    let rest = s.get(1..)?;
    Some(match first {
        b'B' | b'C' | b'S' | b'Z' | b'I' => (Type::Int(first), rest),
        b'F' => (Type::Float, rest),
        b'J' => (Type::Long, rest),
        b'D' => (Type::Double, rest),
        b'L' => {
            let (name, rest) = rest.split_once(';')?;
            (!name.is_empty() && !name.contains(['.', '['])).then_some(())?;
            (Type::Ref(name.to_string()), rest)
        }
        b'[' => {
            let dimensions = s.bytes().take_while(|b| *b == b'[').count();
            (dimensions <= 255).then_some(())?;
            let (_, after) = field_type(s.get(dimensions..)?)?;
            let length = s.len() - after.len();
            (Type::Ref(s.get(..length)?.to_string()), after)
        }
        _ => return None,
    })
}

/// A whole field descriptor.
pub(crate) fn parse_field(s: &str) -> Option<Type> {
    field_type(s).filter(|(_, rest)| rest.is_empty()).map(|(t, _)| t)
}

/// A method descriptor: parameters, and the return type (`None` for `V`).
pub(crate) fn parse_method(s: &str) -> Option<(Vec<Type>, Option<Type>)> {
    let (mut inside, ret) = s.strip_prefix('(')?.split_once(')')?;
    let mut params = Vec::new();
    while !inside.is_empty() {
        let (t, rest) = field_type(inside)?;
        params.push(t);
        inside = rest;
    }
    // §4.3.3: parameters take at most 255 words.
    (params.iter().map(Type::words).sum::<usize>() <= 255).then_some(())?;
    let ret = if ret == "V" { None } else { Some(parse_field(ret)?) };
    Some((params, ret))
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

/// The class and its superclasses, ending at `Object`; `None` if any is unknown.
pub(crate) fn chain(name: &str, this: &str) -> Option<Vec<String>> {
    let mut out = vec![name.to_string()];
    if name == this {
        out.push(OBJECT.to_string());
        return Some(out);
    }
    let mut at = name;
    while at != OBJECT {
        at = superclass(at)?;
        out.push(at.to_string());
    }
    Some(out)
}

/// Can a reference of class `from` be used where `to` is wanted?
/// `None` when the answer needs a class the machine has no row for.
pub(crate) fn assignable(from: &str, to: &str, this: &str) -> Option<bool> {
    if from == to || to == OBJECT {
        return Some(true);
    }
    if let Some(element) = from.strip_prefix('[') {
        // Arrays of references are covariant; primitive arrays are exact.
        let (Some(wanted), Some(Type::Ref(element))) = (to.strip_prefix('['), parse_field(element)) else {
            return Some(false);
        };
        let Some(Type::Ref(wanted)) = parse_field(wanted) else { return Some(false) };
        return assignable(&element, &wanted, this);
    }
    if to.starts_with('[') {
        return Some(false);
    }
    Some(chain(from, this)?.iter().any(|c| c == to))
}

/// The array class whose elements are `element`.
pub(crate) fn array_of(element: &str) -> String {
    if element.starts_with('[') {
        format!("[{element}")
    } else {
        format!("[L{element};")
    }
}

/// The first common superclass of two reference types (§4.10.2.2). Reference
/// arrays merge element by element; other unequal array types give `Object`.
pub(crate) fn merge(a: &str, b: &str, this: &str) -> Option<String> {
    if a == b {
        return Some(a.to_string());
    }
    if let (Some(x), Some(y)) = (a.strip_prefix('['), b.strip_prefix('[')) {
        return Some(match (parse_field(x), parse_field(y)) {
            (Some(Type::Ref(x)), Some(Type::Ref(y))) => array_of(&merge(&x, &y, this)?),
            _ => OBJECT.to_string(),
        });
    }
    if a.starts_with('[') || b.starts_with('[') {
        return Some(OBJECT.to_string());
    }
    let other = chain(b, this)?;
    chain(a, this)?.into_iter().find(|c| other.contains(c))
}

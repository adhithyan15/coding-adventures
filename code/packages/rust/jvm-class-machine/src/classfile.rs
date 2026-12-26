//! The class-file reader (JVMS §4.1 to §4.7).
//!
//! ```text
//!   u4 magic  u2 minor  u2 major
//!   constant_pool   (1-based; long and double take two slots)
//!   access_flags  this_class  super_class  interfaces
//!   fields   methods   attributes
//! ```
//!
//! This stage checks shapes and indices only. It keeps the constant pool as it
//! was written; [`crate::decode`] gives the entries meaning.

use crate::error::{reject, unmodelled, LoadCode, LoadError};
use crate::intern::{key, Names};
use crate::types;
use std::collections::HashSet;
use std::rc::Rc;

/// One constant-pool slot. `Gap` is slot 0 and the slot after a long or double.
#[derive(Debug, Clone)]
pub(crate) enum Const {
    Gap,
    /// Modified UTF-8, decoded to Java's UTF-16 code units (§4.4.7).
    Utf8(Rc<[u16]>),
    Integer(i32),
    Long(i64),
    Double(u64),
    Class(u16),
    String(u16),
    Fieldref(u16, u16),
    Methodref(u16, u16),
    NameAndType(u16, u16),
}

#[derive(Debug)]
pub(crate) struct Handler {
    pub start: u16,
    pub end: u16,
    pub target: u16,
    /// Constant-pool index of the class caught, or 0 for any throwable.
    pub catch: u16,
}

#[derive(Debug)]
pub(crate) struct Code {
    pub max_stack: u16,
    pub max_locals: u16,
    pub bytes: Vec<u8>,
    pub handlers: Vec<Handler>,
}

#[derive(Debug)]
pub(crate) struct Method {
    pub name: Rc<str>,
    pub descriptor: Rc<str>,
    pub code: Code,
}

#[derive(Debug)]
pub(crate) struct Field {
    pub name: Rc<str>,
    pub descriptor: Rc<str>,
}

#[derive(Debug)]
pub(crate) struct ClassFile {
    pub pool: Vec<Const>,
    /// The interned text of each `Utf8` slot, by index (`None` for other slots
    /// and for text with a lone surrogate, which no name may have).
    texts: Vec<Option<Rc<str>>>,
    pub this_name: Rc<str>,
    pub fields: Vec<Field>,
    pub methods: Vec<Method>,
}

const ACC_PUBLIC: u16 = 0x0001;
const ACC_PRIVATE: u16 = 0x0002;
const ACC_STATIC: u16 = 0x0008;
const ACC_SUPER: u16 = 0x0020;

/// A cursor that fails, rather than panics, at the end of the bytes.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], LoadError> {
        match self.at.checked_add(n).and_then(|end| self.bytes.get(self.at..end)) {
            Some(slice) => {
                self.at += n;
                Ok(slice)
            }
            None => reject(LoadCode::Format, "", self.at, "truncated class file"),
        }
    }
    fn u1(&mut self) -> Result<u8, LoadError> {
        Ok(self.take(1)?[0])
    }
    fn u2(&mut self) -> Result<u16, LoadError> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn u4(&mut self) -> Result<u32, LoadError> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u8(&mut self) -> Result<u64, LoadError> {
        Ok((u64::from(self.u4()?) << 32) | u64::from(self.u4()?))
    }
}

/// Decode modified UTF-8 (§4.4.7): U+0000 is `C0 80`, no byte is zero, and a
/// supplementary character is two three-byte surrogates.
fn modified_utf8(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut it = bytes.iter().copied();
    let continuation = |it: &mut dyn Iterator<Item = u8>| it.next().filter(|b| b & 0xC0 == 0x80).map(|b| u16::from(b & 0x3F));
    while let Some(a) = it.next() {
        let unit = match a {
            0x01..=0x7F => u16::from(a),
            0xC0..=0xDF => {
                let unit = (u16::from(a & 0x1F) << 6) | continuation(&mut it)?;
                // Overlong forms are refused, except `C0 80` for U+0000.
                (unit == 0 || unit >= 0x80).then_some(unit)?
            }
            0xE0..=0xEF => {
                let high = continuation(&mut it)?;
                let unit = (u16::from(a & 0x0F) << 12) | (high << 6) | continuation(&mut it)?;
                (unit >= 0x800).then_some(unit)?
            }
            _ => return None,
        };
        out.push(unit);
    }
    Some(out)
}

impl ClassFile {
    pub(crate) fn utf8(&self, index: u16) -> Result<&Rc<[u16]>, LoadError> {
        match self.pool.get(usize::from(index)) {
            Some(Const::Utf8(s)) => Ok(s),
            _ => reject(LoadCode::ConstantPool, "", usize::from(index), "expected a Utf8 entry"),
        }
    }

    /// A Utf8 entry used as a name or descriptor.
    pub(crate) fn text(&self, index: u16) -> Result<Rc<str>, LoadError> {
        self.utf8(index)?;
        match self.texts.get(usize::from(index)) {
            Some(Some(text)) => Ok(text.clone()),
            _ => reject(LoadCode::ConstantPool, "", usize::from(index), "a name with a lone surrogate"),
        }
    }

    pub(crate) fn class_name(&self, index: u16) -> Result<Rc<str>, LoadError> {
        match self.pool.get(usize::from(index)) {
            Some(Const::Class(name)) => self.text(*name),
            _ => reject(LoadCode::ConstantPool, "", usize::from(index), "expected a Class entry"),
        }
    }

    /// `(class, name, descriptor)` of a field or method reference.
    #[allow(clippy::type_complexity)]
    pub(crate) fn member(&self, class: u16, name_and_type: u16) -> Result<(Rc<str>, Rc<str>, Rc<str>), LoadError> {
        match self.pool.get(usize::from(name_and_type)) {
            Some(Const::NameAndType(n, d)) => Ok((self.class_name(class)?, self.text(*n)?, self.text(*d)?)),
            _ => reject(LoadCode::ConstantPool, "", usize::from(name_and_type), "expected a NameAndType entry"),
        }
    }

    /// Every entry is well formed and every cross-reference points at an entry
    /// of the right kind, including entries no instruction uses (LANG110 SM07).
    fn check_pool(&self, names: &mut Names) -> Result<(), LoadError> {
        // Many entries may name one text: check each text once.
        let (mut classes, mut members) = (HashSet::new(), HashSet::new());
        for entry in &self.pool {
            match entry {
                Const::Class(n) => {
                    let name = self.text(*n)?;
                    // §4.4.1: a binary name, or an array descriptor.
                    let ok = !classes.insert(key(&name))
                        || if name.starts_with('[') {
                            names.field(&name).is_some()
                        } else {
                            types::binary_name(&name)
                        };
                    if !ok {
                        return reject(LoadCode::Descriptor, "", usize::from(*n), "bad class name");
                    }
                }
                Const::String(n) => {
                    self.utf8(*n)?;
                }
                // §4.4.6: an unqualified name (or `<init>`, `<clinit>`) and a
                // field or method descriptor.
                Const::NameAndType(n, d) => {
                    let (name, descriptor) = (self.text(*n)?, self.text(*d)?);
                    if members.insert((key(&name), 0)) && !member_name_ok(&name, true) && !member_name_ok(&name, false) {
                        return reject(LoadCode::Descriptor, "", usize::from(*n), "bad member name");
                    }
                    if names.field(&descriptor).is_none() && names.method(&descriptor).is_none() {
                        return reject(LoadCode::Descriptor, "", usize::from(*d), "bad NameAndType descriptor");
                    }
                }
                // §4.4.2: a referenced descriptor must be of the right kind even
                // if no instruction uses the entry. HotSpot checks this.
                Const::Fieldref(c, nt) => {
                    let (_, _, descriptor) = self.member(*c, *nt)?;
                    if names.field(&descriptor).is_none() {
                        return reject(LoadCode::Descriptor, "", usize::from(*nt), "bad field reference descriptor");
                    }
                }
                Const::Methodref(c, nt) => {
                    let (_, _, descriptor) = self.member(*c, *nt)?;
                    if names.method(&descriptor).is_none() {
                        return reject(LoadCode::Descriptor, "", usize::from(*nt), "bad method reference descriptor");
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn constant_pool(r: &mut Reader<'_>) -> Result<Vec<Const>, LoadError> {
    let count = usize::from(r.u2()?);
    let mut pool = vec![Const::Gap];
    while pool.len() < count {
        let at = r.at;
        let (entry, wide) = match r.u1()? {
            1 => {
                let length = usize::from(r.u2()?);
                match modified_utf8(r.take(length)?) {
                    Some(s) => (Const::Utf8(s.into()), false),
                    None => return reject(LoadCode::ConstantPool, "", at, "bad modified UTF-8"),
                }
            }
            3 => (Const::Integer(r.u4()? as i32), false),
            5 => (Const::Long(r.u8()? as i64), true),
            6 => (Const::Double(r.u8()?), true),
            7 => (Const::Class(r.u2()?), false),
            8 => (Const::String(r.u2()?), false),
            9 => (Const::Fieldref(r.u2()?, r.u2()?), false),
            10 => (Const::Methodref(r.u2()?, r.u2()?), false),
            12 => (Const::NameAndType(r.u2()?, r.u2()?), false),
            // Float, InterfaceMethodref, MethodHandle, …: real tags we do not model.
            tag @ (4 | 11 | 15..=20) => return unmodelled(format!("constant-pool tag {tag}"), "", at),
            tag => return reject(LoadCode::ConstantPool, "", at, format!("unknown constant-pool tag {tag}")),
        };
        pool.push(entry);
        if wide {
            pool.push(Const::Gap);
        }
    }
    if pool.len() != count || count == 0 {
        return reject(LoadCode::ConstantPool, "", r.at, "a long or double runs past the pool count");
    }
    Ok(pool)
}

/// Read a `Code` attribute body.
fn code_attribute(body: &[u8], method: &str) -> Result<Code, LoadError> {
    let mut r = Reader { bytes: body, at: 0 };
    let max_stack = r.u2()?;
    let max_locals = r.u2()?;
    let length = r.u4()?;
    // §4.7.3: code_length is greater than zero and less than 65536.
    if length == 0 || length > 65_535 {
        return reject(LoadCode::Structure, method, 0, format!("code length {length}"));
    }
    let bytes = r.take(length as usize)?.to_vec();
    let mut handlers = Vec::new();
    for _ in 0..r.u2()? {
        handlers.push(Handler { start: r.u2()?, end: r.u2()?, target: r.u2()?, catch: r.u2()? });
    }
    if r.u2()? != 0 {
        // StackMapTable included: at version 49 it is ignored by HotSpot, and
        // we do not check one (LANG110 SM11, SM13).
        return unmodelled("attribute nested in Code", method, 0);
    }
    if r.at != body.len() {
        return reject(LoadCode::Structure, method, 0, "Code attribute length disagrees with its contents");
    }
    Ok(Code { max_stack, max_locals, bytes, handlers })
}

/// §4.2.2: an unqualified name has no `. ; [ /`, and a method name also has no
/// `< >` unless it is `<init>` or `<clinit>`.
fn member_name_ok(name: &str, method: bool) -> bool {
    if method && (name == "<init>" || name == "<clinit>") {
        return true;
    }
    !name.is_empty() && !name.contains(['.', ';', '[', '/']) && !(method && name.contains(['<', '>']))
}

pub(crate) fn parse(bytes: &[u8]) -> Result<(ClassFile, Names), LoadError> {
    let mut r = Reader { bytes, at: 0 };
    if r.u4()? != 0xCAFE_BABE {
        return reject(LoadCode::Format, "", 0, "bad magic");
    }
    let minor = r.u2()?;
    let major = r.u2()?;
    if major >= 50 {
        // These use the StackMapTable type checker (SM11).
        return unmodelled(format!("class version {major}"), "", 4);
    }
    if major < 45 || (major > 45 && minor != 0) {
        return reject(LoadCode::Format, "", 4, format!("unsupported version {major}.{minor}"));
    }
    let pool = constant_pool(&mut r)?;
    let mut names = Names::default();
    let texts = pool
        .iter()
        .map(|entry| match entry {
            Const::Utf8(units) => String::from_utf16(units).ok().map(|text| names.intern(&text)),
            _ => None,
        })
        .collect();
    let mut file = ClassFile { pool, texts, this_name: names.intern(""), fields: Vec::new(), methods: Vec::new() };
    file.check_pool(&mut names)?;

    let at = r.at;
    let flags = r.u2()?;
    if flags & !(ACC_PUBLIC | ACC_SUPER) != 0 {
        return unmodelled(format!("class access flags {flags:#06x}"), "", at);
    }
    file.this_name = file.class_name(r.u2()?)?;
    let super_name = file.class_name(r.u2()?)?;
    if &*super_name != "java/lang/Object" {
        return unmodelled(format!("superclass {super_name}"), "", at);
    }
    if r.u2()? != 0 {
        return unmodelled("interfaces", "", at);
    }

    // Sets, not scans: a hostile file may declare 65535 members. They hold
    // identities, not text, and each name is checked once.
    let mut checked = HashSet::new();
    let mut name_ok = |name: &Rc<str>, method: bool| checked.contains(&(key(name), method)) || (member_name_ok(name, method) && checked.insert((key(name), method)));
    let mut field_keys = HashSet::new();
    let mut method_keys = HashSet::new();
    for _ in 0..r.u2()? {
        let at = r.at;
        let flags = r.u2()?;
        let name = file.text(r.u2()?)?;
        let descriptor = file.text(r.u2()?)?;
        if flags & ACC_STATIC == 0 || flags & !(ACC_PUBLIC | ACC_PRIVATE | ACC_STATIC) != 0 {
            return unmodelled(format!("field access flags {flags:#06x}"), &name, at);
        }
        if r.u2()? != 0 {
            return unmodelled("field attribute", &name, at);
        }
        if !name_ok(&name, false) || !field_keys.insert((key(&name), key(&descriptor))) {
            return reject(LoadCode::Structure, &name, at, "bad or duplicate field");
        }
        file.fields.push(Field { name, descriptor });
    }

    for _ in 0..r.u2()? {
        let at = r.at;
        let flags = r.u2()?;
        let name = file.text(r.u2()?)?;
        let descriptor = file.text(r.u2()?)?;
        if &*name == "<init>" || &*name == "<clinit>" {
            return unmodelled(format!("method {name}"), &name, at);
        }
        if flags & ACC_STATIC == 0 || flags & !(ACC_PUBLIC | ACC_PRIVATE | ACC_STATIC) != 0 {
            return unmodelled(format!("method access flags {flags:#06x}"), &name, at);
        }
        if !name_ok(&name, true) || !method_keys.insert((key(&name), key(&descriptor))) {
            return reject(LoadCode::Structure, &name, at, "bad or duplicate method");
        }
        let mut code = None;
        for _ in 0..r.u2()? {
            let attribute = file.text(r.u2()?)?;
            let length = r.u4()? as usize;
            let body = r.take(length)?;
            if &*attribute != "Code" {
                return unmodelled(format!("method attribute {attribute}"), &name, at);
            }
            if code.replace(code_attribute(body, &name)?).is_some() {
                return reject(LoadCode::Structure, &name, at, "two Code attributes");
            }
        }
        let Some(code) = code else {
            return reject(LoadCode::Structure, &name, at, "a static method with no Code attribute");
        };
        file.methods.push(Method { name, descriptor, code });
    }

    if r.u2()? != 0 {
        return unmodelled("class attribute", "", r.at);
    }
    if r.at != bytes.len() {
        return reject(LoadCode::Format, "", r.at, "trailing bytes");
    }
    Ok((file, names))
}

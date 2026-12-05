---
category: Native extensions & FFI
---

# No-radio Objective-C tests should not replace framework object classes

Foundation class-cluster instances such as `NSData` may have private concrete
classes and ownership rules. Calling `object_setClass` on an instance created
by the framework can make a test depend on implementation details that a
framework copy or a different OS release changes.

**Fix:** allocate a small test-owned subclass of the public abstract class and
implement only the primitive methods the production callback needs. Give the
test object a documented +1 lifetime and verify its selector encodings. This
keeps reentry tests about the callback contract rather than the internals of a
framework-created instance.

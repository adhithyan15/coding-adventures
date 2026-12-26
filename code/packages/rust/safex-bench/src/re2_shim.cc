// A C face on the three RE2 operations the benchmark times. RE2 is matched
// in Latin-1 mode off and UTF-8 on, as its default, with leftmost-first
// semantics (its default, the same as Rust `regex`).
//
// A C++ exception must not cross `extern "C"`: that is undefined behaviour.
// So every function catches everything and returns -1, which the Rust side
// reports as a failed call, never as "no match".
//
// Returning -1 stops the unwinding; it does not repair RE2. RE2 and abseil
// are not exception-safe: an exception out of one of their one-time
// initialisations leaves it locked, and the next call on the same object
// waits for ever. So the Rust side never calls a failed object again, and
// does not delete it either. A lock shared by the whole process could still
// make another object wait; that is a hang, never a wrong answer.

#include <re2/re2.h>

#include <cstddef>
#include <memory>

extern "C" {

// 1: compiled into *out. 0: RE2 rejects the pattern. -1: the call failed.
int safex_re2_new(const char* pattern, size_t len, void** out) {
  try {
    re2::RE2::Options options;
    options.set_log_errors(false);
    std::unique_ptr<re2::RE2> re(
        new re2::RE2(re2::StringPiece(pattern, len), options));
    if (!re->ok()) {
      // Too large is RE2's own limit, and as much a rejection as bad syntax;
      // an internal error is not.
      return re->error_code() == re2::RE2::ErrorInternal ? -1 : 0;
    }
    *out = re.release();
    return 1;
  } catch (...) {
    return -1;
  }
}

void safex_re2_delete(void* re) {
  try {
    delete static_cast<re2::RE2*>(re);
  } catch (...) {
    // Nothing to report to: the object is being dropped.
  }
}

// 1: matches. 0: does not. -1: the call failed.
int safex_re2_is_match(void* re, const char* text, size_t len) {
  try {
    return static_cast<re2::RE2*>(re)->Match(re2::StringPiece(text, len), 0, len,
                                             re2::RE2::UNANCHORED, nullptr, 0)
               ? 1
               : 0;
  } catch (...) {
    return -1;
  }
}

// The first match at or after `from`. 1: found. 0: none. -1: the call failed.
int safex_re2_find(void* re, const char* text, size_t len, size_t from,
                   size_t* start, size_t* end) {
  try {
    re2::StringPiece found;
    if (!static_cast<re2::RE2*>(re)->Match(re2::StringPiece(text, len), from,
                                           len, re2::RE2::UNANCHORED, &found,
                                           1)) {
      return 0;
    }
    *start = static_cast<size_t>(found.data() - text);
    *end = *start + found.size();
    return 1;
  } catch (...) {
    return -1;
  }
}

}  // extern "C"

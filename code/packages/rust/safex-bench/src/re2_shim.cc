// A C face on the three RE2 operations the benchmark times. RE2 is matched
// in Latin-1 mode off and UTF-8 on, as its default, with leftmost-first
// semantics (its default, the same as Rust `regex`).

#include <re2/re2.h>

#include <cstddef>

extern "C" {

void* safex_re2_new(const char* pattern, size_t len) {
  re2::RE2::Options options;
  options.set_log_errors(false);
  auto* re = new re2::RE2(re2::StringPiece(pattern, len), options);
  if (!re->ok()) {
    delete re;
    return nullptr;
  }
  return re;
}

void safex_re2_delete(void* re) { delete static_cast<re2::RE2*>(re); }

int safex_re2_is_match(void* re, const char* text, size_t len) {
  return static_cast<re2::RE2*>(re)->Match(re2::StringPiece(text, len), 0, len,
                                          re2::RE2::UNANCHORED, nullptr, 0);
}

// The first match at or after `from`. Returns 0 if there is none.
int safex_re2_find(void* re, const char* text, size_t len, size_t from,
                   size_t* start, size_t* end) {
  re2::StringPiece found;
  if (!static_cast<re2::RE2*>(re)->Match(re2::StringPiece(text, len), from, len,
                                         re2::RE2::UNANCHORED, &found, 1)) {
    return 0;
  }
  *start = static_cast<size_t>(found.data() - text);
  *end = *start + found.size();
  return 1;
}

}  // extern "C"

// tf_tfv.hpp -- TFV v1 strict parser, document AST, and canonical encoder (TF01k).
// ============================================================================
//
// Wraps `tf_tfv.h` (`tf_tfv_parse`, `tf_tfv_encode_*`) and `tf_doc_t` in RAII
// C++17 types.  `TfvDoc` owns the underlying `tf_doc_t` and releases it via
// `tf_doc_free` on destruction.

#ifndef CA_TF_TFV_HPP
#define CA_TF_TFV_HPP

#include <cstddef>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

#include "tf_types.hpp"

namespace ca::tf {

// Non-owning view into one record inside a `TfvDoc`.  Valid while the owning
// `TfvDoc` remains alive and un-moved.
class TfvRecordView {
public:
    explicit TfvRecordView(const tf_record_t* rec) noexcept : rec_(rec) {}

    const tf_record_t* raw() const noexcept { return rec_; }

    std::string_view id() const noexcept {
        if (rec_ == nullptr || rec_->id == nullptr) {
            return {};
        }
        return std::string_view(rec_->id, rec_->id_len);
    }

    std::size_t field_count() const noexcept { return rec_ != nullptr ? rec_->field_count : 0; }

    std::string_view field_name(std::size_t idx) const {
        if (rec_ == nullptr || idx >= rec_->field_count) {
            throw Error("tf::TfvRecordView::field_name index out of bounds");
        }
        return std::string_view(rec_->fields[idx].name, rec_->fields[idx].name_len);
    }

    Value field_value(std::size_t idx) const {
        if (rec_ == nullptr || idx >= rec_->field_count) {
            throw Error("tf::TfvRecordView::field_value index out of bounds");
        }
        return Value::from_c(rec_->fields[idx].value);
    }

    std::optional<Value> get(std::string_view name) const {
        if (rec_ == nullptr || name.find('\0') != std::string_view::npos) {
            return std::nullopt;
        }
        std::string key(name);
        const tf_value_t* v = tf_record_get(rec_, key.c_str());
        if (v == nullptr) {
            return std::nullopt;
        }
        return Value::from_c(*v);
    }

    std::string encode() const {
        if (rec_ == nullptr) {
            throw Error("tf::TfvRecordView::encode called on null record");
        }
        std::size_t len = 0;
        detail::OwnedCStr raw_str(tf_tfv_encode_record(rec_, &len));
        if (!raw_str) {
            throw Error("tf::TfvRecordView::encode failed");
        }
        return std::string(raw_str.get(), len);
    }

private:
    const tf_record_t* rec_;
};

// Move-only RAII owner of a parsed `tf_doc_t`.
class TfvDoc {
public:
    TfvDoc() noexcept { tf_doc_init(&doc_); }
    ~TfvDoc() { tf_doc_free(&doc_); }

    TfvDoc(const TfvDoc&) = delete;
    TfvDoc& operator=(const TfvDoc&) = delete;

    TfvDoc(TfvDoc&& other) noexcept : doc_(other.doc_) { tf_doc_init(&other.doc_); }
    TfvDoc& operator=(TfvDoc&& other) noexcept {
        if (this != &other) {
            tf_doc_free(&doc_);
            doc_ = other.doc_;
            tf_doc_init(&other.doc_);
        }
        return *this;
    }

    static TfvDoc parse(std::string_view text) {
        TfvDoc out;
        char err[256] = {};
        if (tf_tfv_parse(text.data() != nullptr ? text.data() : "", text.size(), &out.doc_, err, sizeof err) != 0) {
            throw TfvError(err[0] != '\0' ? std::string(err) : std::string("TFV parse failed"));
        }
        return out;
    }

    const tf_doc_t* raw() const noexcept { return &doc_; }
    tf_doc_t* raw_mut() noexcept { return &doc_; }

    std::size_t record_count() const noexcept { return doc_.record_count; }

    TfvRecordView record(std::size_t idx) const {
        if (idx >= doc_.record_count) {
            throw Error("tf::TfvDoc::record index out of bounds");
        }
        return TfvRecordView(&doc_.records[idx]);
    }

    std::optional<TfvRecordView> find_record(std::string_view id) const noexcept {
        for (std::size_t i = 0; i < doc_.record_count; ++i) {
            if (std::string_view(doc_.records[i].id, doc_.records[i].id_len) == id) {
                return TfvRecordView(&doc_.records[i]);
            }
        }
        return std::nullopt;
    }

    std::string encode() const {
        std::size_t len = 0;
        detail::OwnedCStr raw_str(tf_tfv_encode_doc(&doc_, &len));
        if (!raw_str) {
            throw Error("tf::TfvDoc::encode failed");
        }
        return std::string(raw_str.get(), len);
    }

private:
    tf_doc_t doc_{};
};

namespace tfv {

inline TfvDoc parse(std::string_view text) {
    return TfvDoc::parse(text);
}

inline bool valid(std::string_view text, std::string* err_out = nullptr) {
    tf_doc_t doc;
    tf_doc_init(&doc);
    char err[256] = {};
    const int rc = tf_tfv_parse(text.data() != nullptr ? text.data() : "", text.size(), &doc, err, sizeof err);
    tf_doc_free(&doc);
    if (rc != 0) {
        if (err_out != nullptr) {
            *err_out = err[0] != '\0' ? std::string(err) : std::string("invalid TFV");
        }
        return false;
    }
    return true;
}

inline std::string encode(const Value& value) {
    return value.encode();
}

inline std::string encode(const TfvRecordView& rec) {
    return rec.encode();
}

inline std::string encode(const TfvDoc& doc) {
    return doc.encode();
}

}  // namespace tfv

}  // namespace ca::tf

#endif  // CA_TF_TFV_HPP

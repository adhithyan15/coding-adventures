// test_tf_tfv.cpp -- TFV v1 AST, RAII Value, parser, canonical encoder, and rejection vectors.
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

#include "iso_test.h"
#include "test_bootstrap.hpp"

namespace {

template <class Ex, class Fn>
bool throws_ex(Fn fn) {
    try {
        fn();
    } catch (const Ex&) {
        return true;
    }
    return false;
}

void test_value_raii_and_types() {
    tf::Value n;
    ISO_CHECK(n.is_null());
    ISO_CHECK(n.kind() == tf::ValueKind::Null);
    ISO_CHECK(n.encode() == "N");

    tf::Value bt = tf::Value::boolean(true);
    tf::Value bf = tf::Value::boolean(false);
    ISO_CHECK(bt.as_bool());
    ISO_CHECK(!bf.as_bool());
    ISO_CHECK(bt.encode() == "T");
    ISO_CHECK(bf.encode() == "F");

    tf::Value i1 = tf::Value::integer(-42);
    ISO_CHECK(i1.is_int());
    ISO_CHECK_STR_EQ(i1.as_int_dec().c_str(), "-42");
    ISO_CHECK_STR_EQ(i1.encode().c_str(), "I-42");

    const std::string big = "1180591620717411303425";
    tf::Value ibig = tf::Value::integer_dec(big);
    ISO_CHECK_STR_EQ(ibig.as_int_dec().c_str(), big.c_str());
    ISO_CHECK(throws_ex<tf::Error>([&] { (void)ibig.as_u64(); }));
    ISO_CHECK(throws_ex<tf::Error>([] { (void)tf::Value::integer_dec("-0"); }));
    ISO_CHECK(throws_ex<tf::Error>([] { (void)tf::Value::integer_dec("007"); }));

    tf::Value iu = tf::Value::integer_u64(18446744073709551615ULL);
    ISO_CHECK(iu.as_u64() == 18446744073709551615ULL);

    tf::Value f_pzero = tf::Value::f64(0.0);
    tf::Value f_nzero = tf::Value::f64(-0.0);
    ISO_CHECK(f_pzero.as_f64_bits() == 0ULL);
    ISO_CHECK(f_nzero.as_f64_bits() == 0x8000000000000000ULL);
    ISO_CHECK(f_pzero != f_nzero);
    ISO_CHECK_STR_EQ(f_nzero.encode().c_str(), "D8000000000000000");

    tf::Value bytes = tf::Value::bytes(std::vector<std::uint8_t>{0x00, 0xff, 0x10});
    ISO_CHECK(bytes.is_bytes());
    ISO_CHECK_EQ_UINT(bytes.size(), 3);
    ISO_CHECK_STR_EQ(bytes.encode().c_str(), "X00ff10");

    tf::Value txt = tf::Value::text(std::string_view("a\0b", 3));
    ISO_CHECK(txt.is_text());
    ISO_CHECK_EQ_UINT(txt.size(), 3);
    ISO_CHECK_EQ_UINT(txt.as_text().size(), 3);
    ISO_CHECK(txt != tf::Value::bytes(std::vector<std::uint8_t>{'a', 0, 'b'}));
    ISO_CHECK(throws_ex<tf::Error>([] { (void)tf::Value::text(std::string_view("\xff\xfe", 2)); }));

    std::vector<tf::Value> items;
    items.push_back(tf::Value::integer(1));
    items.push_back(tf::Value::text("x"));
    items.push_back(tf::Value::null());
    tf::Value lst = tf::Value::list(std::move(items));
    ISO_CHECK_EQ_UINT(lst.size(), 3);
    ISO_CHECK(lst.at(0) == tf::Value::integer(1));
    ISO_CHECK_STR_EQ(lst.encode().c_str(), "L3 I1 S78 N");
    ISO_CHECK(throws_ex<tf::Error>([&] { (void)lst.at(3); }));

    std::vector<std::pair<tf::Value, tf::Value>> entries;
    entries.emplace_back(tf::Value::text("a"), tf::Value::integer(1));
    entries.emplace_back(tf::Value::text("b"), tf::Value::integer(2));
    tf::Value mp = tf::Value::map(std::move(entries));
    ISO_CHECK_EQ_UINT(mp.size(), 2);
    ISO_CHECK(mp.get(tf::Value::text("a")) == tf::Value::integer(1));
    ISO_CHECK(!mp.get(tf::Value::text("c")).has_value());

    // Duplicate NaN map keys rejected even with distinct NaN payloads.
    ISO_CHECK(throws_ex<tf::Error>([] {
        std::vector<std::pair<tf::Value, tf::Value>> dup;
        dup.emplace_back(tf::Value::f64_bits(0x7ff8000000000000ULL), tf::Value::integer(1));
        dup.emplace_back(tf::Value::f64_bits(0x7ff0000000000001ULL), tf::Value::integer(2));
        (void)tf::Value::map(std::move(dup));
    }));

    // Copy/move semantics.
    tf::Value copy = mp;
    ISO_CHECK(copy == mp);
    tf::Value moved = std::move(copy);
    ISO_CHECK(moved == mp);
    ISO_CHECK(copy.is_null());

    // Adopt / release round-trip.
    tf_value_t raw = moved.release();
    ISO_CHECK(moved.is_null());
    tf::Value adopted = tf::Value::adopt(raw);
    ISO_CHECK(raw.kind == TF_VAL_NULL);
    ISO_CHECK(adopted == mp);
}

void test_tfv_parse_roundtrip_and_rejects() {
    const std::string doc_text =
        "tfv 1\n"
        "# comment with \r CR allowed inside comment\n"
        "\n"
        "case/one R2 Kop S646565705f657175616c Kverdict T\n"
        "case/two R2 Kop S74657374 Kdata M2 S61 I1 S62 L2 X00ff N\n";

    tf::TfvDoc doc = tf::tfv::parse(doc_text);
    ISO_CHECK_EQ_UINT(doc.record_count(), 2);
    auto r0 = doc.record(0);
    ISO_CHECK(r0.id() == "case/one");
    ISO_CHECK_EQ_UINT(r0.field_count(), 2);
    ISO_CHECK(r0.field_name(0) == "op");
    ISO_CHECK(r0.get("verdict") == tf::Value::boolean(true));
    ISO_CHECK(!r0.get("missing").has_value());
    ISO_CHECK(doc.find_record("case/two").has_value());
    ISO_CHECK(!doc.find_record("nope").has_value());

    // Canonical re-encoding reproduces the record lines cleanly.
    const std::string re = tf::tfv::encode(doc);
    tf::TfvDoc doc2 = tf::tfv::parse(re);
    ISO_CHECK_EQ_UINT(doc2.record_count(), 2);
    ISO_CHECK_STR_EQ(doc2.record(0).encode().c_str(), r0.encode().c_str());

    // Header-only accepted.
    ISO_CHECK(tf::tfv::valid("tfv 1"));
    ISO_CHECK(tf::tfv::valid("tfv 1\n"));

    // Depth 64 accepted, depth 65 rejected.
    std::string d64 = "tfv 1\nrec R1 Kv ";
    for (int i = 0; i < 64; ++i) {
        d64 += "L1 ";
    }
    d64 += "N\n";
    ISO_CHECK(tf::tfv::valid(d64));

    std::string d65 = "tfv 1\nrec R1 Kv ";
    for (int i = 0; i < 65; ++i) {
        d65 += "L1 ";
    }
    d65 += "N\n";
    std::string why;
    ISO_CHECK(!tf::tfv::valid(d65, &why));
    ISO_CHECK(!why.empty());

    // 1000-digit integer accepted, 1001 rejected.
    const std::string max1000 = "tfv 1\nrec R1 Kv I" + std::string(1000, '9') + "\n";
    const std::string over1001 = "tfv 1\nrec R1 Kv I" + std::string(1001, '9') + "\n";
    ISO_CHECK(tf::tfv::valid(max1000));
    ISO_CHECK(!tf::tfv::valid(over1001));

    // Mandatory TF01 §8.1 rejection vectors.
    const char* const bad_docs[] = {
        "",
        "\n",
        "\xef\xbb\xbftfv 1\n",
        "tfv 1\r\n",
        "tfv 1\nrec R1 Kv N\r\n",
        "tfv 1\nrec R1  Kv N\n",
        "tfv 1\nrec R1 Kv N \n",
        "tfv 1\nrec R1 Kv XAB\n",
        "tfv 1\nrec R1 Kv Xabc\n",
        "tfv 1\nrec R1 Kv I-0\n",
        "tfv 1\nrec R1 Kv I007\n",
        "tfv 1\nrec R1 Kv Sc080\n",
        "tfv 1\nrec R1 Kv Seda080\n",
        "tfv 1\nrec R2 Ka N Ka T\n",
        "tfv 1\na R1 Kv N\na R1 Kv T\n",
        "tfv 1\nrec R1000000000 Kv N\n",
        "tfv 1\nrec R1 Kv M2 D7ff8000000000000 I1 D7ff0000000000001 I2\n",
    };
    for (const char* bad : bad_docs) {
        ISO_CHECK(!tf::tfv::valid(bad));
        ISO_CHECK(throws_ex<tf::TfvError>([&] { (void)tf::tfv::parse(bad); }));
    }
}

}  // namespace

int main() {
    test_value_raii_and_types();
    test_tfv_parse_roundtrip_and_rejects();
    return ISO_TEST_RESULT();
}

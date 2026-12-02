// test_tf_corpus.cpp -- Full 85-case test-bootstrap-v1 replay, sabotage parity, and malformed checks.
#include <fstream>
#include <iterator>
#include <optional>
#include <set>
#include <string>
#include <vector>

#include "iso_test.h"
#include "test_bootstrap.hpp"

namespace {

std::optional<std::string> read_repo_file(const std::string& relpath) {
    static const char* const kPrefixes[] = {"", "../", "../../", "../../../", "../../../../", "../../../../../"};
    for (const char* prefix : kPrefixes) {
        std::ifstream ifs(std::string(prefix) + relpath, std::ios::binary);
        if (ifs.is_open()) {
            return std::string(std::istreambuf_iterator<char>(ifs), std::istreambuf_iterator<char>());
        }
    }
    return std::nullopt;
}

bool is_expected_fail_case(const tf::TfvRecordView& rec) {
    auto op = rec.get("op");
    auto verdict = rec.get("verdict");
    if (!op.has_value() || !op->is_text() || !verdict.has_value() || !verdict->is_text()) {
        return false;
    }
    const std::string op_s = op->as_text();
    const std::string v_s = verdict->as_text();
    return (op_s == "deep_equal" || op_s == "error_is") && v_s == "fail";
}

void test_self_corpus_normal_and_sabotage() {
    const auto text = read_repo_file("code/specs/fixtures/test-bootstrap-v1/cases.tfv");
    ISO_CHECK_MSG(text.has_value(), "cases.tfv must be readable");
    if (!text.has_value()) {
        return;
    }

    const tf::TfvDoc doc = tf::tfv::parse(*text);
    ISO_CHECK_EQ_UINT(doc.record_count(), 85);

    std::set<std::string> expected_sabotage_fail_ids;
    for (std::size_t i = 0; i < doc.record_count(); ++i) {
        auto rec = doc.record(i);
        if (is_expected_fail_case(rec)) {
            expected_sabotage_fail_ids.insert(std::string(rec.id()));
        }
    }
    ISO_CHECK(!expected_sabotage_fail_ids.empty());

    tf::Suite suite;
    tf::build_self_corpus_suite(doc, suite);

    // Normal run: 85/85 ok with # tf-lane: cpp.
    std::string tap_normal;
    const tf::Summary sum_normal = suite.run(tf::Options{0, false, "cpp"}, &tap_normal);
    ISO_CHECK_EQ_INT(sum_normal.exit_code, 0);
    ISO_CHECK_EQ_UINT(sum_normal.total, 85);
    ISO_CHECK_EQ_UINT(sum_normal.passed, 85);
    ISO_CHECK_EQ_UINT(sum_normal.failed, 0);
    ISO_CHECK(!sum_normal.bailed);
    ISO_CHECK(tap_normal.find("# tf-lane: cpp\n") != std::string::npos);
    ISO_CHECK(tap_normal.find("1..85\n") != std::string::npos);

    // Sabotage run: exact set equality on expected-fail deep_equal / error_is cases (TF01 §8.4).
    std::string tap_sabotage;
    const tf::Summary sum_sabotage = suite.run(tf::Options{0, true, "cpp"}, &tap_sabotage);
    ISO_CHECK_EQ_INT(sum_sabotage.exit_code, 1);
    ISO_CHECK_EQ_UINT(sum_sabotage.total, 85);
    ISO_CHECK_EQ_UINT(sum_sabotage.failed, expected_sabotage_fail_ids.size());
    ISO_CHECK_EQ_UINT(sum_sabotage.passed, 85 - expected_sabotage_fail_ids.size());
    ISO_CHECK(!sum_sabotage.bailed);

    std::set<std::string> actual_fail_ids;
    for (const auto& outcome : sum_sabotage.outcomes) {
        if (outcome.verdict.failed()) {
            ISO_CHECK(outcome.verdict.failure_id() == "corpus-mismatch");
            actual_fail_ids.insert(outcome.id);
        }
    }
    ISO_CHECK(actual_fail_ids == expected_sabotage_fail_ids);
}

void test_malformed_corpus_records() {
    const std::string bad_doc_text =
        "tfv 1\n"
        "bad/no-op R1 Kx I1\n"
        "bad/unknown-op R1 Kop S6e6f7065\n"
        "bad/missing-actual R2 Kop S646565705f657175616c Kexpected N\n"
        "bad/bad-raised R3 Kop S6572726f725f6973 Kraised I1 Kexpected S65\n";

    const tf::TfvDoc doc = tf::tfv::parse(bad_doc_text);
    tf::Suite suite;
    tf::build_self_corpus_suite(doc, suite);

    const tf::Summary sum = suite.run(tf::Options{0, false, "cpp"});
    ISO_CHECK_EQ_INT(sum.exit_code, 1);
    ISO_CHECK_EQ_UINT(sum.total, 4);
    ISO_CHECK_EQ_UINT(sum.failed, 4);
    for (const auto& outcome : sum.outcomes) {
        ISO_CHECK(outcome.verdict.failed());
        ISO_CHECK(outcome.verdict.failure_id() == "corpus-malformed");
    }
}

}  // namespace

int main() {
    test_self_corpus_normal_and_sabotage();
    test_malformed_corpus_records();
    return ISO_TEST_RESULT();
}

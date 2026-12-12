// self_corpus_runner.cpp -- Standalone CLI runner for test-bootstrap-v1/cases.tfv (TF01k).
// ============================================================================
//
// Usage:
//   self_corpus_runner [--seed <u64>] [--sabotage always-pass] [--nocapture]
//
// Reads all 85 canonical vectors from `code/specs/fixtures/test-bootstrap-v1/cases.tfv`,
// builds a `ca::tf::Suite` tagged `# tf-lane: cpp`, and delegates execution and
// TAP v14 output to `Suite::run_main`.

#include <fstream>
#include <iostream>
#include <iterator>
#include <optional>
#include <string>
#include <vector>

#include "test_bootstrap.hpp"

namespace {

std::optional<std::string> read_file_all(const char* path) {
    std::ifstream ifs(path, std::ios::binary);
    if (!ifs.is_open()) {
        return std::nullopt;
    }
    return std::string(std::istreambuf_iterator<char>(ifs), std::istreambuf_iterator<char>());
}

std::optional<std::string> load_corpus_tfv() {
    static const char* const kCandidates[] = {
        "../../../specs/fixtures/test-bootstrap-v1/cases.tfv",
        "code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../../code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../../../code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../../../../code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../../../../specs/fixtures/test-bootstrap-v1/cases.tfv",
    };
    for (const char* path : kCandidates) {
        if (auto text = read_file_all(path)) {
            return text;
        }
    }
    return std::nullopt;
}

}  // namespace

int main(int argc, char** argv) {
    try {
        const auto text = load_corpus_tfv();
        if (!text.has_value()) {
            std::cerr << "self_corpus_runner: could not locate test-bootstrap-v1/cases.tfv\n";
            return 1;
        }
        tf::TfvDoc doc = tf::tfv::parse(*text);
        tf::Suite suite;
        tf::build_self_corpus_suite(doc, suite);
        return suite.run_main(argc, argv, std::cout, std::cerr);
    } catch (const std::exception& e) {
        std::cerr << "self_corpus_runner: " << e.what() << "\n";
        return 1;
    }
}

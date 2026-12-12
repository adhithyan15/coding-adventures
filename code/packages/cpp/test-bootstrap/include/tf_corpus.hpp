// tf_corpus.hpp -- Self-corpus evaluator wrapper for test-bootstrap-v1 (TF01k).
// ============================================================================
//
// Delegates to `tf_corpus.h` (`c/test-bootstrap`) while tagging the suite as
// `# tf-lane: cpp` so `tools/self_corpus_runner.cpp` and unit tests execute
// all 85 canonical vectors through the authoritative C evaluator.

#ifndef CA_TF_CORPUS_HPP
#define CA_TF_CORPUS_HPP

#include "tf_harness.hpp"
#include "tf_tfv.hpp"
#include "tf_types.hpp"
#include "tf_verdict.hpp"

extern "C" {
#include "tf_corpus.h"
}

namespace ca::tf {

inline Verdict check_corpus_record(Ctx& ctx, const tf_record_t* rec) {
    return Verdict::adopt(tf_check_corpus_record(ctx.raw(), rec));
}

inline Verdict check_corpus_record(Ctx& ctx, const TfvRecordView& rec) {
    return Verdict::adopt(tf_check_corpus_record(ctx.raw(), rec.raw()));
}

inline void build_self_corpus_suite(const TfvDoc& doc, Suite& suite) {
    if (tf_build_self_corpus_suite(doc.raw(), suite.raw_mut()) != 0) {
        throw Error("tf::build_self_corpus_suite failed");
    }
    tf_suite_set_lane(suite.raw_mut(), kLane);
}

}  // namespace ca::tf

#endif  // CA_TF_CORPUS_HPP

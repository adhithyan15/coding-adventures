// audio_edit_core.hpp — AUD01 Non-Destructive Audio Clip Editor Core (header-only, pure ISO C++17).
// -----------------------------------------------------------------------------------------------------
//
// Pure ISO C++17 implementation in namespace `ca::audio_edit_core`, matching
// `code/specs/AUD01-audio-edit-core.md` and `code/specs/audio-edit-core.warrant`.
//
// Family-1 Memory-Safety & Zero-CVE Guarantees:
// - Standard C++17 headers only; zero regex, zero POSIX/Win32 APIs.
// - Zero recursion (CWE-674): iterative piece-tree traversal, transform, and
//   chunked renderer (`MAX_XFADE_DEPTH = 32`, `MAX_RENDER_WORK_FRAMES = 16777216`).
// - Finite/bounds checks before element scans or FTZ (`1.0e-30`, `-0.0 -> +0.0`).
// - Checked `uint64_t`/`size_t` arithmetic + `MAX_ALLOC_BYTES` before allocations.
// - Volatile zeroing of sensitive audio sample storage on `AudioSource` destruction.
#ifndef CA_AUDIO_EDIT_CORE_HPP
#define CA_AUDIO_EDIT_CORE_HPP

#include <algorithm>
#include <cfloat>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <deque>
#include <exception>
#include <limits>
#include <utility>
#include <vector>

namespace ca {
namespace audio_edit_core {

// ============================================================================
// Bounded Domain Constants (AUD01 / audio-edit-core.warrant)
// ============================================================================

inline constexpr std::size_t MIN_CHANNELS = 1u;
inline constexpr std::size_t MAX_CHANNELS = 16u;
inline constexpr std::size_t MAX_BUFFERS = 4096u;
inline constexpr std::size_t MAX_PIECES = 65536u;
inline constexpr std::uint64_t MAX_TOTAL_FRAMES = UINT64_C(268435456);
inline constexpr std::size_t MAX_UNDO_DEPTH = 256u;
inline constexpr std::uint64_t MAX_XFADE_FRAMES = UINT64_C(1048576);
inline constexpr std::uint64_t MAX_SNAP_WINDOW = UINT64_C(16384);
inline constexpr std::size_t MAX_RENDER_FRAMES = 1048576u;
inline constexpr std::size_t MAX_XFADE_DEPTH = 32u;
inline constexpr std::uint64_t MAX_RENDER_WORK_FRAMES =
    static_cast<std::uint64_t>(MAX_RENDER_FRAMES) * UINT64_C(16);
inline constexpr double MAX_SAMPLE_AMPLITUDE = 1.0e6;
inline constexpr std::uint32_t MIN_SAMPLE_RATE_HZ = 8000u;
inline constexpr std::uint32_t MAX_SAMPLE_RATE_HZ = 384000u;
inline constexpr double MAX_GAIN = 16.0;
inline constexpr double SUBNORMAL_THRESHOLD = 1.0e-30;
inline constexpr std::size_t MAX_ALLOC_BYTES = 268435456u;

inline constexpr std::size_t WAV_MAX_CHANNELS = 8u;
inline constexpr std::uint32_t WAV_MAX_SAMPLE_RATE_HZ = 192000u;
inline constexpr std::size_t WAV_MAX_SAMPLES = 16777216u;
inline constexpr double WAV_MAX_DURATION_SEC = 60.0;
inline constexpr std::size_t WAV_MAX_BYTES = 64u * 1024u * 1024u;
inline constexpr std::size_t WAV_HEADER_BYTES = 44u;

// ============================================================================
// Error Taxonomy
// ============================================================================

enum class Error {
    InvalidParameter = 0,
    ArithmeticOverflow,
    LimitExceeded,
    OutOfBounds,
    NotFound,
    EmptyUndoStack,
    EmptyRedoStack,
    PcmExportError
};

class EditError : public std::exception {
public:
    explicit EditError(Error code, const char* msg = "audio_edit_core error",
                       const char* field = "") noexcept
        : code_(code), msg_(msg), field_(field) {}

    Error code() const noexcept { return code_; }
    const char* field() const noexcept { return field_; }
    const char* what() const noexcept override { return msg_; }

private:
    Error code_;
    const char* msg_;
    const char* field_;
};

// ============================================================================
// Value Types & Hygiene Helpers
// ============================================================================

enum class CrossfadeCurve {
    Linear = 0,
    EqualPower = 1,
    SCurve = 2
};

enum class FadeKind {
    FadeIn = 0,
    FadeOut = 1
};

using BufferId = std::uint32_t;

struct FrameCount {
    std::uint64_t frames = 0u;
};

struct PieceCount {
    std::uint64_t pieces = 0u;
};

struct UndoStep {
    std::uint64_t depth_after = 0u;
    std::uint64_t evicted = 0u;
};

struct CompRegion {
    BufferId buffer_id = 0u;
    std::uint64_t start_frame = 0u;
    std::uint64_t len_frames = 0u;
    double gain = 1.0;
};

struct LoudnessResult {
    double peak_linear = 0.0;
    double peak_dbfs = -144.0;
    double integrated_lufs = -144.0;
};

namespace detail {

inline constexpr double AEC_PI = 3.14159265358979323846264338327950288;
inline constexpr double AEC_FRAC_PI_2 = 1.57079632679489661923132169163975144;
inline constexpr std::size_t RENDER_CHUNK_FRAMES = 4096u;
inline constexpr double SILENCE_DBFS = -144.0;

inline void volatile_zero(void* ptr, std::size_t len_bytes) noexcept {
    if (ptr == nullptr || len_bytes == 0u) {
        return;
    }
    volatile unsigned char* p = static_cast<volatile unsigned char*>(ptr);
    for (std::size_t i = 0u; i < len_bytes; ++i) {
        p[i] = 0u;
    }
}

inline bool is_finite_d(double x) noexcept {
    return std::isfinite(x) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

inline double abs_d(double x) noexcept {
    if (x == 0.0) {
        return 0.0;
    }
    return x < 0.0 ? -x : x;
}

inline std::uint64_t checked_add_u64(std::uint64_t a, std::uint64_t b, const char* ctx) {
    if (a > (std::numeric_limits<std::uint64_t>::max)() - b) {
        throw EditError(Error::ArithmeticOverflow, "uint64 addition overflow", ctx);
    }
    return a + b;
}

inline std::uint64_t checked_mul_u64(std::uint64_t a, std::uint64_t b, const char* ctx) {
    if (a != 0u && b > (std::numeric_limits<std::uint64_t>::max)() / a) {
        throw EditError(Error::ArithmeticOverflow, "uint64 multiplication overflow", ctx);
    }
    return a * b;
}

inline std::size_t checked_mul_sz(std::size_t a, std::size_t b, const char* ctx) {
    if (a != 0u && b > (std::numeric_limits<std::size_t>::max)() / a) {
        throw EditError(Error::ArithmeticOverflow, "size_t multiplication overflow", ctx);
    }
    return a * b;
}

inline void check_alloc_bytes(std::size_t count, std::size_t elem_size, const char* ctx) {
    std::size_t total = checked_mul_sz(count, elem_size, ctx);
    if (total > MAX_ALLOC_BYTES) {
        throw EditError(Error::LimitExceeded, "MAX_ALLOC_BYTES exceeded", ctx);
    }
}

inline bool valid_curve(CrossfadeCurve c) noexcept {
    return c == CrossfadeCurve::Linear ||
           c == CrossfadeCurve::EqualPower ||
           c == CrossfadeCurve::SCurve;
}

inline bool valid_fade_kind(FadeKind k) noexcept {
    return k == FadeKind::FadeIn || k == FadeKind::FadeOut;
}

/* Forward declaration so validators can reject hostile piece tags (CWE-20). */
inline bool valid_piece_kind_value(int raw) noexcept {
    return raw == 0 || raw == 1 || raw == 2;
}

} // namespace detail

inline double canonicalize_sample(const char* field, double x) {
    if (!detail::is_finite_d(x)) {
        throw EditError(Error::InvalidParameter, "sample must be finite", field);
    }
    if (x == 0.0 || detail::abs_d(x) < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

inline std::uint32_t validate_sample_rate(std::uint32_t sample_rate_hz) {
    if (sample_rate_hz < MIN_SAMPLE_RATE_HZ || sample_rate_hz > MAX_SAMPLE_RATE_HZ) {
        throw EditError(Error::InvalidParameter, "sample_rate_hz out of range", "sample_rate_hz");
    }
    return sample_rate_hz;
}

inline std::size_t validate_channel_count(std::size_t channel_count) {
    if (channel_count < MIN_CHANNELS) {
        throw EditError(Error::InvalidParameter, "channel_count must be >= 1", "channel_count");
    }
    if (channel_count > MAX_CHANNELS) {
        throw EditError(Error::LimitExceeded, "MAX_CHANNELS exceeded", "channel_count");
    }
    return channel_count;
}

inline double validate_gain(double gain) {
    // Raw bounds BEFORE FTZ: -1e-31 / -DBL_MIN must be rejected rather than flushed to
    // +0.0 and accepted. -0.0 satisfies `>= 0.0` and canonicalizes to +0.0. NaN fails both
    // comparisons and is rejected here too.
    if (!(gain >= 0.0 && gain <= MAX_GAIN)) {
        throw EditError(Error::InvalidParameter, "gain out of range [0.0, MAX_GAIN]", "gain");
    }
    return canonicalize_sample("gain", gain);
}

inline std::pair<double, double> crossfade_gains_at(
    CrossfadeCurve curve,
    std::uint64_t pos,
    std::uint64_t total_frames
) {
    if (!detail::valid_curve(curve)) {
        throw EditError(Error::InvalidParameter, "invalid crossfade curve", "curve");
    }
    double t = 0.5;
    if (total_frames > 1u) {
        std::uint64_t clamped = pos < (total_frames - 1u) ? pos : (total_frames - 1u);
        t = static_cast<double>(clamped) / static_cast<double>(total_frames - 1u);
    }
    switch (curve) {
        case CrossfadeCurve::Linear:
            return {1.0 - t, t};
        case CrossfadeCurve::EqualPower: {
            double angle = t * detail::AEC_FRAC_PI_2;
            return {std::cos(angle), std::sin(angle)};
        }
        case CrossfadeCurve::SCurve: {
            double s = t * t * (3.0 - 2.0 * t);
            return {1.0 - s, s};
        }
    }
    throw EditError(Error::InvalidParameter, "invalid crossfade curve", "curve");
}

// ============================================================================
// 8 Exact-Domain Warrant Operations (`audio-edit-core.warrant`)
// ============================================================================

inline std::pair<std::uint64_t, std::uint64_t> validate_range_u64(
    std::uint64_t start,
    std::uint64_t len,
    std::uint64_t total_frames
) {
    if (len == 0u) {
        throw EditError(Error::InvalidParameter, "range length must be >= 1", "len");
    }
    if (total_frames > MAX_TOTAL_FRAMES) {
        throw EditError(Error::LimitExceeded, "MAX_TOTAL_FRAMES exceeded", "total_frames");
    }
    std::uint64_t end = detail::checked_add_u64(start, len, "range end");
    if (end > total_frames) {
        throw EditError(Error::OutOfBounds, "range exceeds total_frames", "range");
    }
    return {start, end};
}

inline FrameCount validate_xfade_u64(std::uint64_t len_frames) {
    if (len_frames == 0u) {
        throw EditError(Error::InvalidParameter, "crossfade length must be >= 1", "len_frames");
    }
    if (len_frames > MAX_XFADE_FRAMES) {
        throw EditError(Error::LimitExceeded, "MAX_XFADE_FRAMES exceeded", "len_frames");
    }
    return FrameCount{len_frames};
}

inline PieceCount validate_piece_budget_u64(
    std::uint64_t current_pieces,
    std::uint64_t delta_pieces
) {
    std::uint64_t total = detail::checked_add_u64(current_pieces, delta_pieces, "piece budget");
    if (total > static_cast<std::uint64_t>(MAX_PIECES)) {
        throw EditError(Error::LimitExceeded, "MAX_PIECES exceeded", "pieces");
    }
    return PieceCount{total};
}

inline UndoStep validate_undo_depth_u64(std::uint64_t current_depth) {
    std::uint64_t cap = static_cast<std::uint64_t>(MAX_UNDO_DEPTH);
    if (current_depth > cap) {
        throw EditError(Error::LimitExceeded, "MAX_UNDO_DEPTH exceeded", "current_depth");
    }
    if (current_depth == cap) {
        return UndoStep{cap, 1u};
    }
    return UndoStep{current_depth + 1u, 0u};
}

inline std::pair<std::uint64_t, std::uint64_t> split_piece_bounds(
    std::uint64_t piece_start,
    std::uint64_t piece_len,
    std::uint64_t split_at
) {
    if (piece_len == 0u) {
        throw EditError(Error::InvalidParameter, "piece_len must be >= 1", "piece_len");
    }
    std::uint64_t piece_end = detail::checked_add_u64(piece_start, piece_len, "piece end");
    if (split_at <= piece_start || split_at >= piece_end) {
        throw EditError(Error::InvalidParameter, "split_at not strictly interior", "split_at");
    }
    return {split_at - piece_start, piece_end - split_at};
}

inline FrameCount cut_length_after(
    std::uint64_t total_frames,
    std::uint64_t start,
    std::uint64_t len
) {
    (void)validate_range_u64(start, len, total_frames);
    return FrameCount{total_frames - len};
}

inline FrameCount paste_length_after(
    std::uint64_t total_frames,
    std::uint64_t at,
    std::uint64_t clip_len
) {
    if (clip_len == 0u) {
        throw EditError(Error::InvalidParameter, "clip_len must be >= 1", "clip_len");
    }
    if (total_frames > MAX_TOTAL_FRAMES) {
        throw EditError(Error::LimitExceeded, "MAX_TOTAL_FRAMES exceeded", "total_frames");
    }
    if (at > total_frames) {
        throw EditError(Error::OutOfBounds, "paste position exceeds total_frames", "at");
    }
    std::uint64_t next = detail::checked_add_u64(total_frames, clip_len, "paste total_frames");
    if (next > MAX_TOTAL_FRAMES) {
        throw EditError(Error::LimitExceeded, "MAX_TOTAL_FRAMES exceeded", "total_frames");
    }
    return FrameCount{next};
}

inline std::pair<std::uint64_t, std::uint64_t> snap_window_bounds(
    std::uint64_t frame,
    std::uint64_t max_search_frames,
    std::uint64_t total_frames
) {
    if (total_frames > MAX_TOTAL_FRAMES) {
        throw EditError(Error::LimitExceeded, "MAX_TOTAL_FRAMES exceeded", "total_frames");
    }
    if (max_search_frames > MAX_SNAP_WINDOW) {
        throw EditError(Error::LimitExceeded, "MAX_SNAP_WINDOW exceeded", "max_search_frames");
    }
    if (total_frames == 0u || frame >= total_frames) {
        throw EditError(Error::OutOfBounds, "snap frame out of bounds", "frame");
    }
    std::uint64_t lo = (frame >= max_search_frames) ? (frame - max_search_frames) : 0u;
    std::uint64_t hi = (frame > (std::numeric_limits<std::uint64_t>::max)() - max_search_frames)
        ? (total_frames - 1u)
        : (std::min)(frame + max_search_frames, total_frames - 1u);
    return {lo, hi};
}

// ============================================================================
// Immutable AudioSource
// ============================================================================

class AudioSource {
public:
    AudioSource(std::uint32_t sample_rate_hz, const std::vector<std::vector<double>>& channels)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)) {
        std::size_t ch_count = validate_channel_count(channels.size());
        std::size_t frame_count = channels[0].size();
        if (frame_count == 0u) {
            throw EditError(Error::InvalidParameter, "audio source must be non-empty", "channels");
        }
        if (static_cast<std::uint64_t>(frame_count) > MAX_TOTAL_FRAMES) {
            throw EditError(Error::LimitExceeded, "MAX_TOTAL_FRAMES exceeded", "channels");
        }
        std::size_t total_samples = detail::checked_mul_sz(ch_count, frame_count, "source samples");
        detail::check_alloc_bytes(total_samples, sizeof(double), "source alloc");

        for (std::size_t c = 0u; c < ch_count; ++c) {
            if (channels[c].size() != frame_count) {
                throw EditError(Error::InvalidParameter, "channel length mismatch", "channels");
            }
        }

        channels_.resize(ch_count);
        for (std::size_t c = 0u; c < ch_count; ++c) {
            channels_[c].resize(frame_count);
            for (std::size_t i = 0u; i < frame_count; ++i) {
                double clean = canonicalize_sample("sample", channels[c][i]);
                if (detail::abs_d(clean) > MAX_SAMPLE_AMPLITUDE) {
                    throw EditError(Error::InvalidParameter,
                                    "sample exceeds MAX_SAMPLE_AMPLITUDE", "sample");
                }
                channels_[c][i] = clean;
            }
        }
        len_frames_ = static_cast<std::uint64_t>(frame_count);
    }

    ~AudioSource() {
        for (auto& ch : channels_) {
            if (!ch.empty()) {
                detail::volatile_zero(ch.data(), ch.size() * sizeof(double));
            }
        }
    }

    AudioSource(const AudioSource&) = default;
    AudioSource& operator=(const AudioSource&) = default;

    // Move operations leave the source in a *consistent empty* state
    // (channel_count() == 0, len_frames() == 0) instead of a ghost with len_frames > 0
    // but no samples (CWE-416 / CWE-476).
    AudioSource(AudioSource&& other) noexcept
        : sample_rate_hz_(other.sample_rate_hz_),
          channels_(std::move(other.channels_)),
          len_frames_(other.len_frames_) {
        other.channels_.clear();
        other.len_frames_ = 0u;
    }

    AudioSource& operator=(AudioSource&& other) noexcept {
        if (this != &other) {
            for (auto& ch : channels_) {
                if (!ch.empty()) {
                    detail::volatile_zero(ch.data(), ch.size() * sizeof(double));
                }
            }
            sample_rate_hz_ = other.sample_rate_hz_;
            channels_ = std::move(other.channels_);
            len_frames_ = other.len_frames_;
            other.channels_.clear();
            other.len_frames_ = 0u;
        }
        return *this;
    }

    std::uint32_t sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channel_count() const noexcept { return channels_.size(); }
    std::uint64_t len_frames() const noexcept { return len_frames_; }
    const std::vector<std::vector<double>>& channels() const noexcept { return channels_; }

    double sample_at(std::size_t channel, std::uint64_t frame) const {
        if (channel >= channels_.size() || frame >= len_frames_) {
            throw EditError(Error::OutOfBounds, "source index out of bounds", "sample_at");
        }
        return channels_[channel][static_cast<std::size_t>(frame)];
    }

private:
    std::uint32_t sample_rate_hz_ = 48000u;
    std::vector<std::vector<double>> channels_;
    std::uint64_t len_frames_ = 0u;
};

// ============================================================================
// Piece-Table AST & Iterative Operations (Zero Recursion / CWE-674)
// ============================================================================

struct SourceSpan {
    BufferId buffer_id = 0u;
    std::uint64_t start_frame = 0u;
    std::uint64_t len_frames = 0u;
    bool reversed = false;
    bool inverted = false;
    double gain = 1.0;
};

struct AudioPiece {
    enum class Kind { Source = 0, Silence = 1, Crossfade = 2 };

    Kind kind = Kind::Silence;
    SourceSpan span{};
    std::uint64_t len_frames_val = 0u;

    // Crossfade fields
    std::vector<AudioPiece> left;
    std::vector<AudioPiece> right;
    CrossfadeCurve curve = CrossfadeCurve::Linear;
    std::uint64_t window_start = 0u;
    std::uint64_t total_xfade_frames = 0u;
    bool reversed = false;

    static AudioPiece make_source(const SourceSpan& sp) {
        AudioPiece p;
        p.kind = Kind::Source;
        p.span = sp;
        p.len_frames_val = sp.len_frames;
        return p;
    }

    static AudioPiece make_silence(std::uint64_t len) {
        AudioPiece p;
        p.kind = Kind::Silence;
        p.len_frames_val = len;
        return p;
    }

    static AudioPiece make_crossfade(
        std::vector<AudioPiece> l,
        std::vector<AudioPiece> r,
        std::uint64_t len,
        CrossfadeCurve c,
        std::uint64_t win_start,
        std::uint64_t total_xf,
        bool rev
    ) {
        AudioPiece p;
        p.kind = Kind::Crossfade;
        p.left = std::move(l);
        p.right = std::move(r);
        p.len_frames_val = len;
        p.curve = c;
        p.window_start = win_start;
        p.total_xfade_frames = total_xf;
        p.reversed = rev;
        return p;
    }

    std::uint64_t len_frames() const noexcept {
        return (kind == Kind::Source) ? span.len_frames : len_frames_val;
    }

    std::size_t node_count() const;
    std::size_t xfade_depth() const;
};

struct AudioClipboard {
    std::uint32_t sample_rate_hz = 48000u;
    std::size_t channel_count = 1u;
    std::uint64_t len_frames = 0u;
    std::vector<AudioPiece> pieces;
};

namespace detail {

inline std::pair<std::size_t, std::size_t> count_and_depth_iter(
    const std::vector<AudioPiece>& list
) {
    struct Visit {
        const AudioPiece* ptr;
        std::size_t depth;
    };
    std::vector<Visit> stack;
    stack.reserve(list.size());
    for (const auto& p : list) {
        stack.push_back({&p, 0u});
    }
    std::size_t nodes = 0u;
    std::size_t max_d = 0u;
    while (!stack.empty()) {
        Visit v = stack.back();
        stack.pop_back();
        if (v.depth > MAX_XFADE_DEPTH) {
            throw EditError(Error::LimitExceeded, "MAX_XFADE_DEPTH exceeded", "xfade_depth");
        }
        if (!valid_piece_kind_value(static_cast<int>(v.ptr->kind))) {
            throw EditError(Error::InvalidParameter, "unknown piece kind", "kind");
        }
        if (v.ptr->kind == AudioPiece::Kind::Crossfade && v.depth + 1u > MAX_XFADE_DEPTH) {
            throw EditError(Error::LimitExceeded, "MAX_XFADE_DEPTH exceeded", "xfade_depth");
        }
        if (v.depth > max_d) {
            max_d = v.depth;
        }
        nodes++;
        if (nodes > MAX_PIECES) {
            throw EditError(Error::LimitExceeded, "MAX_PIECES exceeded", "pieces");
        }
        if (v.ptr->kind == AudioPiece::Kind::Crossfade) {
            for (const auto& c : v.ptr->left) {
                stack.push_back({&c, v.depth + 1u});
            }
            for (const auto& c : v.ptr->right) {
                stack.push_back({&c, v.depth + 1u});
            }
        }
    }
    return {nodes, max_d};
}

inline std::uint64_t sum_piece_frames(const std::vector<AudioPiece>& pieces) {
    std::uint64_t total = 0u;
    for (const auto& p : pieces) {
        total = checked_add_u64(total, p.len_frames(), "total timeline frames");
        if (total > MAX_TOTAL_FRAMES) {
            throw EditError(Error::LimitExceeded, "MAX_TOTAL_FRAMES exceeded", "total_frames");
        }
    }
    return total;
}

enum class XformMode { Clone = 0, Slice = 1, Reverse = 2, Invert = 3, ScaleGain = 4 };

inline std::vector<AudioPiece> transform_piece_list_iter(
    const std::vector<AudioPiece>& root_src,
    XformMode root_mode,
    std::uint64_t root_sub_start = 0u,
    std::uint64_t root_sub_len = 0u,
    double gain_scale = 1.0
) {
    if (root_mode == XformMode::Slice && root_sub_len == 0u) {
        return {};
    }
    if (root_src.empty()) {
        if (root_mode == XformMode::Slice && root_sub_len > 0u) {
            throw EditError(Error::OutOfBounds, "slice exceeds empty piece list", "slice");
        }
        return {};
    }

    // Build tree via iterative path addressing (indices from root_dst) so vector
    // reallocations never invalidate child target pointers!
    struct Task {
        const std::vector<AudioPiece>* src;
        std::vector<std::pair<std::size_t, bool>> path; // (index, is_left)
        std::uint64_t sub_start;
        std::uint64_t sub_len;
        std::size_t depth;
        XformMode mode;
    };

    std::vector<AudioPiece> root_dst;
    auto resolve_dst = [&](const std::vector<std::pair<std::size_t, bool>>& path) -> std::vector<AudioPiece>& {
        std::vector<AudioPiece>* cur = &root_dst;
        for (const auto& step : path) {
            cur = step.second ? &((*cur)[step.first].left) : &((*cur)[step.first].right);
        }
        return *cur;
    };

    std::vector<Task> tasks;
    tasks.push_back({&root_src, {}, root_sub_start, root_sub_len, 0u, root_mode});

    while (!tasks.empty()) {
        Task cur = std::move(tasks.back());
        tasks.pop_back();
        if (cur.depth > MAX_XFADE_DEPTH) {
            throw EditError(Error::LimitExceeded, "MAX_XFADE_DEPTH exceeded", "xfade_depth");
        }

        if (cur.mode == XformMode::Slice) {
            if (cur.sub_len == 0u) {
                continue;
            }
            std::uint64_t end = checked_add_u64(cur.sub_start, cur.sub_len, "slice end");
            std::vector<AudioPiece> built;
            std::uint64_t cursor = 0u;
            for (const auto& p : *cur.src) {
                if (!valid_piece_kind_value(static_cast<int>(p.kind))) {
                    throw EditError(Error::InvalidParameter, "unknown piece kind", "kind");
                }
                std::uint64_t plen = p.len_frames();
                std::uint64_t pend = checked_add_u64(cursor, plen, "piece cursor");
                if (pend > cur.sub_start && cursor < end) {
                    std::uint64_t local_start = cur.sub_start > cursor ? (cur.sub_start - cursor) : 0u;
                    std::uint64_t local_end = (std::min)(end, pend) - cursor;
                    std::uint64_t local_len = local_end - local_start;
                    std::size_t out_idx = built.size();

                    if (local_start == 0u && local_len == plen) {
                        if (p.kind == AudioPiece::Kind::Crossfade) {
                            built.push_back(AudioPiece::make_crossfade(
                                {}, {}, p.len_frames_val, p.curve,
                                p.window_start, p.total_xfade_frames, p.reversed));
                            auto p_l = cur.path; p_l.push_back({out_idx, true});
                            auto p_r = cur.path; p_r.push_back({out_idx, false});
                            tasks.push_back({&p.left, std::move(p_l), 0u, 0u, cur.depth + 1u, XformMode::Clone});
                            tasks.push_back({&p.right, std::move(p_r), 0u, 0u, cur.depth + 1u, XformMode::Clone});
                        } else {
                            built.push_back(p);
                        }
                    } else if (p.kind == AudioPiece::Kind::Silence) {
                        built.push_back(AudioPiece::make_silence(local_len));
                    } else if (p.kind == AudioPiece::Kind::Source) {
                        SourceSpan sp = p.span;
                        if (sp.reversed) {
                            std::uint64_t rem_high = sp.len_frames - local_end;
                            sp.start_frame = checked_add_u64(sp.start_frame, rem_high, "reversed start");
                        } else {
                            sp.start_frame = checked_add_u64(sp.start_frame, local_start, "span start");
                        }
                        sp.len_frames = local_len;
                        built.push_back(AudioPiece::make_source(sp));
                    } else {
                        std::uint64_t new_wstart = 0u;
                        if (p.reversed) {
                            std::uint64_t tail = p.len_frames_val - local_end;
                            new_wstart = checked_add_u64(p.window_start, tail, "reversed xfade start");
                        } else {
                            new_wstart = checked_add_u64(p.window_start, local_start, "xfade start");
                        }
                        built.push_back(AudioPiece::make_crossfade(
                            {}, {}, local_len, p.curve,
                            new_wstart, p.total_xfade_frames, p.reversed));
                        auto p_l = cur.path; p_l.push_back({out_idx, true});
                        auto p_r = cur.path; p_r.push_back({out_idx, false});
                        tasks.push_back({&p.left, std::move(p_l), local_start, local_len, cur.depth + 1u, XformMode::Slice});
                        tasks.push_back({&p.right, std::move(p_r), local_start, local_len, cur.depth + 1u, XformMode::Slice});
                    }
                }
                cursor = pend;
                if (cursor >= end) {
                    break;
                }
            }
            if (cursor < end) {
                throw EditError(Error::OutOfBounds, "slice exceeds piece list", "slice");
            }
            resolve_dst(cur.path) = std::move(built);
        } else {
            std::vector<AudioPiece> built;
            built.reserve(cur.src->size());
            for (std::size_t i = 0u; i < cur.src->size(); ++i) {
                std::size_t src_idx = (cur.mode == XformMode::Reverse) ? (cur.src->size() - 1u - i) : i;
                const AudioPiece& sp = (*cur.src)[src_idx];
                if (!valid_piece_kind_value(static_cast<int>(sp.kind))) {
                    throw EditError(Error::InvalidParameter, "unknown piece kind", "kind");
                }
                std::size_t out_idx = built.size();

                if (sp.kind == AudioPiece::Kind::Silence) {
                    built.push_back(AudioPiece::make_silence(sp.len_frames_val));
                } else if (sp.kind == AudioPiece::Kind::Source) {
                    SourceSpan next_sp = sp.span;
                    if (cur.mode == XformMode::Reverse) {
                        next_sp.reversed = !next_sp.reversed;
                    } else if (cur.mode == XformMode::Invert) {
                        next_sp.inverted = !next_sp.inverted;
                    } else if (cur.mode == XformMode::ScaleGain) {
                        next_sp.gain = validate_gain(next_sp.gain * gain_scale);
                    }
                    built.push_back(AudioPiece::make_source(next_sp));
                } else {
                    bool next_rev = (cur.mode == XformMode::Reverse) ? !sp.reversed : sp.reversed;
                    built.push_back(AudioPiece::make_crossfade(
                        {}, {}, sp.len_frames_val, sp.curve,
                        sp.window_start, sp.total_xfade_frames, next_rev));
                    auto p_l = cur.path; p_l.push_back({out_idx, true});
                    auto p_r = cur.path; p_r.push_back({out_idx, false});
                    tasks.push_back({&sp.left, std::move(p_l), 0u, 0u, cur.depth + 1u, cur.mode});
                    tasks.push_back({&sp.right, std::move(p_r), 0u, 0u, cur.depth + 1u, cur.mode});
                }
            }
            resolve_dst(cur.path) = std::move(built);
        }
    }

    return root_dst;
}

inline bool try_merge_source_spans(SourceSpan& prev, const SourceSpan& next) noexcept {
    if (prev.buffer_id != next.buffer_id ||
        prev.reversed != next.reversed ||
        prev.inverted != next.inverted ||
        std::memcmp(&prev.gain, &next.gain, sizeof(double)) != 0) {
        return false;
    }
    if (prev.len_frames > (std::numeric_limits<std::uint64_t>::max)() - next.len_frames) {
        return false;
    }
    std::uint64_t combined = prev.len_frames + next.len_frames;
    if (!prev.reversed) {
        if (prev.start_frame <= (std::numeric_limits<std::uint64_t>::max)() - prev.len_frames &&
            prev.start_frame + prev.len_frames == next.start_frame) {
            prev.len_frames = combined;
            return true;
        }
    } else {
        if (next.start_frame <= (std::numeric_limits<std::uint64_t>::max)() - next.len_frames &&
            next.start_frame + next.len_frames == prev.start_frame) {
            prev.start_frame = next.start_frame;
            prev.len_frames = combined;
            return true;
        }
    }
    return false;
}

inline std::vector<AudioPiece> coalesce_pieces(std::vector<AudioPiece> pieces) {
    std::vector<AudioPiece> out;
    out.reserve(pieces.size());
    for (auto& piece : pieces) {
        if (piece.len_frames() == 0u) {
            continue;
        }
        bool merged = false;
        if (!out.empty()) {
            AudioPiece& prev = out.back();
            if (prev.kind == AudioPiece::Kind::Silence && piece.kind == AudioPiece::Kind::Silence) {
                if (prev.len_frames_val <= MAX_TOTAL_FRAMES - piece.len_frames_val) {
                    prev.len_frames_val += piece.len_frames_val;
                    merged = true;
                }
            } else if (prev.kind == AudioPiece::Kind::Source && piece.kind == AudioPiece::Kind::Source) {
                merged = try_merge_source_spans(prev.span, piece.span);
            }
        }
        if (!merged) {
            out.push_back(std::move(piece));
        }
    }
    return out;
}

struct KwBiquad {
    double b0 = 0.0, b1 = 0.0, b2 = 0.0, a1 = 0.0, a2 = 0.0;
    double z1 = 0.0, z2 = 0.0;

    static KwBiquad stage1(double fs) {
        double f0 = 1681.974450955533;
        double g_db = 3.999843853973347;
        double qf = 0.7071752369554196;
        double k = std::tan(AEC_PI * f0 / fs);
        double vh = std::pow(10.0, g_db / 20.0);
        double vb = std::pow(vh, 0.4996667741545416);
        double a0 = 1.0 + k / qf + k * k;
        KwBiquad q;
        q.b0 = (vh + vb * k / qf + k * k) / a0;
        q.b1 = 2.0 * (k * k - vh) / a0;
        q.b2 = (vh - vb * k / qf + k * k) / a0;
        q.a1 = 2.0 * (k * k - 1.0) / a0;
        q.a2 = (1.0 - k / qf + k * k) / a0;
        return q;
    }

    static KwBiquad stage2(double fs) {
        double f0 = 38.13547087602444;
        double qf = 0.5003270373238773;
        double k = std::tan(AEC_PI * f0 / fs);
        double a0 = 1.0 + k / qf + k * k;
        KwBiquad q;
        q.b0 = 1.0 / a0;
        q.b1 = -2.0 / a0;
        q.b2 = 1.0 / a0;
        q.a1 = 2.0 * (k * k - 1.0) / a0;
        q.a2 = (1.0 - k / qf + k * k) / a0;
        return q;
    }

    double step(double x) noexcept {
        double y = b0 * x + z1;
        double z1n = b1 * x - a1 * y + z2;
        double z2n = b2 * x - a2 * y;
        z1 = (abs_d(z1n) < SUBNORMAL_THRESHOLD) ? 0.0 : z1n;
        z2 = (abs_d(z2n) < SUBNORMAL_THRESHOLD) ? 0.0 : z2n;
        return y;
    }
};

inline void write_u16_le(std::vector<std::uint8_t>& out, std::size_t pos, std::uint16_t v) noexcept {
    out[pos] = static_cast<std::uint8_t>(v & 0xFFu);
    out[pos + 1u] = static_cast<std::uint8_t>((v >> 8) & 0xFFu);
}

inline void write_u32_le(std::vector<std::uint8_t>& out, std::size_t pos, std::uint32_t v) noexcept {
    out[pos] = static_cast<std::uint8_t>(v & 0xFFu);
    out[pos + 1u] = static_cast<std::uint8_t>((v >> 8) & 0xFFu);
    out[pos + 2u] = static_cast<std::uint8_t>((v >> 16) & 0xFFu);
    out[pos + 3u] = static_cast<std::uint8_t>((v >> 24) & 0xFFu);
}

inline std::int16_t float_to_pcm16_safe(double sample) noexcept {
    if (!is_finite_d(sample)) {
        return 0;
    }
    double clamped = (std::max)(-1.0, (std::min)(1.0, sample));
    double scaled = (clamped >= 0.0) ? (clamped * 32767.0) : (clamped * 32768.0);
    double rounded = (scaled >= 0.0) ? std::floor(scaled + 0.5) : std::ceil(scaled - 0.5);
    if (rounded >= 32767.0) return 32767;
    if (rounded <= -32768.0) return -32768;
    return static_cast<std::int16_t>(rounded);
}

} // namespace detail

inline std::size_t AudioPiece::node_count() const {
    return detail::count_and_depth_iter({*this}).first;
}

inline std::size_t AudioPiece::xfade_depth() const {
    return detail::count_and_depth_iter({*this}).second;
}

// ============================================================================
// Transactional Non-Destructive AudioDocument
// ============================================================================

class AudioDocument {
public:
    AudioDocument(std::uint32_t sample_rate_hz, std::size_t channel_count)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          channel_count_(validate_channel_count(channel_count)) {}

    static AudioDocument from_source(const AudioSource& source) {
        AudioDocument doc(source.sample_rate_hz(), source.channel_count());
        std::uint64_t len = source.len_frames();
        BufferId id = doc.add_source(source);
        doc.pieces_.push_back(AudioPiece::make_source(SourceSpan{id, 0u, len, false, false, 1.0}));
        doc.total_frames_ = len;
        return doc;
    }

    AudioDocument(const AudioDocument&) = default;
    AudioDocument& operator=(const AudioDocument&) = default;

    // A moved-from document is a *consistent empty* document (total_frames() == 0, no
    // pieces, no buffers, empty undo/redo history) rather than a ghost reporting
    // total_frames() > 0 with no pieces (CWE-416 / CWE-476).
    AudioDocument(AudioDocument&& other) noexcept
        : sample_rate_hz_(other.sample_rate_hz_),
          channel_count_(other.channel_count_),
          sources_(std::move(other.sources_)),
          pieces_(std::move(other.pieces_)),
          total_frames_(other.total_frames_),
          undo_stack_(std::move(other.undo_stack_)),
          redo_stack_(std::move(other.redo_stack_)) {
        other.reset_to_empty();
    }

    AudioDocument& operator=(AudioDocument&& other) noexcept {
        if (this != &other) {
            sample_rate_hz_ = other.sample_rate_hz_;
            channel_count_ = other.channel_count_;
            sources_ = std::move(other.sources_);
            pieces_ = std::move(other.pieces_);
            total_frames_ = other.total_frames_;
            undo_stack_ = std::move(other.undo_stack_);
            redo_stack_ = std::move(other.redo_stack_);
            other.reset_to_empty();
        }
        return *this;
    }

    std::uint32_t sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channel_count() const noexcept { return channel_count_; }
    std::uint64_t total_frames() const noexcept { return total_frames_; }
    std::size_t piece_count() const noexcept { return pieces_.size(); }
    std::size_t node_count() const { return detail::count_and_depth_iter(pieces_).first; }
    std::size_t buffer_count() const noexcept { return sources_.size(); }
    std::size_t undo_depth() const noexcept { return undo_stack_.size(); }
    std::size_t redo_depth() const noexcept { return redo_stack_.size(); }
    const std::vector<AudioPiece>& pieces() const noexcept { return pieces_; }

    const AudioSource* get_source(BufferId id) const noexcept {
        if (static_cast<std::size_t>(id) >= sources_.size()) {
            return nullptr;
        }
        return &sources_[static_cast<std::size_t>(id)];
    }

    BufferId add_source(const AudioSource& source) {
        check_source_compat(source);
        if (sources_.size() >= MAX_BUFFERS) {
            throw EditError(Error::LimitExceeded, "MAX_BUFFERS exceeded", "sources");
        }
        BufferId id = static_cast<BufferId>(sources_.size());
        sources_.push_back(source);
        return id;
    }

    BufferId append_source(const AudioSource& source) {
        check_source_compat(source);
        if (sources_.size() >= MAX_BUFFERS) {
            throw EditError(Error::LimitExceeded, "MAX_BUFFERS exceeded", "sources");
        }
        std::uint64_t add_len = source.len_frames();
        std::uint64_t next_total = paste_length_after(total_frames_, total_frames_, add_len).frames;
        BufferId next_id = static_cast<BufferId>(sources_.size());

        std::vector<AudioPiece> next_pieces = detail::transform_piece_list_iter(
            pieces_, detail::XformMode::Clone);
        next_pieces.push_back(AudioPiece::make_source(
            SourceSpan{next_id, 0u, add_len, false, false, 1.0}));
        next_pieces = detail::coalesce_pieces(std::move(next_pieces));
        (void)detail::count_and_depth_iter(next_pieces);

        sources_.push_back(source);
        commit_edit(std::move(next_pieces), next_total);
        return next_id;
    }

    void insert_buffer_span(
        std::uint64_t at,
        BufferId buffer_id,
        std::uint64_t start_frame,
        std::uint64_t len_frames,
        double gain
    ) {
        double clean_gain = validate_gain(gain);
        const AudioSource* src = get_source(buffer_id);
        if (src == nullptr) {
            throw EditError(Error::NotFound, "buffer not found", "buffer_id");
        }
        (void)validate_range_u64(start_frame, len_frames, src->len_frames());
        std::uint64_t next_total = paste_length_after(total_frames_, at, len_frames).frames;

        std::vector<AudioPiece> ins;
        ins.push_back(AudioPiece::make_source(
            SourceSpan{buffer_id, start_frame, len_frames, false, false, clean_gain}));
        std::vector<AudioPiece> next_pieces = detail::coalesce_pieces(build_insert_pieces(at, ins));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), next_total);
    }

    AudioClipboard copy(std::uint64_t start, std::uint64_t len) const {
        (void)validate_range_u64(start, len, total_frames_);
        std::vector<AudioPiece> sliced = detail::transform_piece_list_iter(
            pieces_, detail::XformMode::Slice, start, len);
        return AudioClipboard{sample_rate_hz_, channel_count_, len, std::move(sliced)};
    }

    AudioClipboard cut(std::uint64_t start, std::uint64_t len) {
        std::uint64_t next_total = cut_length_after(total_frames_, start, len).frames;
        std::vector<AudioPiece> cut_pieces = detail::transform_piece_list_iter(
            pieces_, detail::XformMode::Slice, start, len);
        std::uint64_t end = start + len;

        std::vector<AudioPiece> next_pieces;
        if (start > 0u) {
            auto pre = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, 0u, start);
            next_pieces.insert(next_pieces.end(),
                               std::make_move_iterator(pre.begin()),
                               std::make_move_iterator(pre.end()));
        }
        if (end < total_frames_) {
            auto post = detail::transform_piece_list_iter(
                pieces_, detail::XformMode::Slice, end, total_frames_ - end);
            next_pieces.insert(next_pieces.end(),
                               std::make_move_iterator(post.begin()),
                               std::make_move_iterator(post.end()));
        }
        next_pieces = detail::coalesce_pieces(std::move(next_pieces));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), next_total);
        return AudioClipboard{sample_rate_hz_, channel_count_, len, std::move(cut_pieces)};
    }

    void paste(std::uint64_t at, const AudioClipboard& clipboard) {
        if (clipboard.sample_rate_hz != sample_rate_hz_ ||
            clipboard.channel_count != channel_count_) {
            throw EditError(Error::InvalidParameter, "clipboard format mismatch", "clipboard");
        }
        if (detail::sum_piece_frames(clipboard.pieces) != clipboard.len_frames) {
            throw EditError(Error::InvalidParameter, "clipboard length mismatch", "clipboard");
        }
        std::uint64_t next_total = paste_length_after(total_frames_, at, clipboard.len_frames).frames;
        // Hostile clipboards are public aggregates: validate tags, curves, depth, and the
        // MAX_PIECES node budget BEFORE any clone/insert work is performed (CWE-20 / CWE-400).
        (void)detail::count_and_depth_iter(clipboard.pieces);
        validate_piece_tree(clipboard.pieces);

        std::vector<AudioPiece> next_pieces = detail::coalesce_pieces(
            build_insert_pieces(at, clipboard.pieces));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), next_total);
    }

    void split(std::uint64_t at) {
        if (total_frames_ < 2u || at == 0u || at >= total_frames_) {
            throw EditError(Error::InvalidParameter, "split_at must be in (0, total_frames)", "at");
        }
        std::vector<AudioPiece> next_pieces;
        next_pieces.reserve(pieces_.size() + 1u);
        std::uint64_t cursor = 0u;
        for (const auto& p : pieces_) {
            std::uint64_t plen = p.len_frames();
            std::uint64_t pend = cursor + plen;
            if (at > cursor && at < pend) {
                auto [l_len, r_len] = split_piece_bounds(cursor, plen, at);
                std::vector<AudioPiece> single;
                single.push_back(detail::transform_piece_list_iter(
                    std::vector<AudioPiece>{p}, detail::XformMode::Clone)[0]);
                auto left_s = detail::transform_piece_list_iter(
                    single, detail::XformMode::Slice, 0u, l_len);
                auto right_s = detail::transform_piece_list_iter(
                    single, detail::XformMode::Slice, l_len, r_len);
                next_pieces.push_back(std::move(left_s[0]));
                next_pieces.push_back(std::move(right_s[0]));
            } else {
                auto cloned = detail::transform_piece_list_iter(
                    std::vector<AudioPiece>{p}, detail::XformMode::Clone);
                next_pieces.push_back(std::move(cloned[0]));
            }
            cursor = pend;
        }
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_);
    }

    void trim(std::uint64_t start, std::uint64_t len) {
        (void)validate_range_u64(start, len, total_frames_);
        std::vector<AudioPiece> next_pieces = detail::coalesce_pieces(
            detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, start, len));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), len);
    }

    void silence(std::uint64_t start, std::uint64_t len) {
        (void)validate_range_u64(start, len, total_frames_);
        std::vector<AudioPiece> rep;
        rep.push_back(AudioPiece::make_silence(len));
        std::vector<AudioPiece> next_pieces = detail::coalesce_pieces(
            build_replace_pieces(start, len, rep));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_);
    }

    void reverse(std::uint64_t start, std::uint64_t len) {
        (void)validate_range_u64(start, len, total_frames_);
        auto target = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, start, len);
        auto rev = detail::transform_piece_list_iter(target, detail::XformMode::Reverse);
        std::vector<AudioPiece> next_pieces = detail::coalesce_pieces(
            build_replace_pieces(start, len, rev));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_);
    }

    void invert(std::uint64_t start, std::uint64_t len) {
        (void)validate_range_u64(start, len, total_frames_);
        auto target = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, start, len);
        auto inv = detail::transform_piece_list_iter(target, detail::XformMode::Invert);
        std::vector<AudioPiece> next_pieces = detail::coalesce_pieces(
            build_replace_pieces(start, len, inv));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_);
    }

    void apply_fade(
        std::uint64_t start,
        std::uint64_t len,
        FadeKind kind,
        CrossfadeCurve curve
    ) {
        if (!detail::valid_fade_kind(kind) || !detail::valid_curve(curve)) {
            throw EditError(Error::InvalidParameter, "invalid fade kind or curve", "fade");
        }
        (void)validate_xfade_u64(len);
        (void)validate_range_u64(start, len, total_frames_);
        auto target = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, start, len);
        std::vector<AudioPiece> sil{AudioPiece::make_silence(len)};

        AudioPiece faded = (kind == FadeKind::FadeIn)
            ? AudioPiece::make_crossfade(std::move(sil), std::move(target), len, curve, 0u, len, false)
            : AudioPiece::make_crossfade(std::move(target), std::move(sil), len, curve, 0u, len, false);
        (void)faded.xfade_depth();

        std::vector<AudioPiece> rep;
        rep.push_back(std::move(faded));
        std::vector<AudioPiece> next_pieces = detail::coalesce_pieces(
            build_replace_pieces(start, len, rep));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_);
    }

    void crossfade_join(std::uint64_t at, std::uint64_t len, CrossfadeCurve curve) {
        if (!detail::valid_curve(curve)) {
            throw EditError(Error::InvalidParameter, "invalid crossfade curve", "curve");
        }
        (void)validate_xfade_u64(len);
        if (at < len) {
            throw EditError(Error::OutOfBounds, "crossfade_join precedes frame 0", "at");
        }
        std::uint64_t right_end = detail::checked_add_u64(at, len, "crossfade right end");
        if (right_end > total_frames_) {
            throw EditError(Error::OutOfBounds, "crossfade_join exceeds total_frames", "at");
        }
        std::uint64_t left_start = at - len;
        std::uint64_t win_total = detail::checked_mul_u64(len, 2u, "crossfade span");

        auto left = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, left_start, len);
        auto right = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, at, len);
        AudioPiece xf = AudioPiece::make_crossfade(
            std::move(left), std::move(right), len, curve, 0u, len, false);
        (void)xf.xfade_depth();

        std::vector<AudioPiece> rep;
        rep.push_back(std::move(xf));
        std::vector<AudioPiece> next_pieces = detail::coalesce_pieces(
            build_replace_pieces(left_start, win_total, rep));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_ - len);
    }

    std::uint64_t snap_to_zero_crossing(
        std::uint64_t frame,
        std::uint64_t max_search_frames
    ) const {
        auto [lo, hi] = snap_window_bounds(frame, max_search_frames, total_frames_);
        std::uint64_t look = (lo > 0u) ? 1u : 0u;
        std::uint64_t render_lo = lo - look;
        std::uint64_t span64 = (hi - render_lo) + 1u;
        if (span64 > static_cast<std::uint64_t>((std::numeric_limits<std::size_t>::max)())) {
            throw EditError(Error::ArithmeticOverflow, "snap window overflow", "snap");
        }
        std::size_t win_len = static_cast<std::size_t>(span64);
        auto rendered = render_range_internal(1u, render_lo, win_len);
        const auto& ch0 = rendered[0];

        bool has_zc = false;
        std::uint64_t best_zc_dist = 0u, best_zc_frame = 0u;
        bool has_min = false;
        double best_min_amp = 0.0;
        std::uint64_t best_min_dist = 0u, best_min_frame = 0u;

        for (std::size_t idx = 0u; idx < ch0.size(); ++idx) {
            if (static_cast<std::uint64_t>(idx) < look) {
                continue;
            }
            std::uint64_t abs_frame = render_lo + static_cast<std::uint64_t>(idx);
            std::uint64_t dist = (abs_frame >= frame) ? (abs_frame - frame) : (frame - abs_frame);
            double sample = ch0[idx];
            bool is_exact_zero = (sample == 0.0);
            bool is_sign_change = (idx > 0u) &&
                ((ch0[idx - 1u] < 0.0 && sample > 0.0) || (ch0[idx - 1u] > 0.0 && sample < 0.0));

            if (is_exact_zero || is_sign_change) {
                if (!has_zc || dist < best_zc_dist || (dist == best_zc_dist && abs_frame < best_zc_frame)) {
                    has_zc = true;
                    best_zc_dist = dist;
                    best_zc_frame = abs_frame;
                }
            }

            double abs_amp = detail::abs_d(sample);
            if (!has_min || abs_amp < best_min_amp ||
                (abs_amp == best_min_amp &&
                 (dist < best_min_dist || (dist == best_min_dist && abs_frame < best_min_frame)))) {
                has_min = true;
                best_min_amp = abs_amp;
                best_min_dist = dist;
                best_min_frame = abs_frame;
            }
        }

        if (has_zc) return best_zc_frame;
        if (has_min) return best_min_frame;
        return frame;
    }

    // Extended DAW editing: Slip, Ripple, Roll, Slide, Gap-Free Comping
    void slip_piece(std::size_t piece_index, std::int64_t delta_frames) {
        if (piece_index >= pieces_.size()) {
            throw EditError(Error::OutOfBounds, "piece_index out of bounds", "piece_index");
        }
        if (pieces_[piece_index].kind != AudioPiece::Kind::Source) {
            throw EditError(Error::InvalidParameter, "slip requires a Source piece", "piece_index");
        }
        auto next_pieces = detail::transform_piece_list_iter(pieces_, detail::XformMode::Clone);
        AudioPiece& target = next_pieces[piece_index];
        const AudioSource& src = sources_[target.span.buffer_id];

        if (delta_frames >= 0) {
            std::uint64_t d = static_cast<std::uint64_t>(delta_frames);
            std::uint64_t new_start = detail::checked_add_u64(target.span.start_frame, d, "slip start");
            std::uint64_t end = detail::checked_add_u64(new_start, target.span.len_frames, "slip end");
            if (end > src.len_frames()) {
                throw EditError(Error::OutOfBounds, "slip exceeds source bounds", "delta_frames");
            }
            target.span.start_frame = new_start;
        } else {
            std::uint64_t d = (delta_frames == (std::numeric_limits<std::int64_t>::min)())
                ? (static_cast<std::uint64_t>((std::numeric_limits<std::int64_t>::max)()) + 1u)
                : static_cast<std::uint64_t>(-delta_frames);
            if (d > target.span.start_frame) {
                throw EditError(Error::OutOfBounds, "slip precedes frame 0", "delta_frames");
            }
            target.span.start_frame -= d;
        }
        next_pieces = detail::coalesce_pieces(std::move(next_pieces));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_);
    }

    void ripple_delete(std::uint64_t start, std::uint64_t len) {
        (void)cut(start, len);
    }

    void ripple_insert_silence(std::uint64_t at, std::uint64_t len) {
        std::uint64_t next_total = paste_length_after(total_frames_, at, len).frames;
        std::vector<AudioPiece> ins{AudioPiece::make_silence(len)};
        auto next_pieces = detail::coalesce_pieces(build_insert_pieces(at, ins));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), next_total);
    }

    void roll_edit(std::size_t boundary_index, std::int64_t delta_frames) {
        if (boundary_index == 0u || boundary_index >= pieces_.size()) {
            throw EditError(Error::OutOfBounds, "boundary_index out of bounds", "boundary_index");
        }
        if (delta_frames == 0) {
            return;
        }
        auto next_pieces = detail::transform_piece_list_iter(pieces_, detail::XformMode::Clone);
        AudioPiece& L = next_pieces[boundary_index - 1u];
        AudioPiece& R = next_pieces[boundary_index];
        if (L.kind == AudioPiece::Kind::Crossfade || R.kind == AudioPiece::Kind::Crossfade) {
            throw EditError(Error::InvalidParameter, "roll cannot crossfade node", "boundary_index");
        }
        if (delta_frames > 0) {
            std::uint64_t d = static_cast<std::uint64_t>(delta_frames);
            if (d >= R.len_frames()) {
                throw EditError(Error::OutOfBounds, "roll delta exceeds right piece", "delta_frames");
            }
            if (L.kind == AudioPiece::Kind::Silence) {
                L.len_frames_val += d;
            } else {
                const AudioSource& lsrc = sources_[L.span.buffer_id];
                if (!L.span.reversed) {
                    std::uint64_t new_end = detail::checked_add_u64(
                        L.span.start_frame, L.span.len_frames + d, "roll end");
                    if (new_end > lsrc.len_frames()) {
                        throw EditError(Error::OutOfBounds, "roll exceeds source", "delta_frames");
                    }
                    L.span.len_frames += d;
                } else {
                    if (d > L.span.start_frame) {
                        throw EditError(Error::OutOfBounds, "roll precedes source start", "delta_frames");
                    }
                    L.span.start_frame -= d;
                    L.span.len_frames += d;
                }
            }
            if (R.kind == AudioPiece::Kind::Silence) {
                R.len_frames_val -= d;
            } else {
                if (!R.span.reversed) {
                    R.span.start_frame += d;
                }
                R.span.len_frames -= d;
            }
        } else {
            std::uint64_t d = (delta_frames == (std::numeric_limits<std::int64_t>::min)())
                ? (static_cast<std::uint64_t>((std::numeric_limits<std::int64_t>::max)()) + 1u)
                : static_cast<std::uint64_t>(-delta_frames);
            if (d >= L.len_frames()) {
                throw EditError(Error::OutOfBounds, "roll delta exceeds left piece", "delta_frames");
            }
            if (L.kind == AudioPiece::Kind::Silence) {
                L.len_frames_val -= d;
            } else {
                if (L.span.reversed) {
                    L.span.start_frame += d;
                }
                L.span.len_frames -= d;
            }
            if (R.kind == AudioPiece::Kind::Silence) {
                R.len_frames_val += d;
            } else {
                const AudioSource& rsrc = sources_[R.span.buffer_id];
                if (!R.span.reversed) {
                    if (d > R.span.start_frame) {
                        throw EditError(Error::OutOfBounds, "roll precedes source start", "delta_frames");
                    }
                    R.span.start_frame -= d;
                    R.span.len_frames += d;
                } else {
                    std::uint64_t new_end = detail::checked_add_u64(
                        R.span.start_frame, R.span.len_frames + d, "roll end");
                    if (new_end > rsrc.len_frames()) {
                        throw EditError(Error::OutOfBounds, "roll exceeds source", "delta_frames");
                    }
                    R.span.len_frames += d;
                }
            }
        }
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_);
    }

    void slide_region(std::uint64_t start, std::uint64_t len, std::int64_t delta_frames) {
        auto [s, e] = validate_range_u64(start, len, total_frames_);
        if (delta_frames == 0) return;

        auto is_pure_silence = [](const std::vector<AudioPiece>& list) {
            for (const auto& p : list) {
                if (p.kind != AudioPiece::Kind::Silence) return false;
            }
            return true;
        };

        std::vector<AudioPiece> next_pieces;
        if (delta_frames > 0) {
            std::uint64_t abs_d = static_cast<std::uint64_t>(delta_frames);
            std::uint64_t slide_end = detail::checked_add_u64(e, abs_d, "slide end");
            if (slide_end > total_frames_) {
                throw EditError(Error::OutOfBounds, "slide exceeds total_frames", "delta_frames");
            }
            auto gap = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, e, abs_d);
            if (!is_pure_silence(gap)) {
                throw EditError(Error::InvalidParameter, "slide target gap is not silence", "delta_frames");
            }
            auto clip = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, s, len);
            if (s > 0u) {
                auto pre = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, 0u, s);
                next_pieces.insert(next_pieces.end(), std::make_move_iterator(pre.begin()), std::make_move_iterator(pre.end()));
            }
            next_pieces.push_back(AudioPiece::make_silence(abs_d));
            next_pieces.insert(next_pieces.end(), std::make_move_iterator(clip.begin()), std::make_move_iterator(clip.end()));
            if (slide_end < total_frames_) {
                auto post = detail::transform_piece_list_iter(
                    pieces_, detail::XformMode::Slice, slide_end, total_frames_ - slide_end);
                next_pieces.insert(next_pieces.end(), std::make_move_iterator(post.begin()), std::make_move_iterator(post.end()));
            }
        } else {
            std::uint64_t abs_d = (delta_frames == (std::numeric_limits<std::int64_t>::min)())
                ? (static_cast<std::uint64_t>((std::numeric_limits<std::int64_t>::max)()) + 1u)
                : static_cast<std::uint64_t>(-delta_frames);
            if (abs_d > s) {
                throw EditError(Error::OutOfBounds, "slide precedes frame 0", "delta_frames");
            }
            std::uint64_t new_start = s - abs_d;
            auto gap = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, new_start, abs_d);
            if (!is_pure_silence(gap)) {
                throw EditError(Error::InvalidParameter, "slide target gap is not silence", "delta_frames");
            }
            auto clip = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, s, len);
            if (new_start > 0u) {
                auto pre = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, 0u, new_start);
                next_pieces.insert(next_pieces.end(), std::make_move_iterator(pre.begin()), std::make_move_iterator(pre.end()));
            }
            next_pieces.insert(next_pieces.end(), std::make_move_iterator(clip.begin()), std::make_move_iterator(clip.end()));
            next_pieces.push_back(AudioPiece::make_silence(abs_d));
            if (e < total_frames_) {
                auto post = detail::transform_piece_list_iter(
                    pieces_, detail::XformMode::Slice, e, total_frames_ - e);
                next_pieces.insert(next_pieces.end(), std::make_move_iterator(post.begin()), std::make_move_iterator(post.end()));
            }
        }
        next_pieces = detail::coalesce_pieces(std::move(next_pieces));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_);
    }

    void comp_takes(
        const std::vector<CompRegion>& regions,
        std::uint64_t xfade_frames,
        CrossfadeCurve curve
    ) {
        if (regions.empty()) {
            throw EditError(Error::InvalidParameter, "comp_takes requires >= 1 region", "regions");
        }
        if (regions.size() > MAX_PIECES) {
            throw EditError(Error::LimitExceeded, "MAX_PIECES exceeded", "regions");
        }
        if (!detail::valid_curve(curve)) {
            throw EditError(Error::InvalidParameter, "invalid crossfade curve", "curve");
        }
        if (xfade_frames > 0u) {
            (void)validate_xfade_u64(xfade_frames);
        }

        for (std::size_t i = 0u; i < regions.size(); ++i) {
            const AudioSource* src = get_source(regions[i].buffer_id);
            if (src == nullptr) {
                throw EditError(Error::NotFound, "region buffer not found", "buffer_id");
            }
            (void)validate_gain(regions[i].gain);
            (void)validate_range_u64(regions[i].start_frame, regions[i].len_frames, src->len_frames());
            if (xfade_frames > 0u && regions.size() > 1u) {
                std::uint64_t needed = (i == 0u || i + 1u == regions.size()) ? xfade_frames : (xfade_frames * 2u);
                if (regions[i].len_frames < needed) {
                    throw EditError(Error::InvalidParameter, "comp region shorter than xfade", "len_frames");
                }
            }
        }

        std::vector<AudioPiece> next_pieces;
        std::uint64_t total_len = 0u;
        if (xfade_frames == 0u || regions.size() == 1u) {
            for (const auto& r : regions) {
                double g = validate_gain(r.gain);
                next_pieces.push_back(AudioPiece::make_source(
                    SourceSpan{r.buffer_id, r.start_frame, r.len_frames, false, false, g}));
                total_len = detail::checked_add_u64(total_len, r.len_frames, "comp total");
                if (total_len > MAX_TOTAL_FRAMES) {
                    throw EditError(Error::LimitExceeded, "MAX_TOTAL_FRAMES exceeded", "total_frames");
                }
            }
        } else {
            for (std::size_t i = 0u; i < regions.size(); ++i) {
                double g = validate_gain(regions[i].gain);
                std::uint64_t lead = (i == 0u) ? 0u : xfade_frames;
                std::uint64_t trail = (i + 1u == regions.size()) ? 0u : xfade_frames;
                std::uint64_t body = regions[i].len_frames - lead - trail;
                if (body > 0u) {
                    next_pieces.push_back(AudioPiece::make_source(
                        SourceSpan{regions[i].buffer_id, regions[i].start_frame + lead, body, false, false, g}));
                    total_len = detail::checked_add_u64(total_len, body, "comp total");
                    if (total_len > MAX_TOTAL_FRAMES) {
                        throw EditError(Error::LimitExceeded, "MAX_TOTAL_FRAMES exceeded", "total_frames");
                    }
                }
                if (i + 1u < regions.size()) {
                    double ng = validate_gain(regions[i + 1u].gain);
                    std::vector<AudioPiece> L{AudioPiece::make_source(SourceSpan{
                        regions[i].buffer_id, regions[i].start_frame + regions[i].len_frames - xfade_frames,
                        xfade_frames, false, false, g})};
                    std::vector<AudioPiece> R{AudioPiece::make_source(SourceSpan{
                        regions[i + 1u].buffer_id, regions[i + 1u].start_frame,
                        xfade_frames, false, false, ng})};
                    next_pieces.push_back(AudioPiece::make_crossfade(
                        std::move(L), std::move(R), xfade_frames, curve, 0u, xfade_frames, false));
                    total_len = detail::checked_add_u64(total_len, xfade_frames, "comp total");
                    if (total_len > MAX_TOTAL_FRAMES) {
                        throw EditError(Error::LimitExceeded, "MAX_TOTAL_FRAMES exceeded", "total_frames");
                    }
                }
            }
        }
        next_pieces = detail::coalesce_pieces(std::move(next_pieces));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_len);
    }

    LoudnessResult measure_loudness(std::uint64_t start, std::uint64_t len) const {
        (void)validate_range_u64(start, len, total_frames_);
        double fs = static_cast<double>(sample_rate_hz_);
        std::size_t block_frames = static_cast<std::size_t>(0.4 * fs + 0.5);
        if (block_frames < 4u) block_frames = 4u;
        std::size_t hop_frames = (std::max)(std::size_t{1u}, block_frames / 4u);
        constexpr std::size_t sub_slots = 4u;

        std::vector<detail::KwBiquad> s1(channel_count_, detail::KwBiquad::stage1(fs));
        std::vector<detail::KwBiquad> s2(channel_count_, detail::KwBiquad::stage2(fs));
        std::vector<double> sub_energy(sub_slots * channel_count_, 0.0);
        std::vector<double> block_powers;
        std::size_t cur_slot = 0u, slot_fill = 0u, total_slots_filled = 0u;
        double peak_lin = 0.0;

        std::vector<std::vector<double>> chunk(
            channel_count_, std::vector<double>(detail::RENDER_CHUNK_FRAMES, 0.0));
        std::uint64_t done = 0u;
        // ONE call-wide work budget (CWE-400 / CWE-407), identical to render_range: a
        // per-chunk budget would let a deep crossfade tree amplify one call enormously.
        std::uint64_t budget = MAX_RENDER_WORK_FRAMES;

        while (done < len) {
            std::uint64_t rem = len - done;
            std::size_t step = (rem < static_cast<std::uint64_t>(detail::RENDER_CHUNK_FRAMES))
                ? static_cast<std::size_t>(rem)
                : detail::RENDER_CHUNK_FRAMES;
            render_pieces_iter(channel_count_, start + done, step, chunk, budget);

            for (std::size_t i = 0u; i < step; ++i) {
                for (std::size_t ch = 0u; ch < channel_count_; ++ch) {
                    double x = chunk[ch][i];
                    double ax = detail::abs_d(x);
                    if (ax > peak_lin) peak_lin = ax;
                    double y = s2[ch].step(s1[ch].step(x));
                    sub_energy[cur_slot * channel_count_ + ch] += y * y;
                }
                slot_fill++;
                if (slot_fill == hop_frames) {
                    total_slots_filled++;
                    if (total_slots_filled >= sub_slots) {
                        double z_sum = 0.0;
                        for (std::size_t ch = 0u; ch < channel_count_; ++ch) {
                            double e_ch = 0.0;
                            double w = (ch == 3u || ch == 4u) ? 1.41 : 1.0;
                            for (std::size_t k = 0u; k < sub_slots; ++k) {
                                e_ch += sub_energy[k * channel_count_ + ch];
                            }
                            z_sum += w * (e_ch / static_cast<double>(sub_slots * hop_frames));
                        }
                        double l_j = (z_sum > 1.0e-30)
                            ? (-0.691 + 10.0 * std::log10(z_sum))
                            : detail::SILENCE_DBFS;
                        if (l_j > -70.0) {
                            block_powers.push_back(z_sum);
                        }
                    }
                    cur_slot = (cur_slot + 1u) % sub_slots;
                    for (std::size_t ch = 0u; ch < channel_count_; ++ch) {
                        sub_energy[cur_slot * channel_count_ + ch] = 0.0;
                    }
                    slot_fill = 0u;
                }
            }
            done += static_cast<std::uint64_t>(step);
        }

        if (total_slots_filled < sub_slots && len > 0u) {
            double z_sum = 0.0;
            for (std::size_t ch = 0u; ch < channel_count_; ++ch) {
                double e_ch = 0.0;
                double w = (ch == 3u || ch == 4u) ? 1.41 : 1.0;
                for (std::size_t k = 0u; k < sub_slots; ++k) {
                    e_ch += sub_energy[k * channel_count_ + ch];
                }
                z_sum += w * (e_ch / static_cast<double>(len));
            }
            double l_j = (z_sum > 1.0e-30)
                ? (-0.691 + 10.0 * std::log10(z_sum))
                : detail::SILENCE_DBFS;
            if (l_j > -70.0) {
                block_powers.push_back(z_sum);
            }
        }

        LoudnessResult res;
        res.peak_linear = peak_lin;
        res.peak_dbfs = (peak_lin > 1.0e-30) ? (20.0 * std::log10(peak_lin)) : detail::SILENCE_DBFS;
        if (block_powers.empty()) {
            res.integrated_lufs = detail::SILENCE_DBFS;
        } else {
            double sum_abs = 0.0;
            for (double p : block_powers) sum_abs += p;
            double rel_gate = -0.691 + 10.0 * std::log10(sum_abs / static_cast<double>(block_powers.size())) - 10.0;
            double sum_rel = 0.0;
            std::size_t rel_cnt = 0u;
            for (double p : block_powers) {
                double lb = -0.691 + 10.0 * std::log10(p);
                if (lb > rel_gate) {
                    sum_rel += p;
                    rel_cnt++;
                }
            }
            res.integrated_lufs = (rel_cnt == 0u)
                ? detail::SILENCE_DBFS
                : (-0.691 + 10.0 * std::log10(sum_rel / static_cast<double>(rel_cnt)));
        }
        return res;
    }

    void normalize_peak(std::uint64_t start, std::uint64_t len, double target_peak_db) {
        if (!detail::is_finite_d(target_peak_db) || target_peak_db < -120.0 || target_peak_db > 24.0) {
            throw EditError(Error::InvalidParameter, "target_peak_db out of range", "target_peak_db");
        }
        LoudnessResult m = measure_loudness(start, len);
        if (m.peak_linear <= 1.0e-30) {
            throw EditError(Error::InvalidParameter, "cannot normalize silence", "peak");
        }
        double scale = validate_gain(std::pow(10.0, (target_peak_db - m.peak_dbfs) / 20.0));
        apply_gain_range(start, len, scale);
    }

    void normalize_lufs(std::uint64_t start, std::uint64_t len, double target_lufs) {
        if (!detail::is_finite_d(target_lufs) || target_lufs < -69.0 || target_lufs > 0.0) {
            throw EditError(Error::InvalidParameter, "target_lufs out of range", "target_lufs");
        }
        LoudnessResult m = measure_loudness(start, len);
        if (m.integrated_lufs <= -70.0) {
            throw EditError(Error::InvalidParameter, "cannot normalize silent/below-gate span", "lufs");
        }
        double scale = validate_gain(std::pow(10.0, (target_lufs - m.integrated_lufs) / 20.0));
        apply_gain_range(start, len, scale);
    }

    void undo() {
        if (undo_stack_.empty()) {
            throw EditError(Error::EmptyUndoStack, "undo stack is empty", "undo");
        }
        TimelineSnapshot prev = std::move(undo_stack_.back());
        undo_stack_.pop_back();
        if (redo_stack_.size() >= MAX_UNDO_DEPTH) {
            redo_stack_.erase(redo_stack_.begin());
        }
        redo_stack_.push_back(TimelineSnapshot{std::move(pieces_), total_frames_});
        pieces_ = std::move(prev.pieces);
        total_frames_ = prev.total_frames;
    }

    void redo() {
        if (redo_stack_.empty()) {
            throw EditError(Error::EmptyRedoStack, "redo stack is empty", "redo");
        }
        TimelineSnapshot next = std::move(redo_stack_.back());
        redo_stack_.pop_back();
        if (undo_stack_.size() >= MAX_UNDO_DEPTH) {
            undo_stack_.pop_front();
        }
        undo_stack_.push_back(TimelineSnapshot{std::move(pieces_), total_frames_});
        pieces_ = std::move(next.pieces);
        total_frames_ = next.total_frames;
    }

    std::vector<std::vector<double>> render_range(
        std::uint64_t start_frame,
        std::size_t num_frames
    ) const {
        return render_range_internal(channel_count_, start_frame, num_frames);
    }

    std::vector<std::uint8_t> export_wav_bytes(
        std::uint64_t start_frame,
        std::size_t num_frames
    ) const {
        validate_wav_export_limits(num_frames);
        auto rendered = render_range(start_frame, num_frames);
        std::size_t total_samples = num_frames * channel_count_;
        std::size_t data_bytes = total_samples * 2u;
        std::size_t total_bytes = WAV_HEADER_BYTES + data_bytes;

        std::vector<std::uint8_t> wav(total_bytes, 0u);
        std::uint16_t ch16 = static_cast<std::uint16_t>(channel_count_);
        std::uint16_t block_align = static_cast<std::uint16_t>(ch16 * 2u);
        std::uint32_t byte_rate = sample_rate_hz_ * static_cast<std::uint32_t>(block_align);

        std::memcpy(wav.data() + 0, "RIFF", 4u);
        detail::write_u32_le(wav, 4u, static_cast<std::uint32_t>(total_bytes - 8u));
        std::memcpy(wav.data() + 8, "WAVE", 4u);
        std::memcpy(wav.data() + 12, "fmt ", 4u);
        detail::write_u32_le(wav, 16u, 16u);
        detail::write_u16_le(wav, 20u, 1u);
        detail::write_u16_le(wav, 22u, ch16);
        detail::write_u32_le(wav, 24u, sample_rate_hz_);
        detail::write_u32_le(wav, 28u, byte_rate);
        detail::write_u16_le(wav, 32u, block_align);
        detail::write_u16_le(wav, 34u, 16u);
        std::memcpy(wav.data() + 36, "data", 4u);
        detail::write_u32_le(wav, 40u, static_cast<std::uint32_t>(data_bytes));

        std::size_t pos = WAV_HEADER_BYTES;
        for (std::size_t f = 0u; f < num_frames; ++f) {
            for (std::size_t ch = 0u; ch < channel_count_; ++ch) {
                std::int16_t q = detail::float_to_pcm16_safe(rendered[ch][f]);
                detail::write_u16_le(wav, pos, static_cast<std::uint16_t>(q));
                pos += 2u;
            }
        }
        return wav;
    }

private:
    struct TimelineSnapshot {
        std::vector<AudioPiece> pieces;
        std::uint64_t total_frames = 0u;
    };

    std::uint32_t sample_rate_hz_ = 48000u;
    std::size_t channel_count_ = 1u;
    std::vector<AudioSource> sources_;
    std::vector<AudioPiece> pieces_;
    std::uint64_t total_frames_ = 0u;
    std::deque<TimelineSnapshot> undo_stack_;
    std::vector<TimelineSnapshot> redo_stack_;

    void reset_to_empty() noexcept {
        sources_.clear();
        pieces_.clear();
        total_frames_ = 0u;
        undo_stack_.clear();
        redo_stack_.clear();
    }

    void check_source_compat(const AudioSource& source) const {
        if (source.sample_rate_hz() != sample_rate_hz_) {
            throw EditError(Error::InvalidParameter, "source sample_rate_hz mismatch", "sample_rate_hz");
        }
        if (source.channel_count() != channel_count_) {
            throw EditError(Error::InvalidParameter, "source channel_count mismatch", "channel_count");
        }
    }

    void commit_edit(std::vector<AudioPiece> next_pieces, std::uint64_t next_total) {
        if (undo_stack_.size() >= MAX_UNDO_DEPTH) {
            undo_stack_.pop_front();
        }
        undo_stack_.push_back(TimelineSnapshot{std::move(pieces_), total_frames_});
        pieces_ = std::move(next_pieces);
        total_frames_ = next_total;
        redo_stack_.clear();
    }

    void apply_gain_range(std::uint64_t start, std::uint64_t len, double scale) {
        auto target = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, start, len);
        auto scaled = detail::transform_piece_list_iter(target, detail::XformMode::ScaleGain, 0u, 0u, scale);
        auto next_pieces = detail::coalesce_pieces(build_replace_pieces(start, len, scaled));
        (void)detail::count_and_depth_iter(next_pieces);
        commit_edit(std::move(next_pieces), total_frames_);
    }

    std::vector<AudioPiece> build_insert_pieces(
        std::uint64_t at,
        const std::vector<AudioPiece>& inserted
    ) const {
        if (at > total_frames_) {
            throw EditError(Error::OutOfBounds, "insert position exceeds total_frames", "at");
        }
        std::vector<AudioPiece> out;
        if (at > 0u) {
            auto pre = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, 0u, at);
            out.insert(out.end(), std::make_move_iterator(pre.begin()), std::make_move_iterator(pre.end()));
        }
        auto mid = detail::transform_piece_list_iter(inserted, detail::XformMode::Clone);
        out.insert(out.end(), std::make_move_iterator(mid.begin()), std::make_move_iterator(mid.end()));
        if (at < total_frames_) {
            auto post = detail::transform_piece_list_iter(
                pieces_, detail::XformMode::Slice, at, total_frames_ - at);
            out.insert(out.end(), std::make_move_iterator(post.begin()), std::make_move_iterator(post.end()));
        }
        return out;
    }

    std::vector<AudioPiece> build_replace_pieces(
        std::uint64_t start,
        std::uint64_t len,
        const std::vector<AudioPiece>& replacement
    ) const {
        std::uint64_t end = detail::checked_add_u64(start, len, "replace end");
        if (end > total_frames_) {
            throw EditError(Error::OutOfBounds, "replace exceeds total_frames", "range");
        }
        std::vector<AudioPiece> out;
        if (start > 0u) {
            auto pre = detail::transform_piece_list_iter(pieces_, detail::XformMode::Slice, 0u, start);
            out.insert(out.end(), std::make_move_iterator(pre.begin()), std::make_move_iterator(pre.end()));
        }
        auto mid = detail::transform_piece_list_iter(replacement, detail::XformMode::Clone);
        out.insert(out.end(), std::make_move_iterator(mid.begin()), std::make_move_iterator(mid.end()));
        if (end < total_frames_) {
            auto post = detail::transform_piece_list_iter(
                pieces_, detail::XformMode::Slice, end, total_frames_ - end);
            out.insert(out.end(), std::make_move_iterator(post.begin()), std::make_move_iterator(post.end()));
        }
        return out;
    }

    void validate_piece_tree(const std::vector<AudioPiece>& root) const {
        struct Visit {
            const AudioPiece* ptr;
            std::size_t depth;
        };
        std::vector<Visit> stack;
        stack.reserve(root.size());
        for (const auto& p : root) stack.push_back({&p, 0u});

        while (!stack.empty()) {
            Visit v = stack.back();
            stack.pop_back();
            if (v.depth > MAX_XFADE_DEPTH) {
                throw EditError(Error::LimitExceeded, "MAX_XFADE_DEPTH exceeded", "xfade_depth");
            }
            const AudioPiece& p = *v.ptr;
            if (!detail::valid_piece_kind_value(static_cast<int>(p.kind))) {
                throw EditError(Error::InvalidParameter, "unknown piece kind", "kind");
            }
            if (p.kind == AudioPiece::Kind::Source) {
                const AudioSource* src = get_source(p.span.buffer_id);
                if (src == nullptr) {
                    throw EditError(Error::NotFound, "piece buffer_id not found", "buffer_id");
                }
                (void)validate_gain(p.span.gain);
                (void)validate_range_u64(p.span.start_frame, p.span.len_frames, src->len_frames());
            } else if (p.kind == AudioPiece::Kind::Silence) {
                if (p.len_frames_val == 0u || p.len_frames_val > MAX_TOTAL_FRAMES) {
                    throw EditError(Error::InvalidParameter, "silence len out of bounds", "len_frames");
                }
            } else {
                if (p.len_frames_val == 0u || p.len_frames_val > MAX_TOTAL_FRAMES) {
                    throw EditError(Error::InvalidParameter, "crossfade len out of bounds", "len_frames");
                }
                if (!detail::valid_curve(p.curve)) {
                    throw EditError(Error::InvalidParameter, "invalid crossfade curve", "curve");
                }
                if (v.depth + 1u > MAX_XFADE_DEPTH) {
                    throw EditError(Error::LimitExceeded, "MAX_XFADE_DEPTH exceeded", "xfade_depth");
                }
                std::uint64_t win_end = detail::checked_add_u64(p.window_start, p.len_frames_val, "xfade win");
                if (win_end > p.total_xfade_frames) {
                    throw EditError(Error::InvalidParameter, "xfade window exceeds total", "window_start");
                }
                if (detail::sum_piece_frames(p.left) != p.len_frames_val ||
                    detail::sum_piece_frames(p.right) != p.len_frames_val) {
                    throw EditError(Error::InvalidParameter, "xfade branch length mismatch", "crossfade");
                }
                for (const auto& c : p.left) stack.push_back({&c, v.depth + 1u});
                for (const auto& c : p.right) stack.push_back({&c, v.depth + 1u});
            }
        }
    }

    std::vector<std::vector<double>> render_range_internal(
        std::size_t out_channels,
        std::uint64_t start_frame,
        std::size_t num_frames
    ) const {
        if (num_frames > MAX_RENDER_FRAMES) {
            throw EditError(Error::LimitExceeded, "MAX_RENDER_FRAMES exceeded", "num_frames");
        }
        std::uint64_t end_frame = detail::checked_add_u64(
            start_frame, static_cast<std::uint64_t>(num_frames), "render end");
        if (end_frame > total_frames_) {
            throw EditError(Error::OutOfBounds, "render_range exceeds total_frames", "render_range");
        }
        if (out_channels == 0u || out_channels > channel_count_) {
            throw EditError(Error::InvalidParameter, "out_channels invalid", "out_channels");
        }
        std::size_t total_samples = detail::checked_mul_sz(out_channels, num_frames, "render samples");
        detail::check_alloc_bytes(total_samples, sizeof(double), "render alloc");

        std::vector<std::vector<double>> out(out_channels, std::vector<double>(num_frames, 0.0));
        if (num_frames == 0u) {
            return out;
        }
        std::uint64_t budget = MAX_RENDER_WORK_FRAMES;
        render_pieces_iter(out_channels, start_frame, num_frames, out, budget);
        return out;
    }

    void render_pieces_iter(
        std::size_t out_channels,
        std::uint64_t start_frame,
        std::size_t num_frames,
        std::vector<std::vector<double>>& root_out,
        std::uint64_t& budget
    ) const {
        struct RenderFrame {
            const std::vector<AudioPiece>* list;
            std::uint64_t start_frame;
            std::uint64_t end_frame;
            std::size_t piece_idx;
            std::uint64_t cursor;
            std::vector<std::vector<double>>* out_buf;
            std::size_t out_base;
            std::size_t depth;
            int in_xfade;
            const AudioPiece* xf_piece;
            std::uint64_t xf_local_start;
            std::size_t xf_local_len;
            std::size_t xf_done;
            std::size_t xf_step;
            std::size_t xf_out_offset;
        };

        auto charge = [&](std::uint64_t frames) {
            if (frames > budget) {
                throw EditError(Error::LimitExceeded, "MAX_RENDER_WORK_FRAMES exceeded", "budget");
            }
            budget -= frames;
        };

        const std::size_t max_depth_slots = MAX_XFADE_DEPTH + 2u;
        std::vector<std::vector<std::vector<double>>> left_scratch(max_depth_slots);
        std::vector<std::vector<std::vector<double>>> right_scratch(max_depth_slots);
        auto ensure_scratch = [&](std::size_t d) {
            if (left_scratch[d].empty()) {
                left_scratch[d].assign(out_channels, std::vector<double>(detail::RENDER_CHUNK_FRAMES, 0.0));
                right_scratch[d].assign(out_channels, std::vector<double>(detail::RENDER_CHUNK_FRAMES, 0.0));
            }
        };

        std::vector<RenderFrame> stack;
        stack.reserve(max_depth_slots);
        stack.push_back(RenderFrame{
            &pieces_, start_frame, start_frame + static_cast<std::uint64_t>(num_frames),
            0u, 0u, &root_out, 0u, 0u, 0, nullptr, 0u, 0u, 0u, 0u, 0u
        });

        while (!stack.empty()) {
            RenderFrame& f = stack.back();
            if (f.depth > MAX_XFADE_DEPTH) {
                throw EditError(Error::LimitExceeded, "MAX_XFADE_DEPTH exceeded", "depth");
            }

            if (f.in_xfade == 1) {
                std::uint64_t chunk_start = f.xf_local_start + static_cast<std::uint64_t>(f.xf_done);
                std::size_t d = f.depth;
                const AudioPiece* xfp = f.xf_piece;
                std::size_t step = f.xf_step;
                f.in_xfade = 2;
                if (d + 1u > MAX_XFADE_DEPTH) {
                    throw EditError(Error::LimitExceeded, "MAX_XFADE_DEPTH exceeded", "depth");
                }
                stack.push_back(RenderFrame{
                    &xfp->right, chunk_start, chunk_start + static_cast<std::uint64_t>(step),
                    0u, 0u, &right_scratch[d], 0u, d + 1u, 0, nullptr, 0u, 0u, 0u, 0u, 0u
                });
                continue;
            } else if (f.in_xfade == 2) {
                const AudioPiece* xfp = f.xf_piece;
                std::uint64_t chunk_start = f.xf_local_start + static_cast<std::uint64_t>(f.xf_done);
                std::size_t d = f.depth;
                for (std::size_t i = 0u; i < f.xf_step; ++i) {
                    std::uint64_t local_idx = chunk_start + static_cast<std::uint64_t>(i);
                    std::uint64_t curve_pos = xfp->reversed
                        ? (xfp->window_start + ((xfp->len_frames_val - 1u) - local_idx))
                        : (xfp->window_start + local_idx);
                    auto [lg, rg] = crossfade_gains_at(xfp->curve, curve_pos, xfp->total_xfade_frames);
                    for (std::size_t ch = 0u; ch < out_channels; ++ch) {
                        double mixed = lg * left_scratch[d][ch][i] + rg * right_scratch[d][ch][i];
                        (*f.out_buf)[ch][f.xf_out_offset + f.xf_done + i] =
                            canonicalize_sample("crossfade_sample", mixed);
                    }
                }
                f.xf_done += f.xf_step;
                if (f.xf_done < f.xf_local_len) {
                    std::uint64_t next_cs = f.xf_local_start + static_cast<std::uint64_t>(f.xf_done);
                    f.xf_step = (std::min)(f.xf_local_len - f.xf_done, detail::RENDER_CHUNK_FRAMES);
                    std::size_t step = f.xf_step;
                    f.in_xfade = 1;
                    if (d + 1u > MAX_XFADE_DEPTH) {
                        throw EditError(Error::LimitExceeded, "MAX_XFADE_DEPTH exceeded", "depth");
                    }
                    stack.push_back(RenderFrame{
                        &xfp->left, next_cs, next_cs + static_cast<std::uint64_t>(step),
                        0u, 0u, &left_scratch[d], 0u, d + 1u, 0, nullptr, 0u, 0u, 0u, 0u, 0u
                    });
                    continue;
                } else {
                    f.in_xfade = 0;
                    f.cursor += xfp->len_frames();
                    f.piece_idx++;
                    if (f.cursor >= f.end_frame) {
                        stack.pop_back();
                    }
                    continue;
                }
            }

            if (f.piece_idx >= f.list->size() || f.cursor >= f.end_frame) {
                stack.pop_back();
                continue;
            }

            const AudioPiece& p = (*f.list)[f.piece_idx];
            if (!detail::valid_piece_kind_value(static_cast<int>(p.kind))) {
                throw EditError(Error::InvalidParameter, "unknown piece kind", "kind");
            }
            std::uint64_t plen = p.len_frames();
            std::uint64_t pend = detail::checked_add_u64(f.cursor, plen, "render cursor");
            if (pend > f.start_frame && f.cursor < f.end_frame) {
                std::uint64_t local_start = (f.start_frame > f.cursor) ? (f.start_frame - f.cursor) : 0u;
                std::uint64_t local_end = (std::min)(f.end_frame, pend) - f.cursor;
                std::size_t local_len = static_cast<std::size_t>(local_end - local_start);
                std::size_t out_offset = f.out_base + static_cast<std::size_t>(
                    (std::max)(f.cursor, f.start_frame) - f.start_frame);

                charge(static_cast<std::uint64_t>(local_len));

                if (p.kind == AudioPiece::Kind::Silence) {
                    for (std::size_t ch = 0u; ch < out_channels; ++ch) {
                        std::fill_n((*f.out_buf)[ch].begin() + static_cast<std::ptrdiff_t>(out_offset),
                                    local_len, 0.0);
                    }
                } else if (p.kind == AudioPiece::Kind::Source) {
                    const AudioSource* src = get_source(p.span.buffer_id);
                    if (src == nullptr) {
                        throw EditError(Error::NotFound, "source not found", "buffer_id");
                    }
                    std::uint64_t src_end = detail::checked_add_u64(
                        p.span.start_frame, p.span.len_frames, "source end");
                    if (src_end > src->len_frames()) {
                        throw EditError(Error::OutOfBounds, "source span OOB", "source");
                    }
                    const auto& src_ch = src->channels();
                    for (std::size_t i = 0u; i < local_len; ++i) {
                        std::uint64_t rel = local_start + static_cast<std::uint64_t>(i);
                        std::size_t fidx = p.span.reversed
                            ? static_cast<std::size_t>(src_end - 1u - rel)
                            : static_cast<std::size_t>(p.span.start_frame + rel);
                        for (std::size_t ch = 0u; ch < out_channels; ++ch) {
                            double raw = src_ch[ch][fidx] * p.span.gain;
                            double sv = p.span.inverted ? -raw : raw;
                            (*f.out_buf)[ch][out_offset + i] =
                                canonicalize_sample("rendered_sample", sv);
                        }
                    }
                } else {
                    std::size_t d = f.depth;
                    ensure_scratch(d);
                    f.xf_piece = &p;
                    f.xf_local_start = local_start;
                    f.xf_local_len = local_len;
                    f.xf_done = 0u;
                    f.xf_step = (std::min)(local_len, detail::RENDER_CHUNK_FRAMES);
                    f.xf_out_offset = out_offset;
                    f.in_xfade = 1;
                    std::size_t step = f.xf_step;
                    if (d + 1u > MAX_XFADE_DEPTH) {
                        throw EditError(Error::LimitExceeded, "MAX_XFADE_DEPTH exceeded", "depth");
                    }
                    stack.push_back(RenderFrame{
                        &p.left, local_start, local_start + static_cast<std::uint64_t>(step),
                        0u, 0u, &left_scratch[d], 0u, d + 1u, 0, nullptr, 0u, 0u, 0u, 0u, 0u
                    });
                    continue;
                }
            }
            f.cursor = pend;
            f.piece_idx++;
            if (f.cursor >= f.end_frame) {
                stack.pop_back();
            }
        }
    }

    void validate_wav_export_limits(std::size_t num_frames) const {
        if (num_frames == 0u) {
            throw EditError(Error::InvalidParameter, "export requires >= 1 frame", "num_frames");
        }
        if (num_frames > MAX_RENDER_FRAMES) {
            throw EditError(Error::LimitExceeded, "MAX_RENDER_FRAMES exceeded", "num_frames");
        }
        if (channel_count_ == 0u || channel_count_ > WAV_MAX_CHANNELS) {
            throw EditError(Error::PcmExportError, "channels exceed WAV_MAX_CHANNELS", "channels");
        }
        if (sample_rate_hz_ > WAV_MAX_SAMPLE_RATE_HZ) {
            throw EditError(Error::PcmExportError, "sample_rate_hz exceeds WAV limit", "sample_rate_hz");
        }
        std::size_t total_samples = detail::checked_mul_sz(num_frames, channel_count_, "wav samples");
        if (total_samples > WAV_MAX_SAMPLES) {
            throw EditError(Error::PcmExportError, "WAV_MAX_SAMPLES exceeded", "samples");
        }
        double duration = static_cast<double>(total_samples) / static_cast<double>(sample_rate_hz_);
        if (duration > WAV_MAX_DURATION_SEC) {
            throw EditError(Error::PcmExportError, "WAV_MAX_DURATION_SEC exceeded", "duration");
        }
        std::uint64_t data_bytes = detail::checked_mul_u64(
            static_cast<std::uint64_t>(total_samples), 2u, "wav data bytes");
        std::uint64_t total_bytes = detail::checked_add_u64(
            data_bytes, static_cast<std::uint64_t>(WAV_HEADER_BYTES), "wav file bytes");
        if (total_bytes > static_cast<std::uint64_t>(WAV_MAX_BYTES)) {
            throw EditError(Error::PcmExportError, "WAV_MAX_BYTES exceeded", "wav_bytes");
        }
    }
};

} // namespace audio_edit_core
} // namespace ca

#endif // CA_AUDIO_EDIT_CORE_HPP

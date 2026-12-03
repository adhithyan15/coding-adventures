// midi_core.hpp — Standard MIDI File (SMF), MIDI 1.0, MPE & Tempo-Map Core
//                  (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm, zero
// __int128 GNU extensions) in namespace `ca::midi_core`, matching the DAW03
// specification and Rust `midi-core` contract.
//
// Hardened for VER15 & Zero-CVE:
// - Pre-flight NULL, enum-domain, capacity, and slice bounds checks before
//   dereferencing or scanning (CWE-476 / CWE-125 / CWE-119 / CWE-787).
// - Strict 4-byte VLQ bound (0..=0x0FFFFFFF, CWE-835) and SMF caps
//   (16 MiB, 128 tracks, 500,000 events, 64 KiB SysEx/Meta, 65,536 tempos).
// - Portable 128-bit unsigned arithmetic for exact tick <-> us <-> sample
//   conversions with zero division-by-zero (CWE-369) or overflow (CWE-190).
// - Pure IEEE-754 double-precision exp2/rounding helpers with bounds checked
//   prior to FTZ (1.0e-30) and -0.0 canonicalization.
// - Strictly iterative execution (zero recursion, CWE-674; zero regex, CWE-1333)
//   and volatile zeroing for sensitive/transient state (CWE-415 / CWE-416).
#ifndef CA_MIDI_CORE_HPP
#define CA_MIDI_CORE_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <exception>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace ca {
namespace midi_core {

// Defensive resource bounds and MIDI constants (DAW03 / CWE-400 / CWE-835).
inline constexpr std::size_t MAX_MIDI_BYTES = 16u * 1024u * 1024u;
inline constexpr std::size_t MAX_TRACKS = 128u;
inline constexpr std::size_t MAX_EVENTS = 500000u;
inline constexpr std::size_t MAX_SYSEX_BYTES = 65536u;
inline constexpr std::size_t MAX_META_BYTES = 65536u;
inline constexpr std::size_t MAX_TEMPO_CHANGES = 65536u;
inline constexpr std::size_t MAX_VLQ_BYTES = 4u;
inline constexpr std::uint32_t MAX_VLQ_VALUE = 0x0FFFFFFFu;
inline constexpr std::uint16_t MIN_PPQN = 1u;
inline constexpr std::uint16_t MAX_PPQN = 32767u;
inline constexpr std::uint32_t MIN_TEMPO_US_PER_QUARTER = 1u;
inline constexpr std::uint32_t MAX_TEMPO_US_PER_QUARTER = 16777215u;
inline constexpr std::uint32_t DEFAULT_TEMPO_US_PER_QUARTER = 500000u;
inline constexpr std::uint32_t MIN_SAMPLE_RATE_HZ = 1u;
inline constexpr std::uint32_t MAX_SAMPLE_RATE_HZ = 384000u;
inline constexpr std::uint16_t PITCH_BEND_CENTER = 8192u;
inline constexpr std::uint16_t PITCH_BEND_MAX = 16383u;
inline constexpr std::uint8_t DEFAULT_MPE_BEND_RANGE_SEMITONES = 48u;
inline constexpr std::uint8_t MAX_MPE_BEND_RANGE_SEMITONES = 96u;

enum class MidiError {
    InvalidHeader = 0,
    InvalidTrackHeader,
    UnexpectedEof,
    VlqTooLong,
    VlqOverflow,
    MissingStatusByte,
    InvalidStatusByte,
    InvalidDataByte,
    LimitExceeded,
    InvalidParameter,
    ArithmeticOverflow,
    TrackLengthMismatch
};

class MidiException : public std::exception {
public:
    explicit MidiException(MidiError code,
                           const char* msg = "midi_core error",
                           const char* field = "") noexcept
        : code_(code), msg_(msg), field_(field) {}

    MidiError code() const noexcept { return code_; }
    const char* field() const noexcept { return field_; }
    const char* what() const noexcept override { return msg_; }

private:
    MidiError code_;
    const char* msg_;
    const char* field_;
};

// Volatile-zero arbitrary byte buffer and clear vector without reallocating.
inline void zeroize_bytes(void* ptr, std::size_t len) noexcept {
    if (ptr == nullptr || len == 0u) return;
    volatile unsigned char* vp = static_cast<volatile unsigned char*>(ptr);
    for (std::size_t i = 0u; i < len; ++i) {
        vp[i] = 0u;
    }
}

inline void zeroize_vec(std::vector<std::uint8_t>& buf) noexcept {
    if (!buf.empty()) {
        zeroize_bytes(buf.data(), buf.size());
        buf.clear();
    }
}

namespace detail {

[[noreturn]] inline void fail(MidiError code,
                              const char* msg,
                              const char* field = "") {
    throw MidiException(code, msg, field);
}

inline bool checked_add_size(std::size_t a,
                             std::size_t b,
                             std::size_t& out) noexcept {
    if (SIZE_MAX - a < b) return false;
    out = a + b;
    return true;
}

inline bool d_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

inline double d_canon_zero(double x) noexcept {
    return (x == 0.0) ? 0.0 : x;
}

inline double pow2i_d(int k) noexcept {
    double result = 1.0;
    double base = (k < 0) ? 0.5 : 2.0;
    unsigned int n = (k < 0)
                         ? static_cast<unsigned int>(-(k + 1)) + 1u
                         : static_cast<unsigned int>(k);
    while (n > 0u) {
        if ((n & 1u) != 0u) result *= base;
        n >>= 1;
        if (n > 0u) base *= base;
    }
    return result;
}

inline double d_exp2(double x) noexcept {
    constexpr double LN2 = 0.69314718055994530942;
    if (!d_isfinite(x)) return x;
    if (x >= 1024.0) return DBL_MAX;
    if (x < -1075.0) return 0.0;
    double kf = (x >= 0.0) ? (x + 0.5) : (x - 0.5);
    int k = static_cast<int>(kf);
    double f = x - static_cast<double>(k);
    double r = f * LN2;
    double term = 1.0;
    double sum = 1.0;
    for (int i = 1; i <= 17; ++i) {
        term *= r / static_cast<double>(i);
        sum += term;
    }
    if (k >= 1024) {
        double v = (sum * pow2i_d(1023)) * 2.0;
        return d_isfinite(v) ? v : DBL_MAX;
    }
    return sum * pow2i_d(k);
}

inline std::int64_t d_round_nonneg(double x) noexcept {
    std::int64_t t = static_cast<std::int64_t>(x);
    double frac = x - static_cast<double>(t);
    if (frac >= 0.5) t += 1;
    return t;
}

struct U128 {
    std::uint64_t hi = 0u;
    std::uint64_t lo = 0u;

    static constexpr U128 from_u64(std::uint64_t x) noexcept {
        return U128{0u, x};
    }

    static int cmp(U128 a, U128 b) noexcept {
        if (a.hi < b.hi) return -1;
        if (a.hi > b.hi) return 1;
        if (a.lo < b.lo) return -1;
        if (a.lo > b.lo) return 1;
        return 0;
    }

    static U128 sub(U128 a, U128 b) noexcept {
        std::uint64_t borrow = (a.lo < b.lo) ? 1u : 0u;
        return U128{a.hi - b.hi - borrow, a.lo - b.lo};
    }

    static bool add_checked(U128 a, U128 b, U128& out) noexcept {
        std::uint64_t lo = a.lo + b.lo;
        std::uint64_t carry = (lo < a.lo) ? 1u : 0u;
        if (a.hi > UINT64_MAX - b.hi) return false;
        std::uint64_t hi = a.hi + b.hi;
        if (hi > UINT64_MAX - carry) return false;
        hi += carry;
        out = U128{hi, lo};
        return true;
    }

    static U128 mul_u64_pair(std::uint64_t a, std::uint64_t b) noexcept {
        std::uint64_t a0 = a & UINT64_C(0xFFFFFFFF);
        std::uint64_t a1 = a >> 32;
        std::uint64_t b0 = b & UINT64_C(0xFFFFFFFF);
        std::uint64_t b1 = b >> 32;
        std::uint64_t p00 = a0 * b0;
        std::uint64_t p01 = a0 * b1;
        std::uint64_t p10 = a1 * b0;
        std::uint64_t p11 = a1 * b1;
        std::uint64_t mid = (p00 >> 32) + (p01 & UINT64_C(0xFFFFFFFF)) +
                            (p10 & UINT64_C(0xFFFFFFFF));
        return U128{
            p11 + (p01 >> 32) + (p10 >> 32) + (mid >> 32),
            (p00 & UINT64_C(0xFFFFFFFF)) | (mid << 32)
        };
    }

    static bool mul_u64_checked(U128 a, std::uint64_t b, U128& out) noexcept {
        U128 lo_prod = mul_u64_pair(a.lo, b);
        U128 hi_prod = mul_u64_pair(a.hi, b);
        if (hi_prod.hi != 0u) return false;
        return add_checked(lo_prod, U128{hi_prod.lo, 0u}, out);
    }

    static bool div_u64(U128 n, std::uint64_t d, U128& q_out) noexcept {
        if (d == 0u) return false;
        U128 d128 = from_u64(d);
        U128 q{0u, 0u};
        U128 r{0u, 0u};
        for (int i = 127; i >= 0; --i) {
            std::uint64_t bit = (i >= 64)
                                    ? ((n.hi >> static_cast<unsigned int>(i - 64)) & UINT64_C(1))
                                    : ((n.lo >> static_cast<unsigned int>(i)) & UINT64_C(1));
            std::uint64_t r_top = r.hi >> 63;
            r.hi = (r.hi << 1) | (r.lo >> 63);
            r.lo = (r.lo << 1) | bit;
            if (r_top != 0u || cmp(r, d128) >= 0) {
                r = sub(r, d128);
                if (i >= 64) {
                    q.hi |= (UINT64_C(1) << static_cast<unsigned int>(i - 64));
                } else {
                    q.lo |= (UINT64_C(1) << static_cast<unsigned int>(i));
                }
            }
        }
        q_out = q;
        return true;
    }

    bool to_u64_checked(std::uint64_t& out) const noexcept {
        if (hi != 0u) return false;
        out = lo;
        return true;
    }
};

inline std::uint16_t read_be_u16(const std::uint8_t* p) noexcept {
    return static_cast<std::uint16_t>(
        (static_cast<std::uint16_t>(p[0]) << 8) |
        static_cast<std::uint16_t>(p[1]));
}

inline std::uint32_t read_be_u32(const std::uint8_t* p) noexcept {
    return (static_cast<std::uint32_t>(p[0]) << 24) |
           (static_cast<std::uint32_t>(p[1]) << 16) |
           (static_cast<std::uint32_t>(p[2]) << 8) |
           static_cast<std::uint32_t>(p[3]);
}

inline void push_be_u16(std::vector<std::uint8_t>& out, std::uint16_t v) {
    out.push_back(static_cast<std::uint8_t>((v >> 8) & 0xFFu));
    out.push_back(static_cast<std::uint8_t>(v & 0xFFu));
}

inline void push_be_u32(std::vector<std::uint8_t>& out, std::uint32_t v) {
    out.push_back(static_cast<std::uint8_t>((v >> 24) & 0xFFu));
    out.push_back(static_cast<std::uint8_t>((v >> 16) & 0xFFu));
    out.push_back(static_cast<std::uint8_t>((v >> 8) & 0xFFu));
    out.push_back(static_cast<std::uint8_t>(v & 0xFFu));
}

} // namespace detail

// ---- Strict 4-Byte VLQ Codec ---------------------------------------------

struct VlqDecoded {
    std::uint32_t value = 0u;
    std::uint8_t consumed = 0u;

    bool operator==(const VlqDecoded& o) const noexcept {
        return value == o.value && consumed == o.consumed;
    }
    bool operator!=(const VlqDecoded& o) const noexcept { return !(*this == o); }
};

inline std::size_t encode_vlq_into(std::uint32_t value,
                                   std::vector<std::uint8_t>& out) {
    if (value > MAX_VLQ_VALUE) {
        detail::fail(MidiError::VlqOverflow,
                     "VLQ value exceeds 28-bit maximum", "value");
    }
    std::array<std::uint8_t, MAX_VLQ_BYTES> buf{};
    std::size_t len = 0u;
    if (value < 0x80u) {
        buf[0] = static_cast<std::uint8_t>(value);
        len = 1u;
    } else if (value < 0x4000u) {
        buf[0] = static_cast<std::uint8_t>(((value >> 7) & 0x7Fu) | 0x80u);
        buf[1] = static_cast<std::uint8_t>(value & 0x7Fu);
        len = 2u;
    } else if (value < 0x200000u) {
        buf[0] = static_cast<std::uint8_t>(((value >> 14) & 0x7Fu) | 0x80u);
        buf[1] = static_cast<std::uint8_t>(((value >> 7) & 0x7Fu) | 0x80u);
        buf[2] = static_cast<std::uint8_t>(value & 0x7Fu);
        len = 3u;
    } else {
        buf[0] = static_cast<std::uint8_t>(((value >> 21) & 0x7Fu) | 0x80u);
        buf[1] = static_cast<std::uint8_t>(((value >> 14) & 0x7Fu) | 0x80u);
        buf[2] = static_cast<std::uint8_t>(((value >> 7) & 0x7Fu) | 0x80u);
        buf[3] = static_cast<std::uint8_t>(value & 0x7Fu);
        len = 4u;
    }
    out.insert(out.end(), buf.begin(), buf.begin() + static_cast<std::ptrdiff_t>(len));
    return len;
}

inline std::vector<std::uint8_t> encode_vlq(std::uint32_t value) {
    std::vector<std::uint8_t> out;
    out.reserve(MAX_VLQ_BYTES);
    encode_vlq_into(value, out);
    return out;
}

inline std::pair<std::uint32_t, std::size_t> decode_vlq(
    const std::uint8_t* input,
    std::size_t input_len) {
    if (input == nullptr) {
        detail::fail(MidiError::InvalidParameter, "null VLQ input pointer", "input");
    }
    std::uint32_t value = 0u;
    std::size_t limit = (input_len < MAX_VLQ_BYTES) ? input_len : MAX_VLQ_BYTES;
    for (std::size_t i = 0u; i < limit; ++i) {
        std::uint8_t byte = input[i];
        value = (value << 7) | static_cast<std::uint32_t>(byte & 0x7Fu);
        if ((byte & 0x80u) == 0u) {
            return {value, i + 1u};
        }
        if (i + 1u == MAX_VLQ_BYTES) {
            detail::fail(MidiError::VlqTooLong, "VLQ exceeded maximum of 4 bytes");
        }
    }
    detail::fail(MidiError::UnexpectedEof, "unexpected EOF while reading VLQ");
}

inline std::pair<std::uint32_t, std::size_t> decode_vlq(
    const std::vector<std::uint8_t>& input) {
    static constexpr std::uint8_t kEmpty = 0u;
    return decode_vlq(input.empty() ? &kEmpty : input.data(), input.size());
}

inline VlqDecoded decode_vlq_checked(const std::uint8_t* input,
                                     std::size_t input_len) {
    auto res = decode_vlq(input, input_len);
    return VlqDecoded{res.first, static_cast<std::uint8_t>(res.second)};
}

inline VlqDecoded decode_vlq_checked(const std::vector<std::uint8_t>& input) {
    static constexpr std::uint8_t kEmpty = 0u;
    return decode_vlq_checked(input.empty() ? &kEmpty : input.data(), input.size());
}

// ---- Validation Helpers --------------------------------------------------

inline std::uint8_t validate_channel(std::uint8_t channel) {
    if (channel > 15u) {
        detail::fail(MidiError::InvalidParameter,
                     "MIDI channel out of range 0..=15", "channel");
    }
    return channel;
}

inline std::uint8_t validate_data7(const char* field, std::uint8_t value) {
    if (value > 127u) {
        detail::fail(MidiError::InvalidParameter,
                     "7-bit MIDI value out of range 0..=127", field);
    }
    return value;
}

inline std::uint16_t validate_pitch_bend_14(std::uint16_t value) {
    if (value > PITCH_BEND_MAX) {
        detail::fail(MidiError::InvalidParameter,
                     "14-bit pitch bend out of range 0..=16383", "pitch_bend");
    }
    return value;
}

inline std::uint8_t validate_bend_range(std::uint8_t semitones) {
    if (semitones > MAX_MPE_BEND_RANGE_SEMITONES) {
        detail::fail(MidiError::InvalidParameter,
                     "pitch bend range exceeds 96 semitones",
                     "bend_range_semitones");
    }
    return semitones;
}

inline std::uint16_t validate_ppqn(std::uint16_t ppqn) {
    if (ppqn < MIN_PPQN || ppqn > MAX_PPQN) {
        detail::fail(MidiError::InvalidParameter,
                     "PPQN out of range 1..=32767", "ppqn");
    }
    return ppqn;
}

inline std::uint32_t validate_tempo_us(std::uint32_t us_per_quarter) {
    if (us_per_quarter < MIN_TEMPO_US_PER_QUARTER ||
        us_per_quarter > MAX_TEMPO_US_PER_QUARTER) {
        detail::fail(MidiError::InvalidParameter,
                     "tempo us/quarter out of range 1..=16777215",
                     "us_per_quarter");
    }
    return us_per_quarter;
}

inline std::uint32_t validate_sample_rate(std::uint32_t sample_rate_hz) {
    if (sample_rate_hz < MIN_SAMPLE_RATE_HZ ||
        sample_rate_hz > MAX_SAMPLE_RATE_HZ) {
        detail::fail(MidiError::InvalidParameter,
                     "sample rate out of range 1..=384000", "sample_rate_hz");
    }
    return sample_rate_hz;
}

// ---- MIDI 1.0 Channel, SysEx & Meta Types --------------------------------

enum class ChannelMessageKind {
    NoteOff = 0,
    NoteOn,
    PolyAftertouch,
    ControlChange,
    ProgramChange,
    ChannelPressure,
    PitchBend
};

struct ChannelMessage {
    ChannelMessageKind kind = ChannelMessageKind::NoteOff;
    std::uint8_t channel = 0u;
    std::uint8_t data1 = 0u;
    std::uint8_t data2 = 0u;
    std::uint16_t pitch_bend = PITCH_BEND_CENTER;

    static ChannelMessage note_off(std::uint8_t ch, std::uint8_t note, std::uint8_t vel) noexcept {
        return ChannelMessage{ChannelMessageKind::NoteOff, ch, note, vel, PITCH_BEND_CENTER};
    }
    static ChannelMessage note_on(std::uint8_t ch, std::uint8_t note, std::uint8_t vel) noexcept {
        return ChannelMessage{ChannelMessageKind::NoteOn, ch, note, vel, PITCH_BEND_CENTER};
    }
    static ChannelMessage poly_aftertouch(std::uint8_t ch, std::uint8_t note, std::uint8_t pressure) noexcept {
        return ChannelMessage{ChannelMessageKind::PolyAftertouch, ch, note, pressure, PITCH_BEND_CENTER};
    }
    static ChannelMessage control_change(std::uint8_t ch, std::uint8_t ctrl, std::uint8_t val) noexcept {
        return ChannelMessage{ChannelMessageKind::ControlChange, ch, ctrl, val, PITCH_BEND_CENTER};
    }
    static ChannelMessage program_change(std::uint8_t ch, std::uint8_t prog) noexcept {
        return ChannelMessage{ChannelMessageKind::ProgramChange, ch, prog, 0u, PITCH_BEND_CENTER};
    }
    static ChannelMessage channel_pressure(std::uint8_t ch, std::uint8_t pressure) noexcept {
        return ChannelMessage{ChannelMessageKind::ChannelPressure, ch, pressure, 0u, PITCH_BEND_CENTER};
    }
    static ChannelMessage make_pitch_bend(std::uint8_t ch, std::uint16_t val) noexcept {
        return ChannelMessage{ChannelMessageKind::PitchBend, ch, 0u, 0u, val};
    }

    void validate() const {
        validate_channel(channel);
        switch (kind) {
            case ChannelMessageKind::NoteOff:
            case ChannelMessageKind::NoteOn:
                validate_data7("note", data1);
                validate_data7("velocity", data2);
                break;
            case ChannelMessageKind::PolyAftertouch:
                validate_data7("note", data1);
                validate_data7("pressure", data2);
                break;
            case ChannelMessageKind::ControlChange:
                validate_data7("controller", data1);
                validate_data7("value", data2);
                break;
            case ChannelMessageKind::ProgramChange:
                validate_data7("program", data1);
                break;
            case ChannelMessageKind::ChannelPressure:
                validate_data7("pressure", data1);
                break;
            case ChannelMessageKind::PitchBend:
                validate_pitch_bend_14(pitch_bend);
                break;
            default:
                detail::fail(MidiError::InvalidParameter,
                             "invalid ChannelMessageKind", "kind");
        }
    }

    std::uint8_t status_byte() const {
        validate();
        switch (kind) {
            case ChannelMessageKind::NoteOff: return static_cast<std::uint8_t>(0x80u | channel);
            case ChannelMessageKind::NoteOn: return static_cast<std::uint8_t>(0x90u | channel);
            case ChannelMessageKind::PolyAftertouch: return static_cast<std::uint8_t>(0xA0u | channel);
            case ChannelMessageKind::ControlChange: return static_cast<std::uint8_t>(0xB0u | channel);
            case ChannelMessageKind::ProgramChange: return static_cast<std::uint8_t>(0xC0u | channel);
            case ChannelMessageKind::ChannelPressure: return static_cast<std::uint8_t>(0xD0u | channel);
            case ChannelMessageKind::PitchBend: return static_cast<std::uint8_t>(0xE0u | channel);
            default:
                detail::fail(MidiError::InvalidParameter, "invalid ChannelMessageKind", "kind");
        }
    }

    void encode_into(std::vector<std::uint8_t>& out) const {
        std::uint8_t status = status_byte();
        out.push_back(status);
        switch (kind) {
            case ChannelMessageKind::NoteOff:
            case ChannelMessageKind::NoteOn:
            case ChannelMessageKind::PolyAftertouch:
            case ChannelMessageKind::ControlChange:
                out.push_back(data1);
                out.push_back(data2);
                break;
            case ChannelMessageKind::ProgramChange:
            case ChannelMessageKind::ChannelPressure:
                out.push_back(data1);
                break;
            case ChannelMessageKind::PitchBend:
                out.push_back(static_cast<std::uint8_t>(pitch_bend & 0x7Fu));
                out.push_back(static_cast<std::uint8_t>((pitch_bend >> 7) & 0x7Fu));
                break;
            default:
                detail::fail(MidiError::InvalidParameter, "invalid ChannelMessageKind", "kind");
        }
    }

    static std::pair<ChannelMessage, std::size_t> decode_with_status(
        std::uint8_t status,
        const std::uint8_t* data,
        std::size_t data_len) {
        if (data == nullptr) {
            detail::fail(MidiError::InvalidParameter, "null data pointer", "data");
        }
        std::uint8_t kind_hi = static_cast<std::uint8_t>(status & 0xF0u);
        std::uint8_t ch = static_cast<std::uint8_t>(status & 0x0Fu);
        if (kind_hi == 0x80u || kind_hi == 0x90u || kind_hi == 0xA0u ||
            kind_hi == 0xB0u || kind_hi == 0xE0u) {
            if (data_len < 2u) {
                detail::fail(MidiError::UnexpectedEof,
                             "unexpected EOF in 2-byte MIDI channel message");
            }
            std::uint8_t d0 = data[0];
            std::uint8_t d1 = data[1];
            if (d0 >= 0x80u || d1 >= 0x80u) {
                detail::fail(MidiError::InvalidDataByte,
                             "expected 7-bit MIDI data byte");
            }
            if (kind_hi == 0x80u) return {note_off(ch, d0, d1), 2u};
            if (kind_hi == 0x90u) return {note_on(ch, d0, d1), 2u};
            if (kind_hi == 0xA0u) return {poly_aftertouch(ch, d0, d1), 2u};
            if (kind_hi == 0xB0u) return {control_change(ch, d0, d1), 2u};
            std::uint16_t bend = static_cast<std::uint16_t>(
                static_cast<std::uint16_t>(d0) |
                (static_cast<std::uint16_t>(d1) << 7));
            return {make_pitch_bend(ch, bend), 2u};
        }
        if (kind_hi == 0xC0u || kind_hi == 0xD0u) {
            if (data_len < 1u) {
                detail::fail(MidiError::UnexpectedEof,
                             "unexpected EOF in 1-byte MIDI channel message");
            }
            std::uint8_t d0 = data[0];
            if (d0 >= 0x80u) {
                detail::fail(MidiError::InvalidDataByte,
                             "expected 7-bit MIDI data byte");
            }
            if (kind_hi == 0xC0u) return {program_change(ch, d0), 1u};
            return {channel_pressure(ch, d0), 1u};
        }
        detail::fail(MidiError::InvalidStatusByte, "invalid SMF channel status byte");
    }

    bool operator==(const ChannelMessage& o) const noexcept {
        if (kind != o.kind || channel != o.channel) return false;
        switch (kind) {
            case ChannelMessageKind::NoteOff:
            case ChannelMessageKind::NoteOn:
            case ChannelMessageKind::PolyAftertouch:
            case ChannelMessageKind::ControlChange:
                return data1 == o.data1 && data2 == o.data2;
            case ChannelMessageKind::ProgramChange:
            case ChannelMessageKind::ChannelPressure:
                return data1 == o.data1;
            case ChannelMessageKind::PitchBend:
                return pitch_bend == o.pitch_bend;
            default:
                return false;
        }
    }
    bool operator!=(const ChannelMessage& o) const noexcept { return !(*this == o); }
};

enum class SysExKind {
    F0 = 0,
    F7 = 1
};

enum class MetaEventKind {
    EndOfTrack = 0,
    SetTempo,
    TimeSignature,
    KeySignature,
    TrackName,
    Other
};

struct MetaEvent {
    MetaEventKind kind = MetaEventKind::EndOfTrack;
    std::uint8_t meta_type = 0x2Fu;
    std::uint32_t microseconds_per_quarter = DEFAULT_TEMPO_US_PER_QUARTER;
    std::uint8_t numerator = 4u;
    std::uint8_t denominator_pow2 = 2u;
    std::uint8_t clocks_per_click = 24u;
    std::uint8_t thirty_seconds_per_quarter = 8u;
    std::int8_t sharps_flats = 0;
    bool is_minor = false;
    std::vector<std::uint8_t> data;

    MetaEvent() = default;
    ~MetaEvent() { zeroize_vec(data); }
    MetaEvent(const MetaEvent&) = default;
    MetaEvent& operator=(const MetaEvent&) = default;
    MetaEvent(MetaEvent&&) noexcept = default;
    MetaEvent& operator=(MetaEvent&&) noexcept = default;

    static MetaEvent end_of_track() {
        MetaEvent m;
        m.kind = MetaEventKind::EndOfTrack;
        m.meta_type = 0x2Fu;
        return m;
    }

    static MetaEvent set_tempo(std::uint32_t us_per_quarter) {
        MetaEvent m;
        m.kind = MetaEventKind::SetTempo;
        m.meta_type = 0x51u;
        m.microseconds_per_quarter = us_per_quarter;
        return m;
    }

    static MetaEvent time_signature(std::uint8_t num,
                                    std::uint8_t den_pow2,
                                    std::uint8_t clocks,
                                    std::uint8_t thirty_seconds) {
        MetaEvent m;
        m.kind = MetaEventKind::TimeSignature;
        m.meta_type = 0x58u;
        m.numerator = num;
        m.denominator_pow2 = den_pow2;
        m.clocks_per_click = clocks;
        m.thirty_seconds_per_quarter = thirty_seconds;
        return m;
    }

    static MetaEvent key_signature(std::int8_t sf, bool minor) {
        MetaEvent m;
        m.kind = MetaEventKind::KeySignature;
        m.meta_type = 0x59u;
        m.sharps_flats = sf;
        m.is_minor = minor;
        return m;
    }

    static MetaEvent track_name(std::vector<std::uint8_t> bytes) {
        MetaEvent m;
        m.kind = MetaEventKind::TrackName;
        m.meta_type = 0x03u;
        m.data = std::move(bytes);
        return m;
    }

    static MetaEvent other(std::uint8_t ty, std::vector<std::uint8_t> bytes) {
        MetaEvent m;
        m.kind = MetaEventKind::Other;
        m.meta_type = ty;
        m.data = std::move(bytes);
        return m;
    }

    std::pair<std::uint8_t, std::vector<std::uint8_t>> to_raw() const {
        switch (kind) {
            case MetaEventKind::EndOfTrack:
                return {static_cast<std::uint8_t>(0x2Fu), {}};
            case MetaEventKind::SetTempo:
                validate_tempo_us(microseconds_per_quarter);
                return {static_cast<std::uint8_t>(0x51u),
                        {static_cast<std::uint8_t>((microseconds_per_quarter >> 16) & 0xFFu),
                         static_cast<std::uint8_t>((microseconds_per_quarter >> 8) & 0xFFu),
                         static_cast<std::uint8_t>(microseconds_per_quarter & 0xFFu)}};
            case MetaEventKind::TimeSignature:
                return {static_cast<std::uint8_t>(0x58u),
                        {numerator, denominator_pow2, clocks_per_click,
                         thirty_seconds_per_quarter}};
            case MetaEventKind::KeySignature:
                if (sharps_flats < -7 || sharps_flats > 7) {
                    detail::fail(MidiError::InvalidParameter,
                                 "key signature sharps_flats out of -7..=7",
                                 "sharps_flats");
                }
                return {static_cast<std::uint8_t>(0x59u),
                        {static_cast<std::uint8_t>(sharps_flats),
                         static_cast<std::uint8_t>(is_minor ? 1u : 0u)}};
            case MetaEventKind::TrackName:
                if (data.size() > MAX_META_BYTES) {
                    detail::fail(MidiError::LimitExceeded,
                                 "MAX_META_BYTES exceeded", "MAX_META_BYTES");
                }
                return {static_cast<std::uint8_t>(0x03u), data};
            case MetaEventKind::Other:
                if (meta_type >= 0x80u) {
                    detail::fail(MidiError::InvalidParameter,
                                 "meta_type must be < 0x80", "meta_type");
                }
                if (data.size() > MAX_META_BYTES) {
                    detail::fail(MidiError::LimitExceeded,
                                 "MAX_META_BYTES exceeded", "MAX_META_BYTES");
                }
                return {meta_type, data};
            default:
                detail::fail(MidiError::InvalidParameter, "invalid MetaEventKind", "kind");
        }
    }

    static MetaEvent from_raw(std::uint8_t meta_type,
                              const std::vector<std::uint8_t>& raw) {
        if (meta_type >= 0x80u) {
            detail::fail(MidiError::InvalidParameter,
                         "meta_type must be < 0x80", "meta_type");
        }
        if (raw.size() > MAX_META_BYTES) {
            detail::fail(MidiError::LimitExceeded,
                         "MAX_META_BYTES exceeded", "MAX_META_BYTES");
        }
        switch (meta_type) {
            case 0x2Fu:
                if (!raw.empty()) {
                    detail::fail(MidiError::InvalidParameter,
                                 "EndOfTrack meta event must be empty",
                                 "end_of_track");
                }
                return end_of_track();
            case 0x51u: {
                if (raw.size() != 3u) {
                    detail::fail(MidiError::InvalidParameter,
                                 "SetTempo meta event must be 3 bytes",
                                 "set_tempo");
                }
                std::uint32_t us = (static_cast<std::uint32_t>(raw[0]) << 16) |
                                   (static_cast<std::uint32_t>(raw[1]) << 8) |
                                   static_cast<std::uint32_t>(raw[2]);
                if (us < MIN_TEMPO_US_PER_QUARTER) {
                    detail::fail(MidiError::InvalidParameter,
                                 "SetTempo value cannot be zero",
                                 "microseconds_per_quarter");
                }
                return set_tempo(us);
            }
            case 0x58u:
                if (raw.size() != 4u) {
                    detail::fail(MidiError::InvalidParameter,
                                 "TimeSignature meta event must be 4 bytes",
                                 "time_signature");
                }
                return time_signature(raw[0], raw[1], raw[2], raw[3]);
            case 0x59u: {
                if (raw.size() != 2u) {
                    detail::fail(MidiError::InvalidParameter,
                                 "KeySignature meta event must be 2 bytes",
                                 "key_signature");
                }
                std::int8_t sf = static_cast<std::int8_t>(raw[0]);
                if (sf < -7 || sf > 7) {
                    detail::fail(MidiError::InvalidParameter,
                                 "key signature sharps_flats out of -7..=7",
                                 "sharps_flats");
                }
                if (raw[1] > 1u) {
                    detail::fail(MidiError::InvalidParameter,
                                 "key signature mode byte must be 0 or 1",
                                 "is_minor");
                }
                return key_signature(sf, raw[1] != 0u);
            }
            case 0x03u:
                return track_name(raw);
            default:
                return other(meta_type, raw);
        }
    }

    bool operator==(const MetaEvent& o) const noexcept {
        if (kind != o.kind) return false;
        switch (kind) {
            case MetaEventKind::EndOfTrack: return true;
            case MetaEventKind::SetTempo: return microseconds_per_quarter == o.microseconds_per_quarter;
            case MetaEventKind::TimeSignature:
                return numerator == o.numerator && denominator_pow2 == o.denominator_pow2 &&
                       clocks_per_click == o.clocks_per_click &&
                       thirty_seconds_per_quarter == o.thirty_seconds_per_quarter;
            case MetaEventKind::KeySignature:
                return sharps_flats == o.sharps_flats && is_minor == o.is_minor;
            case MetaEventKind::TrackName: return data == o.data;
            case MetaEventKind::Other: return meta_type == o.meta_type && data == o.data;
            default: return false;
        }
    }
    bool operator!=(const MetaEvent& o) const noexcept { return !(*this == o); }
};

enum class MidiEventType {
    Channel = 0,
    SysEx,
    Meta
};

struct MidiEventKind {
    MidiEventType type = MidiEventType::Channel;
    ChannelMessage channel{};
    SysExKind sysex_kind = SysExKind::F0;
    std::uint8_t meta_type = 0u;
    std::vector<std::uint8_t> data;

    MidiEventKind() = default;
    ~MidiEventKind() { zeroize_vec(data); }
    MidiEventKind(const MidiEventKind&) = default;
    MidiEventKind& operator=(const MidiEventKind&) = default;
    MidiEventKind(MidiEventKind&&) noexcept = default;
    MidiEventKind& operator=(MidiEventKind&&) noexcept = default;

    static MidiEventKind make_channel(ChannelMessage msg) {
        MidiEventKind k;
        k.type = MidiEventType::Channel;
        k.channel = msg;
        return k;
    }

    static MidiEventKind make_sysex(SysExKind sk, std::vector<std::uint8_t> bytes) {
        MidiEventKind k;
        k.type = MidiEventType::SysEx;
        k.sysex_kind = sk;
        k.data = std::move(bytes);
        return k;
    }

    static MidiEventKind make_meta(std::uint8_t mtype, std::vector<std::uint8_t> bytes) {
        MidiEventKind k;
        k.type = MidiEventType::Meta;
        k.meta_type = mtype;
        k.data = std::move(bytes);
        return k;
    }

    void validate() const {
        switch (type) {
            case MidiEventType::Channel:
                channel.validate();
                break;
            case MidiEventType::SysEx:
                if (sysex_kind != SysExKind::F0 && sysex_kind != SysExKind::F7) {
                    detail::fail(MidiError::InvalidParameter, "invalid SysExKind", "sysex_kind");
                }
                if (data.size() > MAX_SYSEX_BYTES) {
                    detail::fail(MidiError::LimitExceeded,
                                 "MAX_SYSEX_BYTES exceeded", "MAX_SYSEX_BYTES");
                }
                break;
            case MidiEventType::Meta:
                if (meta_type >= 0x80u) {
                    detail::fail(MidiError::InvalidParameter,
                                 "SMF meta_type must be < 0x80", "meta_type");
                }
                if (data.size() > MAX_META_BYTES) {
                    detail::fail(MidiError::LimitExceeded,
                                 "MAX_META_BYTES exceeded", "MAX_META_BYTES");
                }
                if (meta_type == 0x2Fu && !data.empty()) {
                    detail::fail(MidiError::InvalidParameter,
                                 "EndOfTrack meta payload must have length 0",
                                 "end_of_track");
                }
                break;
            default:
                detail::fail(MidiError::InvalidParameter, "invalid MidiEventType", "type");
        }
    }

    std::optional<MetaEvent> as_meta() const {
        if (type == MidiEventType::Meta) {
            return MetaEvent::from_raw(meta_type, data);
        }
        return std::nullopt;
    }

    bool operator==(const MidiEventKind& o) const noexcept {
        if (type != o.type) return false;
        switch (type) {
            case MidiEventType::Channel: return channel == o.channel;
            case MidiEventType::SysEx: return sysex_kind == o.sysex_kind && data == o.data;
            case MidiEventType::Meta: return meta_type == o.meta_type && data == o.data;
            default: return false;
        }
    }
    bool operator!=(const MidiEventKind& o) const noexcept { return !(*this == o); }
};

struct MidiEvent {
    std::uint32_t delta_ticks = 0u;
    MidiEventKind kind;

    static MidiEvent create(std::uint32_t delta_ticks_val, MidiEventKind ev_kind) {
        if (delta_ticks_val > MAX_VLQ_VALUE) {
            detail::fail(MidiError::VlqOverflow,
                         "delta_ticks exceeds MAX_VLQ_VALUE", "delta_ticks");
        }
        ev_kind.validate();
        return MidiEvent{delta_ticks_val, std::move(ev_kind)};
    }

    bool operator==(const MidiEvent& o) const noexcept {
        return delta_ticks == o.delta_ticks && kind == o.kind;
    }
    bool operator!=(const MidiEvent& o) const noexcept { return !(*this == o); }
};

// ---- Standard MIDI File (SMF Type 0 / 1 / 2) -----------------------------

enum class SmfFormat : std::uint16_t {
    SingleTrack = 0u,
    MultiTrackSync = 1u,
    MultiTrackAsync = 2u
};

inline SmfFormat smf_format_from_u16(std::uint16_t raw) {
    switch (raw) {
        case 0u: return SmfFormat::SingleTrack;
        case 1u: return SmfFormat::MultiTrackSync;
        case 2u: return SmfFormat::MultiTrackAsync;
        default:
            detail::fail(MidiError::InvalidHeader,
                         "unsupported SMF format (expected 0, 1, or 2)");
    }
}

enum class SmpteFps {
    Fps24 = 0,
    Fps25,
    Fps29Drop,
    Fps30
};

enum class TimeDivisionKind {
    TicksPerQuarter = 0,
    Smpte = 1
};

struct TimeDivision {
    TimeDivisionKind kind = TimeDivisionKind::TicksPerQuarter;
    std::uint16_t ppqn = 480u;
    SmpteFps smpte_fps = SmpteFps::Fps24;
    std::uint8_t ticks_per_frame = 1u;

    static TimeDivision ticks_per_quarter(std::uint16_t p) noexcept {
        return TimeDivision{TimeDivisionKind::TicksPerQuarter, p, SmpteFps::Fps24, 1u};
    }

    static TimeDivision smpte(SmpteFps fps, std::uint8_t tpf) noexcept {
        return TimeDivision{TimeDivisionKind::Smpte, 480u, fps, tpf};
    }

    static TimeDivision from_u16(std::uint16_t raw) {
        if ((raw & 0x8000u) == 0u) {
            std::uint16_t p = static_cast<std::uint16_t>(raw & 0x7FFFu);
            if (p < MIN_PPQN || p > MAX_PPQN) {
                detail::fail(MidiError::InvalidHeader, "SMF PPQN out of 1..=32767");
            }
            return ticks_per_quarter(p);
        }
        std::int8_t fps_byte = static_cast<std::int8_t>(
            static_cast<std::uint8_t>((raw >> 8) & 0xFFu));
        std::uint8_t tpf = static_cast<std::uint8_t>(raw & 0x00FFu);
        SmpteFps fps;
        switch (fps_byte) {
            case -24: fps = SmpteFps::Fps24; break;
            case -25: fps = SmpteFps::Fps25; break;
            case -29: fps = SmpteFps::Fps29Drop; break;
            case -30: fps = SmpteFps::Fps30; break;
            default:
                detail::fail(MidiError::InvalidHeader, "invalid SMPTE frame rate byte");
        }
        if (tpf == 0u) {
            detail::fail(MidiError::InvalidHeader, "SMPTE ticks_per_frame must be non-zero");
        }
        return smpte(fps, tpf);
    }

    std::uint16_t to_u16() const {
        if (kind == TimeDivisionKind::TicksPerQuarter) {
            if (ppqn < MIN_PPQN || ppqn > MAX_PPQN) {
                detail::fail(MidiError::InvalidHeader, "SMF PPQN out of 1..=32767");
            }
            return ppqn;
        }
        if (kind == TimeDivisionKind::Smpte) {
            if (ticks_per_frame == 0u) {
                detail::fail(MidiError::InvalidHeader, "SMPTE ticks_per_frame must be non-zero");
            }
            std::int8_t fps_byte = 0;
            switch (smpte_fps) {
                case SmpteFps::Fps24: fps_byte = -24; break;
                case SmpteFps::Fps25: fps_byte = -25; break;
                case SmpteFps::Fps29Drop: fps_byte = -29; break;
                case SmpteFps::Fps30: fps_byte = -30; break;
                default:
                    detail::fail(MidiError::InvalidHeader, "invalid SmpteFps");
            }
            std::uint16_t hi = static_cast<std::uint16_t>(
                static_cast<std::uint8_t>(fps_byte));
            return static_cast<std::uint16_t>((hi << 8) | static_cast<std::uint16_t>(ticks_per_frame));
        }
        detail::fail(MidiError::InvalidHeader, "invalid TimeDivisionKind");
    }

    bool operator==(const TimeDivision& o) const noexcept {
        if (kind != o.kind) return false;
        if (kind == TimeDivisionKind::TicksPerQuarter) return ppqn == o.ppqn;
        return smpte_fps == o.smpte_fps && ticks_per_frame == o.ticks_per_frame;
    }
    bool operator!=(const TimeDivision& o) const noexcept { return !(*this == o); }
};

struct MidiTrack {
    std::vector<MidiEvent> events;

    bool operator==(const MidiTrack& o) const noexcept { return events == o.events; }
    bool operator!=(const MidiTrack& o) const noexcept { return !(*this == o); }
};

struct MidiFile {
    SmfFormat format = SmfFormat::SingleTrack;
    TimeDivision division{};
    std::vector<MidiTrack> tracks;

    static MidiFile create(SmfFormat fmt,
                           TimeDivision div,
                           std::vector<MidiTrack> trks) {
        MidiFile f{fmt, div, std::move(trks)};
        f.validate();
        return f;
    }

    void validate() const {
        if (format != SmfFormat::SingleTrack &&
            format != SmfFormat::MultiTrackSync &&
            format != SmfFormat::MultiTrackAsync) {
            detail::fail(MidiError::InvalidHeader, "invalid SMF format");
        }
        (void)division.to_u16();
        if (tracks.empty()) {
            detail::fail(MidiError::InvalidHeader, "SMF must contain at least 1 track");
        }
        if (tracks.size() > MAX_TRACKS) {
            detail::fail(MidiError::LimitExceeded, "MAX_TRACKS exceeded", "MAX_TRACKS");
        }
        if (format == SmfFormat::SingleTrack && tracks.size() != 1u) {
            detail::fail(MidiError::InvalidHeader, "SMF Format 0 requires exactly 1 track");
        }
        std::size_t total_events = 0u;
        for (const auto& track : tracks) {
            if (track.events.empty()) {
                detail::fail(MidiError::TrackLengthMismatch,
                             "track has no events (missing EndOfTrack)");
            }
            for (std::size_t ev_idx = 0u; ev_idx < track.events.size(); ++ev_idx) {
                if (!detail::checked_add_size(total_events, 1u, total_events)) {
                    detail::fail(MidiError::ArithmeticOverflow, "event count overflow");
                }
                if (total_events > MAX_EVENTS) {
                    detail::fail(MidiError::LimitExceeded, "MAX_EVENTS exceeded", "MAX_EVENTS");
                }
                const auto& ev = track.events[ev_idx];
                if (ev.delta_ticks > MAX_VLQ_VALUE) {
                    detail::fail(MidiError::VlqOverflow, "delta_ticks exceeds MAX_VLQ_VALUE");
                }
                ev.kind.validate();
                bool is_eot = (ev.kind.type == MidiEventType::Meta &&
                               ev.kind.meta_type == 0x2Fu &&
                               ev.kind.data.empty());
                bool is_last = (ev_idx + 1u == track.events.size());
                if (is_eot && !is_last) {
                    detail::fail(MidiError::TrackLengthMismatch,
                                 "EndOfTrack appeared before end of track");
                }
                if (is_last && !is_eot) {
                    detail::fail(MidiError::TrackLengthMismatch,
                                 "track missing terminating EndOfTrack");
                }
            }
        }
    }

    bool operator==(const MidiFile& o) const noexcept {
        return format == o.format && division == o.division && tracks == o.tracks;
    }
    bool operator!=(const MidiFile& o) const noexcept { return !(*this == o); }
};

namespace detail {

inline MidiTrack parse_track(const std::uint8_t* track_slice,
                             std::size_t track_len,
                             std::size_t& total_events) {
    std::size_t cursor = 0u;
    std::optional<std::uint8_t> running_status;
    bool saw_eot = false;
    MidiTrack track;

    while (cursor < track_len) {
        if (saw_eot) {
            fail(MidiError::TrackLengthMismatch,
                 "trailing bytes after EndOfTrack (FF 2F 00)");
        }
        if (total_events >= MAX_EVENTS) {
            fail(MidiError::LimitExceeded, "MAX_EVENTS exceeded", "MAX_EVENTS");
        }
        auto delta_res = decode_vlq(track_slice + cursor, track_len - cursor);
        std::uint32_t delta_ticks = delta_res.first;
        cursor += delta_res.second;
        if (cursor >= track_len) {
            fail(MidiError::UnexpectedEof, "unexpected EOF waiting for event status");
        }

        std::uint8_t first = track_slice[cursor];
        MidiEventKind kind;
        if (first < 0x80u) {
            if (!running_status.has_value()) {
                fail(MidiError::MissingStatusByte,
                     "data byte encountered with no active running status");
            }
            auto ch_res = ChannelMessage::decode_with_status(
                *running_status, track_slice + cursor, track_len - cursor);
            cursor += ch_res.second;
            kind = MidiEventKind::make_channel(ch_res.first);
        } else {
            cursor += 1u;
            if (first >= 0x80u && first <= 0xEFu) {
                running_status = first;
                auto ch_res = ChannelMessage::decode_with_status(
                    first, track_slice + cursor, track_len - cursor);
                cursor += ch_res.second;
                kind = MidiEventKind::make_channel(ch_res.first);
            } else if (first == 0xF0u || first == 0xF7u) {
                running_status.reset();
                auto len_res = decode_vlq(track_slice + cursor, track_len - cursor);
                cursor += len_res.second;
                std::size_t payload_len = static_cast<std::size_t>(len_res.first);
                if (payload_len > MAX_SYSEX_BYTES) {
                    fail(MidiError::LimitExceeded, "MAX_SYSEX_BYTES exceeded", "MAX_SYSEX_BYTES");
                }
                if (payload_len > track_len - cursor) {
                    fail(MidiError::UnexpectedEof, "truncated SysEx payload");
                }
                std::vector<std::uint8_t> payload(
                    track_slice + cursor,
                    track_slice + cursor + payload_len);
                cursor += payload_len;
                kind = MidiEventKind::make_sysex(
                    first == 0xF0u ? SysExKind::F0 : SysExKind::F7,
                    std::move(payload));
            } else if (first == 0xFFu) {
                running_status.reset();
                if (cursor >= track_len) {
                    fail(MidiError::UnexpectedEof, "truncated Meta event type");
                }
                std::uint8_t meta_type = track_slice[cursor];
                if (meta_type >= 0x80u) {
                    fail(MidiError::InvalidDataByte, "Meta event type >= 0x80");
                }
                cursor += 1u;
                auto len_res = decode_vlq(track_slice + cursor, track_len - cursor);
                cursor += len_res.second;
                std::size_t payload_len = static_cast<std::size_t>(len_res.first);
                if (payload_len > MAX_META_BYTES) {
                    fail(MidiError::LimitExceeded, "MAX_META_BYTES exceeded", "MAX_META_BYTES");
                }
                if (payload_len > track_len - cursor) {
                    fail(MidiError::UnexpectedEof, "truncated Meta event payload");
                }
                if (meta_type == 0x2Fu) {
                    if (payload_len != 0u) {
                        fail(MidiError::TrackLengthMismatch,
                             "EndOfTrack must have length 0");
                    }
                    saw_eot = true;
                }
                std::vector<std::uint8_t> payload(
                    track_slice + cursor,
                    track_slice + cursor + payload_len);
                cursor += payload_len;
                kind = MidiEventKind::make_meta(meta_type, std::move(payload));
            } else {
                fail(MidiError::InvalidStatusByte, "invalid SMF status byte");
            }
        }

        total_events += 1u;
        track.events.push_back(MidiEvent{delta_ticks, std::move(kind)});
    }

    if (!saw_eot) {
        fail(MidiError::TrackLengthMismatch,
             "MTrk ended without EndOfTrack (FF 2F 00)");
    }
    return track;
}

} // namespace detail

inline MidiFile parse_smf(const std::uint8_t* bytes, std::size_t len) {
    if (bytes == nullptr) {
        detail::fail(MidiError::InvalidParameter, "null SMF input pointer", "bytes");
    }
    if (len > MAX_MIDI_BYTES) {
        detail::fail(MidiError::LimitExceeded, "MAX_MIDI_BYTES exceeded", "MAX_MIDI_BYTES");
    }
    if (len < 14u) {
        detail::fail(MidiError::UnexpectedEof, "truncated MThd header");
    }
    if (bytes[0] != 'M' || bytes[1] != 'T' || bytes[2] != 'h' || bytes[3] != 'd') {
        detail::fail(MidiError::InvalidHeader, "missing MThd magic bytes");
    }
    if (detail::read_be_u32(bytes + 4) != 6u) {
        detail::fail(MidiError::InvalidHeader, "MThd chunk length must be 6");
    }
    SmfFormat format = smf_format_from_u16(detail::read_be_u16(bytes + 8));
    std::size_t track_count = static_cast<std::size_t>(detail::read_be_u16(bytes + 10));
    if (track_count == 0u) {
        detail::fail(MidiError::InvalidHeader, "SMF header declares 0 tracks");
    }
    if (track_count > MAX_TRACKS) {
        detail::fail(MidiError::LimitExceeded, "MAX_TRACKS exceeded", "MAX_TRACKS");
    }
    if (format == SmfFormat::SingleTrack && track_count != 1u) {
        detail::fail(MidiError::InvalidHeader, "SMF Format 0 must declare 1 track");
    }
    TimeDivision division = TimeDivision::from_u16(detail::read_be_u16(bytes + 12));

    std::size_t pos = 14u;
    std::size_t total_events = 0u;
    std::vector<MidiTrack> tracks;
    tracks.reserve(track_count);

    for (std::size_t t = 0u; t < track_count; ++t) {
        if (len - pos < 8u) {
            detail::fail(MidiError::UnexpectedEof, "truncated MTrk chunk header");
        }
        if (bytes[pos] != 'M' || bytes[pos + 1u] != 'T' ||
            bytes[pos + 2u] != 'r' || bytes[pos + 3u] != 'k') {
            detail::fail(MidiError::InvalidTrackHeader, "expected MTrk magic");
        }
        std::size_t declared_len = static_cast<std::size_t>(
            detail::read_be_u32(bytes + pos + 4));
        pos += 8u;
        std::size_t avail = len - pos;
        if (declared_len > avail) {
            detail::fail(MidiError::TrackLengthMismatch,
                         "declared MTrk length exceeds remaining bytes");
        }
        tracks.push_back(detail::parse_track(bytes + pos, declared_len, total_events));
        pos += declared_len;
    }

    if (pos != len) {
        detail::fail(MidiError::InvalidTrackHeader,
                     "unexpected trailing bytes after final MTrk");
    }
    return MidiFile{format, division, std::move(tracks)};
}

inline MidiFile parse_smf(const std::vector<std::uint8_t>& bytes) {
    static constexpr std::uint8_t kEmpty = 0u;
    return parse_smf(bytes.empty() ? &kEmpty : bytes.data(), bytes.size());
}

inline std::vector<std::uint8_t> encode_smf(const MidiFile& file) {
    file.validate();
    std::uint16_t div_u16 = file.division.to_u16();
    std::uint16_t track_count_u16 = static_cast<std::uint16_t>(file.tracks.size());

    std::vector<std::uint8_t> out;
    out.reserve(14u + file.tracks.size() * 16u);
    out.push_back('M'); out.push_back('T'); out.push_back('h'); out.push_back('d');
    detail::push_be_u32(out, 6u);
    detail::push_be_u16(out, static_cast<std::uint16_t>(file.format));
    detail::push_be_u16(out, track_count_u16);
    detail::push_be_u16(out, div_u16);

    std::vector<std::uint8_t> trk_buf;
    for (const auto& track : file.tracks) {
        trk_buf.clear();
        for (const auto& ev : track.events) {
            encode_vlq_into(ev.delta_ticks, trk_buf);
            switch (ev.kind.type) {
                case MidiEventType::Channel:
                    ev.kind.channel.encode_into(trk_buf);
                    break;
                case MidiEventType::SysEx:
                    trk_buf.push_back(
                        ev.kind.sysex_kind == SysExKind::F0 ? 0xF0u : 0xF7u);
                    encode_vlq_into(static_cast<std::uint32_t>(ev.kind.data.size()),
                                    trk_buf);
                    trk_buf.insert(trk_buf.end(),
                                   ev.kind.data.begin(), ev.kind.data.end());
                    break;
                case MidiEventType::Meta:
                    trk_buf.push_back(0xFFu);
                    trk_buf.push_back(ev.kind.meta_type);
                    encode_vlq_into(static_cast<std::uint32_t>(ev.kind.data.size()),
                                    trk_buf);
                    trk_buf.insert(trk_buf.end(),
                                   ev.kind.data.begin(), ev.kind.data.end());
                    break;
            }
            std::size_t projected = 0u;
            if (!detail::checked_add_size(out.size(), 8u, projected) ||
                !detail::checked_add_size(projected, trk_buf.size(), projected)) {
                detail::fail(MidiError::ArithmeticOverflow, "SMF encoded byte size overflow");
            }
            if (projected > MAX_MIDI_BYTES) {
                detail::fail(MidiError::LimitExceeded, "MAX_MIDI_BYTES exceeded", "MAX_MIDI_BYTES");
            }
        }
        if (trk_buf.size() > static_cast<std::size_t>(UINT32_MAX)) {
            detail::fail(MidiError::TrackLengthMismatch,
                         "encoded track exceeded 32-bit chunk length");
        }
        out.push_back('M'); out.push_back('T'); out.push_back('r'); out.push_back('k');
        detail::push_be_u32(out, static_cast<std::uint32_t>(trk_buf.size()));
        out.insert(out.end(), trk_buf.begin(), trk_buf.end());
    }
    if (out.size() > MAX_MIDI_BYTES) {
        detail::fail(MidiError::LimitExceeded, "MAX_MIDI_BYTES exceeded", "MAX_MIDI_BYTES");
    }
    return out;
}

// ---- MPE (MIDI Polyphonic Expression) & Microtonal Glide -----------------

enum class MpeZoneKind {
    Lower = 0,
    Upper = 1
};

struct MpeZoneConfig {
    MpeZoneKind kind = MpeZoneKind::Lower;
    std::uint8_t member_channels = 0u;
    std::uint8_t member_pitch_bend_range_semitones = DEFAULT_MPE_BEND_RANGE_SEMITONES;
    std::uint8_t master_pitch_bend_range_semitones = 2u;

    static MpeZoneConfig create(MpeZoneKind k, std::uint8_t members) {
        if (k != MpeZoneKind::Lower && k != MpeZoneKind::Upper) {
            detail::fail(MidiError::InvalidParameter, "invalid MpeZoneKind", "kind");
        }
        if (members > 15u) {
            detail::fail(MidiError::InvalidParameter,
                         "member_channels out of 0..=15", "member_channels");
        }
        return MpeZoneConfig{k, members, DEFAULT_MPE_BEND_RANGE_SEMITONES, 2u};
    }

    MpeZoneConfig with_bend_ranges(std::uint8_t member_semis,
                                  std::uint8_t master_semis) const {
        validate_bend_range(member_semis);
        validate_bend_range(master_semis);
        MpeZoneConfig copy = *this;
        copy.member_pitch_bend_range_semitones = member_semis;
        copy.master_pitch_bend_range_semitones = master_semis;
        return copy;
    }

    std::uint8_t master_channel() const {
        if (kind == MpeZoneKind::Lower) return 0u;
        if (kind == MpeZoneKind::Upper) return 15u;
        detail::fail(MidiError::InvalidParameter, "invalid MpeZoneKind", "kind");
    }

    bool contains_member(std::uint8_t ch) const noexcept {
        if (member_channels == 0u || member_channels > 15u || ch > 15u) {
            return false;
        }
        if (kind == MpeZoneKind::Lower) {
            return ch >= 1u && ch <= member_channels;
        }
        if (kind == MpeZoneKind::Upper) {
            std::uint8_t low = static_cast<std::uint8_t>(15u - member_channels);
            return ch >= low && ch <= 14u;
        }
        return false;
    }

    bool operator==(const MpeZoneConfig& o) const noexcept {
        return kind == o.kind && member_channels == o.member_channels &&
               member_pitch_bend_range_semitones == o.member_pitch_bend_range_semitones &&
               master_pitch_bend_range_semitones == o.master_pitch_bend_range_semitones;
    }
    bool operator!=(const MpeZoneConfig& o) const noexcept { return !(*this == o); }
};

struct MpeConfiguration {
    std::optional<MpeZoneConfig> lower;
    std::optional<MpeZoneConfig> upper;

    static MpeConfiguration create(std::optional<MpeZoneConfig> l,
                                   std::optional<MpeZoneConfig> u) {
        if (l.has_value()) {
            if (l->kind != MpeZoneKind::Lower) {
                detail::fail(MidiError::InvalidParameter,
                             "lower zone must have MpeZoneKind::Lower", "lower");
            }
            validate_bend_range(l->member_pitch_bend_range_semitones);
            validate_bend_range(l->master_pitch_bend_range_semitones);
            if (l->member_channels > 15u) {
                detail::fail(MidiError::InvalidParameter,
                             "lower member_channels > 15", "member_channels");
            }
        }
        if (u.has_value()) {
            if (u->kind != MpeZoneKind::Upper) {
                detail::fail(MidiError::InvalidParameter,
                             "upper zone must have MpeZoneKind::Upper", "upper");
            }
            validate_bend_range(u->member_pitch_bend_range_semitones);
            validate_bend_range(u->master_pitch_bend_range_semitones);
            if (u->member_channels > 15u) {
                detail::fail(MidiError::InvalidParameter,
                             "upper member_channels > 15", "member_channels");
            }
        }
        std::uint16_t lc = l.has_value() ? l->member_channels : 0u;
        std::uint16_t uc = u.has_value() ? u->member_channels : 0u;
        if (lc > 0u && uc > 0u && lc + uc > 14u) {
            detail::fail(MidiError::InvalidParameter,
                         "overlapping MPE zones", "mpe_zones");
        }
        if (l.has_value() && l->member_channels == 0u) l.reset();
        if (u.has_value() && u->member_channels == 0u) u.reset();
        return MpeConfiguration{l, u};
    }

    static MpeConfiguration default_lower_15() noexcept {
        return MpeConfiguration{
            MpeZoneConfig{MpeZoneKind::Lower, 15u, DEFAULT_MPE_BEND_RANGE_SEMITONES, 2u},
            std::nullopt
        };
    }

    std::uint8_t bend_range_for_channel(std::uint8_t ch) const {
        validate_channel(ch);
        if (lower.has_value()) {
            if (ch == 0u) return lower->master_pitch_bend_range_semitones;
            if (lower->contains_member(ch)) return lower->member_pitch_bend_range_semitones;
        }
        if (upper.has_value()) {
            if (ch == 15u) return upper->master_pitch_bend_range_semitones;
            if (upper->contains_member(ch)) return upper->member_pitch_bend_range_semitones;
        }
        return 2u;
    }

    static std::vector<ChannelMessage> encode_mcm_messages(const MpeZoneConfig& zone) {
        if (zone.kind != MpeZoneKind::Lower && zone.kind != MpeZoneKind::Upper) {
            detail::fail(MidiError::InvalidParameter, "invalid MpeZoneKind", "kind");
        }
        if (zone.member_channels > 15u) {
            detail::fail(MidiError::InvalidParameter,
                         "member_channels out of 0..=15", "member_channels");
        }
        std::uint8_t ch = zone.master_channel();
        return {
            ChannelMessage::control_change(ch, 101u, 0u),
            ChannelMessage::control_change(ch, 100u, 6u),
            ChannelMessage::control_change(ch, 6u, zone.member_channels)
        };
    }

    bool operator==(const MpeConfiguration& o) const noexcept {
        return lower == o.lower && upper == o.upper;
    }
    bool operator!=(const MpeConfiguration& o) const noexcept { return !(*this == o); }
};

struct Millicents {
    std::int64_t cents_x1000 = 0;
    bool operator==(const Millicents& o) const noexcept { return cents_x1000 == o.cents_x1000; }
    bool operator!=(const Millicents& o) const noexcept { return !(*this == o); }
};

inline std::int64_t mpe_pitch_bend_cents_x1000(std::uint16_t bend_14,
                                               std::uint8_t bend_range_semitones) {
    if (bend_14 > PITCH_BEND_MAX) {
        detail::fail(MidiError::InvalidParameter,
                     "14-bit pitch bend out of 0..=16383", "bend_14");
    }
    validate_bend_range(bend_range_semitones);
    std::int64_t centered = static_cast<std::int64_t>(bend_14) -
                            static_cast<std::int64_t>(PITCH_BEND_CENTER);
    std::int64_t scaled = centered * static_cast<std::int64_t>(bend_range_semitones) *
                          INT64_C(100000);
    return scaled / static_cast<std::int64_t>(PITCH_BEND_CENTER);
}

inline Millicents mpe_pitch_bend_millicents(std::uint16_t bend_14,
                                            std::uint8_t bend_range_semitones) {
    return Millicents{mpe_pitch_bend_cents_x1000(bend_14, bend_range_semitones)};
}

inline double mpe_pitch_bend_semitones(std::uint16_t bend_14,
                                       std::uint8_t bend_range_semitones) {
    std::int64_t mc = mpe_pitch_bend_cents_x1000(bend_14, bend_range_semitones);
    return detail::d_canon_zero(static_cast<double>(mc) / 100000.0);
}

inline double mpe_note_frequency_hz(std::uint8_t note,
                                    std::uint16_t bend_14,
                                    std::uint8_t bend_range_semitones,
                                    double a4_hz) {
    if (note > 127u) {
        detail::fail(MidiError::InvalidParameter, "MIDI note out of 0..=127", "note");
    }
    if (!detail::d_isfinite(a4_hz) || a4_hz < 1.0e-30 || a4_hz > 100000.0) {
        detail::fail(MidiError::InvalidParameter,
                     "a4_hz must be finite in [1e-30, 100000]", "a4_hz");
    }
    double bend_semis = mpe_pitch_bend_semitones(bend_14, bend_range_semitones);
    double total_semis = (static_cast<double>(note) - 69.0) + bend_semis;
    double freq = a4_hz * detail::d_exp2(total_semis / 12.0);
    if (!detail::d_isfinite(freq) || freq < 0.0) {
        detail::fail(MidiError::InvalidParameter,
                     "computed MPE note frequency was non-finite", "frequency");
    }
    if (freq < 1.0e-30) {
        freq = 0.0;
    }
    return detail::d_canon_zero(freq);
}

inline std::uint16_t semitones_to_pitch_bend_14(double semitones_offset,
                                                std::uint8_t bend_range_semitones) {
    if (!detail::d_isfinite(semitones_offset)) {
        detail::fail(MidiError::InvalidParameter,
                     "pitch bend semitones offset must be finite",
                     "semitones_offset");
    }
    if (bend_range_semitones == 0u ||
        bend_range_semitones > MAX_MPE_BEND_RANGE_SEMITONES) {
        detail::fail(MidiError::InvalidParameter,
                     "bend_range_semitones must be in 1..=96",
                     "bend_range_semitones");
    }
    if (semitones_offset > -1.0e-30 && semitones_offset < 1.0e-30) {
        semitones_offset = 0.0;
    }
    double norm = semitones_offset / static_cast<double>(bend_range_semitones);
    if (norm < -1.0) norm = -1.0;
    if (norm > 1.0) norm = 1.0;
    double raw_d = static_cast<double>(PITCH_BEND_CENTER) +
                   norm * static_cast<double>(PITCH_BEND_CENTER);
    if (raw_d <= 0.0) return 0u;
    if (raw_d >= static_cast<double>(PITCH_BEND_MAX)) return PITCH_BEND_MAX;
    std::int64_t raw = detail::d_round_nonneg(raw_d);
    if (raw <= 0) return 0u;
    if (raw >= static_cast<std::int64_t>(PITCH_BEND_MAX)) return PITCH_BEND_MAX;
    return static_cast<std::uint16_t>(raw);
}

inline std::vector<MidiEvent> encode_meend_glide(std::uint8_t channel,
                                                 double start_semitones,
                                                 double end_semitones,
                                                 std::uint8_t bend_range_semitones,
                                                 std::size_t steps,
                                                 std::uint32_t step_delta_ticks) {
    validate_channel(channel);
    if (!detail::d_isfinite(start_semitones) || !detail::d_isfinite(end_semitones)) {
        detail::fail(MidiError::InvalidParameter,
                     "meend endpoints must be finite", "semitones");
    }
    if (steps == 0u) {
        detail::fail(MidiError::InvalidParameter, "steps must be >= 1", "steps");
    }
    if (steps > MAX_EVENTS) {
        detail::fail(MidiError::LimitExceeded, "MAX_EVENTS exceeded", "MAX_EVENTS");
    }
    if (step_delta_ticks > MAX_VLQ_VALUE) {
        detail::fail(MidiError::VlqOverflow, "step_delta_ticks exceeds MAX_VLQ_VALUE");
    }
    (void)semitones_to_pitch_bend_14(start_semitones, bend_range_semitones);

    if (start_semitones > -1.0e-30 && start_semitones < 1.0e-30) {
        start_semitones = 0.0;
    }
    if (end_semitones > -1.0e-30 && end_semitones < 1.0e-30) {
        end_semitones = 0.0;
    }

    std::vector<MidiEvent> events;
    events.reserve(steps);
    double denom = (steps <= 1u) ? 1.0 : static_cast<double>(steps - 1u);
    for (std::size_t i = 0u; i < steps; ++i) {
        double offset = 0.0;
        if (steps == 1u || i + 1u == steps) {
            offset = end_semitones;
        } else if (i == 0u) {
            offset = start_semitones;
        } else {
            double t = static_cast<double>(i) / denom;
            double span = end_semitones - start_semitones;
            if (detail::d_isfinite(span)) {
                offset = start_semitones + span * t;
            } else {
                offset = (1.0 - t) * start_semitones + t * end_semitones;
            }
        }
        std::uint16_t bend = semitones_to_pitch_bend_14(offset, bend_range_semitones);
        std::uint32_t delta = (i == 0u) ? 0u : step_delta_ticks;
        events.push_back(MidiEvent::create(
            delta,
            MidiEventKind::make_channel(ChannelMessage::make_pitch_bend(channel, bend))));
    }
    return events;
}

struct MpeMemberState {
    std::uint8_t channel = 0u;
    bool active = false;
    std::uint8_t note = 0u;
    std::uint8_t velocity = 0u;
    std::uint16_t pitch_bend_14 = PITCH_BEND_CENTER;
    std::uint8_t slide_cc74 = 64u;
    std::uint8_t pressure = 0u;

    bool operator==(const MpeMemberState& o) const noexcept {
        return channel == o.channel && active == o.active && note == o.note &&
               velocity == o.velocity && pitch_bend_14 == o.pitch_bend_14 &&
               slide_cc74 == o.slide_cc74 && pressure == o.pressure;
    }
    bool operator!=(const MpeMemberState& o) const noexcept { return !(*this == o); }
};

class MpeProcessor {
public:
    explicit MpeProcessor(MpeConfiguration cfg = MpeConfiguration{})
        : config_(MpeConfiguration::create(cfg.lower, cfg.upper)) {
        for (std::size_t i = 0u; i < 16u; ++i) {
            channels_[i].channel = static_cast<std::uint8_t>(i);
            rpn_msb_[i] = 127u;
            rpn_lsb_[i] = 127u;
        }
    }

    ~MpeProcessor() {
        zeroize_bytes(channels_.data(), sizeof(channels_));
        zeroize_bytes(rpn_msb_.data(), sizeof(rpn_msb_));
        zeroize_bytes(rpn_lsb_.data(), sizeof(rpn_lsb_));
    }

    MpeProcessor(const MpeProcessor&) = default;
    MpeProcessor& operator=(const MpeProcessor&) = default;
    MpeProcessor(MpeProcessor&&) noexcept = default;
    MpeProcessor& operator=(MpeProcessor&&) noexcept = default;

    const MpeConfiguration& config() const noexcept { return config_; }

    const MpeMemberState& channel_state(std::uint8_t ch) const {
        validate_channel(ch);
        return channels_[static_cast<std::size_t>(ch)];
    }

    std::vector<MpeMemberState> active_channels() const {
        std::vector<MpeMemberState> out;
        for (const auto& st : channels_) {
            if (st.active) out.push_back(st);
        }
        return out;
    }

    void process_message(const ChannelMessage& msg) {
        msg.validate();
        std::size_t ch = static_cast<std::size_t>(msg.channel);
        switch (msg.kind) {
            case ChannelMessageKind::NoteOn:
                if (msg.data2 == 0u) {
                    channels_[ch].active = false;
                    channels_[ch].velocity = 0u;
                } else {
                    channels_[ch].active = true;
                    channels_[ch].note = msg.data1;
                    channels_[ch].velocity = msg.data2;
                }
                break;
            case ChannelMessageKind::NoteOff:
                channels_[ch].active = false;
                channels_[ch].velocity = 0u;
                break;
            case ChannelMessageKind::PitchBend:
                channels_[ch].pitch_bend_14 = msg.pitch_bend;
                break;
            case ChannelMessageKind::ChannelPressure:
                channels_[ch].pressure = msg.data1;
                break;
            case ChannelMessageKind::ControlChange:
                if (msg.data1 == 74u) {
                    channels_[ch].slide_cc74 = msg.data2;
                } else if (msg.data1 == 98u || msg.data1 == 99u) {
                    rpn_msb_[ch] = 127u;
                    rpn_lsb_[ch] = 127u;
                } else if (msg.data1 == 101u) {
                    rpn_msb_[ch] = msg.data2;
                } else if (msg.data1 == 100u) {
                    rpn_lsb_[ch] = msg.data2;
                } else if (msg.data1 == 6u) {
                    apply_rpn_data_msb(msg.channel, msg.data2);
                } else if (msg.data1 == 123u) {
                    channels_[ch].active = false;
                }
                break;
            case ChannelMessageKind::PolyAftertouch:
            case ChannelMessageKind::ProgramChange:
                break;
        }
    }

private:
    void apply_rpn_data_msb(std::uint8_t ch, std::uint8_t value) {
        std::size_t idx = static_cast<std::size_t>(ch);
        if (rpn_msb_[idx] == 0u && rpn_lsb_[idx] == 6u) {
            if (ch == 0u) {
                std::optional<MpeZoneConfig> next_lower;
                if (value > 0u) {
                    std::uint8_t cnt = (value > 15u) ? 15u : value;
                    next_lower = MpeZoneConfig::create(MpeZoneKind::Lower, cnt);
                }
                std::optional<MpeZoneConfig> next_upper = config_.upper;
                if (next_lower.has_value() && next_upper.has_value() &&
                    static_cast<std::uint16_t>(next_lower->member_channels) +
                    static_cast<std::uint16_t>(next_upper->member_channels) > 14u) {
                    std::uint8_t avail = (next_lower->member_channels >= 14u)
                                             ? 0u
                                             : static_cast<std::uint8_t>(14u - next_lower->member_channels);
                    if (avail == 0u) {
                        next_upper.reset();
                    } else {
                        next_upper->member_channels = avail;
                    }
                }
                config_ = MpeConfiguration::create(next_lower, next_upper);
            } else if (ch == 15u) {
                std::optional<MpeZoneConfig> next_upper;
                if (value > 0u) {
                    std::uint8_t cnt = (value > 15u) ? 15u : value;
                    next_upper = MpeZoneConfig::create(MpeZoneKind::Upper, cnt);
                }
                std::optional<MpeZoneConfig> next_lower = config_.lower;
                if (next_lower.has_value() && next_upper.has_value() &&
                    static_cast<std::uint16_t>(next_lower->member_channels) +
                    static_cast<std::uint16_t>(next_upper->member_channels) > 14u) {
                    std::uint8_t avail = (next_upper->member_channels >= 14u)
                                             ? 0u
                                             : static_cast<std::uint8_t>(14u - next_upper->member_channels);
                    if (avail == 0u) {
                        next_lower.reset();
                    } else {
                        next_lower->member_channels = avail;
                    }
                }
                config_ = MpeConfiguration::create(next_lower, next_upper);
            }
        } else if (rpn_msb_[idx] == 0u && rpn_lsb_[idx] == 0u) {
            std::uint8_t clamped = (value > MAX_MPE_BEND_RANGE_SEMITONES)
                                       ? MAX_MPE_BEND_RANGE_SEMITONES
                                       : value;
            if (config_.lower.has_value()) {
                if (ch == 0u) {
                    config_.lower->master_pitch_bend_range_semitones = clamped;
                } else if (config_.lower->contains_member(ch)) {
                    config_.lower->member_pitch_bend_range_semitones = clamped;
                }
            }
            if (config_.upper.has_value()) {
                if (ch == 15u) {
                    config_.upper->master_pitch_bend_range_semitones = clamped;
                } else if (config_.upper->contains_member(ch)) {
                    config_.upper->member_pitch_bend_range_semitones = clamped;
                }
            }
        }
    }

    MpeConfiguration config_;
    std::array<MpeMemberState, 16> channels_{};
    std::array<std::uint8_t, 16> rpn_msb_{};
    std::array<std::uint8_t, 16> rpn_lsb_{};
};

// ---- Exact Tempo-Map & Timing Conversions --------------------------------

struct MicrosCount {
    std::uint64_t micros = 0u;
    bool operator==(const MicrosCount& o) const noexcept { return micros == o.micros; }
    bool operator!=(const MicrosCount& o) const noexcept { return !(*this == o); }
};

struct SampleCount {
    std::uint64_t samples = 0u;
    bool operator==(const SampleCount& o) const noexcept { return samples == o.samples; }
    bool operator!=(const SampleCount& o) const noexcept { return !(*this == o); }
};

inline std::uint32_t bpm_to_us_per_quarter(double bpm) {
    if (!detail::d_isfinite(bpm) || bpm <= 0.0) {
        detail::fail(MidiError::InvalidParameter,
                     "BPM must be finite and positive", "bpm");
    }
    double ratio = 60000000.0 / bpm;
    if (!detail::d_isfinite(ratio) || ratio < 0.5 ||
        ratio > static_cast<double>(MAX_TEMPO_US_PER_QUARTER) + 0.5) {
        detail::fail(MidiError::InvalidParameter,
                     "BPM yields out-of-range MIDI tempo", "bpm");
    }
    std::int64_t rounded = detail::d_round_nonneg(ratio);
    if (rounded < static_cast<std::int64_t>(MIN_TEMPO_US_PER_QUARTER) ||
        rounded > static_cast<std::int64_t>(MAX_TEMPO_US_PER_QUARTER)) {
        detail::fail(MidiError::InvalidParameter,
                     "BPM yields out-of-range MIDI tempo", "bpm");
    }
    return static_cast<std::uint32_t>(rounded);
}

inline std::uint64_t ticks_to_micros_checked(std::uint64_t delta_ticks,
                                             std::uint16_t ppqn,
                                             std::uint32_t us_per_quarter) {
    validate_ppqn(ppqn);
    validate_tempo_us(us_per_quarter);
    detail::U128 num = detail::U128::mul_u64_pair(delta_ticks, us_per_quarter);
    detail::U128 q{};
    (void)detail::U128::div_u64(num, ppqn, q);
    std::uint64_t out = 0u;
    if (!q.to_u64_checked(out)) {
        detail::fail(MidiError::ArithmeticOverflow, "ticks_to_micros overflow");
    }
    return out;
}

inline MicrosCount ticks_to_micros_count(std::uint64_t delta_ticks,
                                         std::uint16_t ppqn,
                                         std::uint32_t us_per_quarter) {
    return MicrosCount{ticks_to_micros_checked(delta_ticks, ppqn, us_per_quarter)};
}

inline std::uint64_t ticks_to_samples_checked(std::uint64_t delta_ticks,
                                              std::uint16_t ppqn,
                                              std::uint32_t us_per_quarter,
                                              std::uint32_t sample_rate_hz) {
    validate_ppqn(ppqn);
    validate_tempo_us(us_per_quarter);
    validate_sample_rate(sample_rate_hz);
    detail::U128 num = detail::U128::mul_u64_pair(delta_ticks, us_per_quarter);
    if (!detail::U128::mul_u64_checked(num, sample_rate_hz, num)) {
        detail::fail(MidiError::ArithmeticOverflow, "ticks_to_samples numerator overflow");
    }
    std::uint64_t den = static_cast<std::uint64_t>(ppqn) * UINT64_C(1000000);
    detail::U128 q{};
    (void)detail::U128::div_u64(num, den, q);
    std::uint64_t out = 0u;
    if (!q.to_u64_checked(out)) {
        detail::fail(MidiError::ArithmeticOverflow, "ticks_to_samples result overflow");
    }
    return out;
}

inline SampleCount ticks_to_sample_count(std::uint64_t delta_ticks,
                                         std::uint16_t ppqn,
                                         std::uint32_t us_per_quarter,
                                         std::uint32_t sample_rate_hz) {
    return SampleCount{
        ticks_to_samples_checked(delta_ticks, ppqn, us_per_quarter, sample_rate_hz)};
}

inline std::uint64_t micros_to_ticks_checked(std::uint64_t micros,
                                             std::uint16_t ppqn,
                                             std::uint32_t us_per_quarter) {
    validate_ppqn(ppqn);
    validate_tempo_us(us_per_quarter);
    detail::U128 num = detail::U128::mul_u64_pair(micros, ppqn);
    detail::U128 q{};
    (void)detail::U128::div_u64(num, us_per_quarter, q);
    std::uint64_t out = 0u;
    if (!q.to_u64_checked(out)) {
        detail::fail(MidiError::ArithmeticOverflow, "micros_to_ticks overflow");
    }
    return out;
}

inline std::uint64_t samples_to_ticks_checked(std::uint64_t samples,
                                              std::uint16_t ppqn,
                                              std::uint32_t us_per_quarter,
                                              std::uint32_t sample_rate_hz) {
    validate_ppqn(ppqn);
    validate_tempo_us(us_per_quarter);
    validate_sample_rate(sample_rate_hz);
    detail::U128 num = detail::U128::mul_u64_pair(samples, ppqn);
    if (!detail::U128::mul_u64_checked(num, UINT64_C(1000000), num)) {
        detail::fail(MidiError::ArithmeticOverflow, "samples_to_ticks numerator overflow");
    }
    std::uint64_t den = static_cast<std::uint64_t>(us_per_quarter) *
                        static_cast<std::uint64_t>(sample_rate_hz);
    detail::U128 q{};
    (void)detail::U128::div_u64(num, den, q);
    std::uint64_t out = 0u;
    if (!q.to_u64_checked(out)) {
        detail::fail(MidiError::ArithmeticOverflow, "samples_to_ticks result overflow");
    }
    return out;
}

struct TempoChange {
    std::uint64_t tick = 0u;
    std::uint32_t microseconds_per_quarter = DEFAULT_TEMPO_US_PER_QUARTER;

    bool operator==(const TempoChange& o) const noexcept {
        return tick == o.tick &&
               microseconds_per_quarter == o.microseconds_per_quarter;
    }
    bool operator!=(const TempoChange& o) const noexcept { return !(*this == o); }
};

class TempoMap {
public:
    static TempoMap create(std::uint16_t ppqn,
                           const std::vector<TempoChange>& changes) {
        validate_ppqn(ppqn);
        if (changes.size() > MAX_TEMPO_CHANGES) {
            detail::fail(MidiError::LimitExceeded,
                         "MAX_TEMPO_CHANGES exceeded", "MAX_TEMPO_CHANGES");
        }
        std::vector<TempoChange> norm;
        norm.reserve(changes.size() + 1u);
        for (const auto& entry : changes) {
            validate_tempo_us(entry.microseconds_per_quarter);
            if (!norm.empty()) {
                if (entry.tick < norm.back().tick) {
                    detail::fail(MidiError::InvalidParameter,
                                 "tempo map ticks must be non-decreasing",
                                 "tempo_changes");
                }
                if (entry.tick == norm.back().tick) {
                    norm.back().microseconds_per_quarter = entry.microseconds_per_quarter;
                    continue;
                }
            } else if (entry.tick > 0u) {
                norm.push_back(TempoChange{0u, DEFAULT_TEMPO_US_PER_QUARTER});
            }
            norm.push_back(entry);
        }
        if (norm.empty()) {
            norm.push_back(TempoChange{0u, DEFAULT_TEMPO_US_PER_QUARTER});
        }
        if (norm.size() > MAX_TEMPO_CHANGES) {
            detail::fail(MidiError::LimitExceeded,
                         "MAX_TEMPO_CHANGES exceeded", "MAX_TEMPO_CHANGES");
        }
        return TempoMap(ppqn, std::move(norm));
    }

    static TempoMap from_midi_file(const MidiFile& file) {
        file.validate();
        if (file.division.kind != TimeDivisionKind::TicksPerQuarter) {
            detail::fail(MidiError::InvalidParameter,
                         "TempoMap requires TicksPerQuarter time division",
                         "division");
        }
        std::uint16_t ppqn = validate_ppqn(file.division.ppqn);
        std::vector<TempoChange> raw;
        for (const auto& track : file.tracks) {
            std::uint64_t abs_tick = 0u;
            for (const auto& ev : track.events) {
                if (UINT64_MAX - abs_tick < static_cast<std::uint64_t>(ev.delta_ticks)) {
                    detail::fail(MidiError::ArithmeticOverflow,
                                 "tempo extraction tick sum overflow");
                }
                abs_tick += static_cast<std::uint64_t>(ev.delta_ticks);
                auto meta = ev.kind.as_meta();
                if (meta.has_value() && meta->kind == MetaEventKind::SetTempo) {
                    if (raw.size() >= MAX_TEMPO_CHANGES) {
                        detail::fail(MidiError::LimitExceeded,
                                     "MAX_TEMPO_CHANGES exceeded",
                                     "MAX_TEMPO_CHANGES");
                    }
                    raw.push_back(TempoChange{abs_tick, meta->microseconds_per_quarter});
                }
            }
        }
        std::stable_sort(raw.begin(), raw.end(),
                         [](const TempoChange& a, const TempoChange& b) {
                             return a.tick < b.tick;
                         });
        return create(ppqn, raw);
    }

    ~TempoMap() {
        if (!changes_.empty()) {
            zeroize_bytes(changes_.data(), changes_.size() * sizeof(TempoChange));
        }
    }

    TempoMap(const TempoMap&) = default;
    TempoMap& operator=(const TempoMap&) = default;
    TempoMap(TempoMap&&) noexcept = default;
    TempoMap& operator=(TempoMap&&) noexcept = default;

    std::uint16_t ticks_per_quarter() const noexcept { return ticks_per_quarter_; }
    const std::vector<TempoChange>& changes() const noexcept { return changes_; }

    std::uint64_t tick_to_micros(std::uint64_t tick) const {
        validate_invariants();
        detail::U128 num = integrated_tick_us_num(tick);
        detail::U128 q{};
        (void)detail::U128::div_u64(num, ticks_per_quarter_, q);
        std::uint64_t out = 0u;
        if (!q.to_u64_checked(out)) {
            detail::fail(MidiError::ArithmeticOverflow, "TempoMap::tick_to_micros overflow");
        }
        return out;
    }

    std::uint64_t tick_to_samples(std::uint64_t tick,
                                  std::uint32_t sample_rate_hz) const {
        validate_invariants();
        validate_sample_rate(sample_rate_hz);
        detail::U128 num = integrated_tick_us_num(tick);
        if (!detail::U128::mul_u64_checked(num, sample_rate_hz, num)) {
            detail::fail(MidiError::ArithmeticOverflow,
                         "TempoMap::tick_to_samples numerator overflow");
        }
        std::uint64_t den = static_cast<std::uint64_t>(ticks_per_quarter_) *
                            UINT64_C(1000000);
        detail::U128 q{};
        (void)detail::U128::div_u64(num, den, q);
        std::uint64_t out = 0u;
        if (!q.to_u64_checked(out)) {
            detail::fail(MidiError::ArithmeticOverflow,
                         "TempoMap::tick_to_samples result overflow");
        }
        return out;
    }

    std::uint64_t micros_to_tick(std::uint64_t micros) const {
        validate_invariants();
        detail::U128 target = detail::U128::mul_u64_pair(micros, ticks_per_quarter_);
        detail::U128 acc{0u, 0u};
        for (std::size_t i = 0u; i < changes_.size(); ++i) {
            TempoChange cur = changes_[i];
            std::uint64_t us = cur.microseconds_per_quarter;
            if (i + 1u < changes_.size()) {
                std::uint64_t seg_ticks = changes_[i + 1u].tick - cur.tick;
                detail::U128 seg_num = detail::U128::mul_u64_pair(seg_ticks, us);
                detail::U128 end_acc{};
                if (!detail::U128::add_checked(acc, seg_num, end_acc)) {
                    detail::fail(MidiError::ArithmeticOverflow, "micros_to_tick overflow");
                }
                if (detail::U128::cmp(end_acc, target) > 0) {
                    detail::U128 q{};
                    (void)detail::U128::div_u64(detail::U128::sub(target, acc), us, q);
                    std::uint64_t offset = 0u;
                    if (!q.to_u64_checked(offset) || UINT64_MAX - cur.tick < offset) {
                        detail::fail(MidiError::ArithmeticOverflow, "micros_to_tick overflow");
                    }
                    return cur.tick + offset;
                }
                acc = end_acc;
            } else {
                detail::U128 q{};
                (void)detail::U128::div_u64(detail::U128::sub(target, acc), us, q);
                std::uint64_t offset = 0u;
                if (!q.to_u64_checked(offset) || UINT64_MAX - cur.tick < offset) {
                    detail::fail(MidiError::ArithmeticOverflow, "micros_to_tick tail overflow");
                }
                return cur.tick + offset;
            }
        }
        return 0u;
    }

    std::uint64_t samples_to_tick(std::uint64_t samples,
                                  std::uint32_t sample_rate_hz) const {
        validate_invariants();
        validate_sample_rate(sample_rate_hz);
        detail::U128 target = detail::U128::mul_u64_pair(samples, ticks_per_quarter_);
        if (!detail::U128::mul_u64_checked(target, UINT64_C(1000000), target)) {
            detail::fail(MidiError::ArithmeticOverflow, "samples_to_tick target overflow");
        }
        detail::U128 acc{0u, 0u};
        for (std::size_t i = 0u; i < changes_.size(); ++i) {
            TempoChange cur = changes_[i];
            std::uint64_t rate_factor =
                static_cast<std::uint64_t>(cur.microseconds_per_quarter) *
                static_cast<std::uint64_t>(sample_rate_hz);
            if (i + 1u < changes_.size()) {
                std::uint64_t seg_ticks = changes_[i + 1u].tick - cur.tick;
                detail::U128 seg_num = detail::U128::mul_u64_pair(seg_ticks, rate_factor);
                detail::U128 end_acc{};
                if (!detail::U128::add_checked(acc, seg_num, end_acc)) {
                    detail::fail(MidiError::ArithmeticOverflow, "samples_to_tick overflow");
                }
                if (detail::U128::cmp(end_acc, target) > 0) {
                    detail::U128 q{};
                    (void)detail::U128::div_u64(detail::U128::sub(target, acc), rate_factor, q);
                    std::uint64_t offset = 0u;
                    if (!q.to_u64_checked(offset) || UINT64_MAX - cur.tick < offset) {
                        detail::fail(MidiError::ArithmeticOverflow, "samples_to_tick overflow");
                    }
                    return cur.tick + offset;
                }
                acc = end_acc;
            } else {
                detail::U128 q{};
                (void)detail::U128::div_u64(detail::U128::sub(target, acc), rate_factor, q);
                std::uint64_t offset = 0u;
                if (!q.to_u64_checked(offset) || UINT64_MAX - cur.tick < offset) {
                    detail::fail(MidiError::ArithmeticOverflow, "samples_to_tick tail overflow");
                }
                return cur.tick + offset;
            }
        }
        return 0u;
    }

private:
    TempoMap(std::uint16_t ppqn, std::vector<TempoChange> chg)
        : ticks_per_quarter_(ppqn), changes_(std::move(chg)) {
        validate_invariants();
    }

    void validate_invariants() const {
        validate_ppqn(ticks_per_quarter_);
        if (changes_.empty()) {
            detail::fail(MidiError::InvalidParameter,
                         "tempo map must not be empty", "changes");
        }
        if (changes_.size() > MAX_TEMPO_CHANGES) {
            detail::fail(MidiError::LimitExceeded,
                         "MAX_TEMPO_CHANGES exceeded", "MAX_TEMPO_CHANGES");
        }
        if (changes_[0].tick != 0u) {
            detail::fail(MidiError::InvalidParameter,
                         "tempo map must start at tick 0", "changes");
        }
        for (std::size_t i = 0u; i < changes_.size(); ++i) {
            validate_tempo_us(changes_[i].microseconds_per_quarter);
            if (i > 0u && changes_[i].tick < changes_[i - 1u].tick) {
                detail::fail(MidiError::InvalidParameter,
                             "tempo map ticks must be non-decreasing", "changes");
            }
        }
    }

    detail::U128 integrated_tick_us_num(std::uint64_t tick) const {
        detail::U128 acc{0u, 0u};
        for (std::size_t i = 0u; i < changes_.size(); ++i) {
            std::uint64_t seg_start = changes_[i].tick;
            if (tick <= seg_start) break;
            std::uint64_t seg_end = (i + 1u < changes_.size() && changes_[i + 1u].tick < tick)
                                        ? changes_[i + 1u].tick
                                        : tick;
            std::uint64_t seg_ticks = seg_end - seg_start;
            detail::U128 term = detail::U128::mul_u64_pair(
                seg_ticks, changes_[i].microseconds_per_quarter);
            if (!detail::U128::add_checked(acc, term, acc)) {
                detail::fail(MidiError::ArithmeticOverflow, "tempo map numerator overflow");
            }
        }
        return acc;
    }

    std::uint16_t ticks_per_quarter_ = 480u;
    std::vector<TempoChange> changes_;
};

} // namespace midi_core
} // namespace ca

#endif // CA_MIDI_CORE_HPP

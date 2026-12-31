// audio_restoration_test.cpp — Unit, Hostile-Input, Exact-Heap-Boundary, Warrant,
//                                Throughput, and SplitMix64 PBT Tests (pure ISO C++17).
#include "audio_restoration.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <new>
#include <type_traits>
#include <vector>

namespace {
std::size_t g_alloc_count = 0u;
std::size_t g_alloc_bytes = 0u;
bool g_track_allocs = false;

void* raw_malloc(std::size_t size) noexcept {
    return std::malloc(size);
}

void raw_free(void* p) noexcept {
    std::free(p);
}

// Indirect through volatile function pointers so GCC -O2 does not inline
// std::free() into std::allocator::deallocate() and trigger -Wmismatched-new-delete.
void* (*const volatile g_malloc_fn)(std::size_t) noexcept = &raw_malloc;
void (*const volatile g_free_fn)(void*) noexcept = &raw_free;
} // namespace

void* operator new(std::size_t size) {
    if (g_track_allocs) {
        ++g_alloc_count;
        g_alloc_bytes += size;
    }
    void* p = g_malloc_fn(size == 0u ? 1u : size);
    if (p == nullptr) {
        throw std::bad_alloc();
    }
    return p;
}

void operator delete(void* p) noexcept {
    g_free_fn(p);
}

void operator delete(void* p, std::size_t) noexcept {
    g_free_fn(p);
}

namespace ar = ca::audio_restoration;

// Rule-of-5 + nothrow-move trait verification
static_assert(std::is_copy_constructible<ar::SpectralDenoiser>::value, "SpectralDenoiser copy ctor");
static_assert(std::is_copy_assignable<ar::SpectralDenoiser>::value, "SpectralDenoiser copy assign");
static_assert(std::is_nothrow_move_constructible<ar::SpectralDenoiser>::value, "SpectralDenoiser nothrow move ctor");
static_assert(std::is_nothrow_move_assignable<ar::SpectralDenoiser>::value, "SpectralDenoiser nothrow move assign");
static_assert(std::is_copy_constructible<ar::DeClicker>::value, "DeClicker copy ctor");
static_assert(std::is_nothrow_move_constructible<ar::DeClicker>::value, "DeClicker nothrow move ctor");
static_assert(std::is_copy_constructible<ar::DeClipper>::value, "DeClipper copy ctor");
static_assert(std::is_nothrow_move_constructible<ar::DeClipper>::value, "DeClipper nothrow move ctor");
static_assert(std::is_copy_constructible<ar::DeHummer>::value, "DeHummer copy ctor");
static_assert(std::is_nothrow_move_constructible<ar::DeHummer>::value, "DeHummer nothrow move ctor");
static_assert(std::is_copy_constructible<ar::DeEsser>::value, "DeEsser copy ctor");
static_assert(std::is_nothrow_move_constructible<ar::DeEsser>::value, "DeEsser nothrow move ctor");
static_assert(std::is_copy_constructible<ar::DcRemover>::value, "DcRemover copy ctor");
static_assert(std::is_nothrow_move_constructible<ar::DcRemover>::value, "DcRemover nothrow move ctor");
static_assert(std::is_copy_constructible<ar::PhaseRepair>::value, "PhaseRepair copy ctor");
static_assert(std::is_nothrow_move_constructible<ar::PhaseRepair>::value, "PhaseRepair nothrow move ctor");
static_assert(std::is_copy_constructible<ar::RestorationChain>::value, "RestorationChain copy ctor");
static_assert(std::is_nothrow_move_constructible<ar::RestorationChain>::value, "RestorationChain nothrow move ctor");

namespace {

constexpr double T_PI = 3.14159265358979323846264338327950288;

double t_abs(double x) noexcept {
    return x < 0.0 ? -x : x;
}

double t_sin(double x) noexcept {
    const double two_pi = 2.0 * T_PI;
    const std::int64_t turns = static_cast<std::int64_t>(x / two_pi);
    double r = x - static_cast<double>(turns) * two_pi;
    if (r > T_PI) r -= two_pi;
    if (r < -T_PI) r += two_pi;
    const double r2 = r * r;
    double term = r;
    double sum = r;
    for (int n = 1; n <= 14; ++n) {
        term *= -r2 / static_cast<double>((2 * n) * (2 * n + 1));
        sum += term;
    }
    return sum;
}

double t_cos(double x) noexcept {
    return t_sin(x + 0.5 * T_PI);
}

double t_sqrt(double x) noexcept {
    if (x <= 0.0) return 0.0;
    double g = x >= 1.0 ? x : 1.0;
    for (int i = 0; i < 32; ++i) g = 0.5 * (g + x / g);
    return g;
}

bool is_pos_zero_bits(double x) noexcept {
    const double pz = 0.0;
    return std::memcmp(&x, &pz, sizeof(double)) == 0;
}

double make_neg_zero() noexcept {
    volatile double n = -1.0;
    volatile double z = 0.0;
    return n * z;
}

// IEEE-754 NaN / +-Inf built from exact bit patterns (no 0/0 or 1/0 => no
// -fsanitize=float-divide-by-zero trap).
double bits_to_double(std::uint64_t bits) noexcept {
    double d = 0.0;
    static_assert(sizeof(double) == sizeof(std::uint64_t), "IEEE-754 binary64 expected");
    std::memcpy(&d, &bits, sizeof d);
    return d;
}

double make_nan() noexcept { return bits_to_double(UINT64_C(0x7FF8000000000000)); }
double make_pos_inf() noexcept { return bits_to_double(UINT64_C(0x7FF0000000000000)); }
double make_neg_inf() noexcept { return bits_to_double(UINT64_C(0xFFF0000000000000)); }

template <typename F>
bool throws_err(ar::Error expected, F&& fn) {
    try {
        fn();
    } catch (const ar::RestorationError& e) {
        return e.code() == expected;
    } catch (...) {
        return false;
    }
    return false;
}

struct SplitMix64 {
    std::uint64_t state;
    explicit SplitMix64(std::uint64_t seed) : state(seed) {}

    std::uint64_t next() {
        state += UINT64_C(0x9E3779B97F4A7C15);
        std::uint64_t z = state;
        z = (z ^ (z >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)) * UINT64_C(0x94D049BB133111EB);
        return z ^ (z >> 31);
    }

    std::uint64_t bounded(std::uint64_t n) {
        const std::uint64_t threshold = (UINT64_C(0) - n) % n;
        for (;;) {
            const std::uint64_t x = next();
            if (x >= threshold) return x % n;
        }
    }

    double unit() {
        return static_cast<double>(next() >> 11) / 9007199254740992.0;
    }

    double bipolar() {
        return unit() * 2.0 - 1.0;
    }
};

void assert_hygienic_slice(const double* xs, std::size_t n) {
    const double neg_z = make_neg_zero();
    for (std::size_t i = 0u; i < n; ++i) {
        const double v = xs[i];
        ISO_CHECK((v == v) && ((v - v) == 0.0) && (v <= DBL_MAX) && (v >= -DBL_MAX));
        ISO_CHECK(t_abs(v) <= ar::MAX_SAMPLE_AMPLITUDE);
        ISO_CHECK(v == 0.0 || t_abs(v) >= ar::SUBNORMAL_THRESHOLD);
        ISO_CHECK(std::memcmp(&v, &neg_z, sizeof(double)) != 0);
    }
}

void assert_hygienic(const std::vector<double>& xs) {
    assert_hygienic_slice(xs.data(), xs.size());
}

void test_warrant_ops() {
    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_sample_rate(48000)), 48000);
    ISO_CHECK(throws_err(ar::Error::ZeroDivision, [] { ar::warrant::validate_sample_rate(0); }));
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [] { ar::warrant::validate_sample_rate(7999); }));
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [] { ar::warrant::validate_sample_rate(384001); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_channels(2)), 2);
    ISO_CHECK(throws_err(ar::Error::ZeroDimension, [] { ar::warrant::validate_channels(0); }));
    ISO_CHECK(throws_err(ar::Error::LimitExceeded, [] { ar::warrant::validate_channels(17); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_input_frames(1048576)), 1048576);
    ISO_CHECK(throws_err(ar::Error::LimitExceeded, [] { ar::warrant::validate_input_frames(1048577); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_fft_size(2048)), 2048);
    ISO_CHECK(throws_err(ar::Error::LimitExceeded, [] { ar::warrant::validate_fft_size(8193); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_reduction_cdb(2400)), 2400);
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [] { ar::warrant::validate_reduction_cdb(4801); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_freq_smoothing(15)), 15);
    ISO_CHECK(throws_err(ar::Error::LimitExceeded, [] { ar::warrant::validate_freq_smoothing(16); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_click_run(128)), 128);
    ISO_CHECK(throws_err(ar::Error::LimitExceeded, [] { ar::warrant::validate_click_run(129); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_clip_run(128)), 128);
    ISO_CHECK(throws_err(ar::Error::LimitExceeded, [] { ar::warrant::validate_clip_run(129); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_clip_threshold_milli(950)), 950);
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [] { ar::warrant::validate_clip_threshold_milli(99); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_hum_harmonics(10)), 10);
    ISO_CHECK(throws_err(ar::Error::LimitExceeded, [] { ar::warrant::validate_hum_harmonics(11); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_deess_freq_hz(6000, 48000)), 6000);
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [] { ar::warrant::validate_deess_freq_hz(6000, 8000); }));
    ISO_CHECK(throws_err(ar::Error::ZeroDivision, [] { ar::warrant::validate_deess_freq_hz(6000, 0); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_deess_ratio_centi(400)), 400);
    ISO_CHECK(throws_err(ar::Error::ZeroDivision, [] { ar::warrant::validate_deess_ratio_centi(0); }));

    ISO_CHECK_EQ_INT(static_cast<int>(ar::warrant::validate_dc_pole_bps(9950)), 9950);
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [] { ar::warrant::validate_dc_pole_bps(9499); }));

    ISO_CHECK_EQ_UINT(ar::warrant::charge_work_budget(100u, 25u), 75u);
    ISO_CHECK(throws_err(ar::Error::LimitExceeded, [] { ar::warrant::charge_work_budget(10u, 11u); }));

    ISO_CHECK_EQ_UINT(ar::warrant::flush_subnormal_abs(5u, 10u), 0u);
    ISO_CHECK_EQ_UINT(ar::warrant::flush_subnormal_abs(0u, 0u), 0u);
}

void test_core_unit_suite() {
    const double sr = 48000.0;

    // 1. DcRemover + Neumaier remove_dc_mean
    {
        const std::size_t n = 4096u;
        std::vector<double> sig(n);
        for (std::size_t i = 0u; i < n; ++i) {
            sig[i] = 0.35 + 0.4 * t_sin(2.0 * T_PI * 440.0 * static_cast<double>(i) / sr);
        }
        const auto centered = ar::remove_dc_mean(sig);
        double sum = 0.0;
        for (double x : centered) sum += x;
        ISO_CHECK(t_abs(sum / static_cast<double>(n)) < 1.0e-12);

        ar::DcRemover dc(1u);
        const auto filtered = dc.process(0u, sig);
        double tail = 0.0;
        for (std::size_t i = n / 2u; i < n; ++i) tail += filtered[i];
        ISO_CHECK(t_abs(tail / static_cast<double>(n / 2u)) < 0.01);
    }

    // 2. DeHummer
    {
        const std::size_t n = 16384u;
        std::vector<double> sig(n), clean_ref(n);
        for (std::size_t i = 0u; i < n; ++i) {
            const double t = static_cast<double>(i) / sr;
            clean_ref[i] = 0.5 * t_sin(2.0 * T_PI * 1000.0 * t);
            sig[i] = 0.3 * t_sin(2.0 * T_PI * 60.0 * t) +
                     0.2 * t_sin(2.0 * T_PI * 120.0 * t) + clean_ref[i];
        }
        ar::DeHummer hum(sr, 1u, ar::DeHummerConfig{ar::HumFrequency::Hz60, 5u, 20.0});
        for (std::size_t s = 0u; s < hum.stage_count(); ++s) {
            ISO_CHECK(hum.stage_max_pole_radius(s) < 1.0);
        }
        const auto out = hum.process(0u, sig);
        double err_b = 0.0, err_a = 0.0;
        for (std::size_t i = n / 2u; i < n; ++i) {
            const double db = sig[i] - clean_ref[i];
            const double da = out[i] - clean_ref[i];
            err_b += db * db;
            err_a += da * da;
        }
        ISO_CHECK(err_a < err_b * 0.02);
    }

    // 3. DeClicker & De-Crackle
    {
        const std::size_t n = 1024u;
        std::vector<double> clean(n);
        for (std::size_t i = 0u; i < n; ++i) {
            clean[i] = 0.4 * t_sin(2.0 * T_PI * 440.0 * static_cast<double>(i) / sr);
        }
        auto clicked = clean;
        clicked[200u] = 0.95;
        clicked[500u] = -0.98;
        clicked[501u] = -0.97;
        clicked[502u] = -0.96;

        ar::DeClicker dc;
        const auto repaired = dc.process(clicked);
        ISO_CHECK(dc.last_repaired_samples() >= 4u);
        ISO_CHECK(t_abs(repaired[200u] - clean[200u]) < 0.02);
        ISO_CHECK(t_abs(repaired[501u] - clean[501u]) < 0.02);
        ISO_CHECK(t_abs(repaired[700u] - clean[700u]) < 1.0e-12);

        auto crackled = clean;
        for (std::size_t i = 32u; i < n - 32u; i += 16u) {
            crackled[i] += ((i % 32u) == 0u) ? 0.12 : -0.11;
        }
        ar::DeClicker dcr(ar::DeClickerConfig::decrackle_default());
        const auto decrackled = dcr.process(crackled);
        ISO_CHECK(dcr.last_repaired_samples() > 20u);
        double mse_b = 0.0, mse_a = 0.0;
        for (std::size_t i = 0u; i < n; ++i) {
            mse_b += (crackled[i] - clean[i]) * (crackled[i] - clean[i]);
            mse_a += (decrackled[i] - clean[i]) * (decrackled[i] - clean[i]);
        }
        ISO_CHECK(mse_a < mse_b * 0.2);
    }

    // 4. DeClipper
    {
        const std::size_t n = 1024u;
        std::vector<double> unclipped(n), clipped(n);
        for (std::size_t i = 0u; i < n; ++i) {
            double v = 1.2 * t_sin(2.0 * T_PI * 220.0 * static_cast<double>(i) / sr);
            unclipped[i] = v;
            if (v > 0.85) v = 0.85;
            if (v < -0.85) v = -0.85;
            clipped[i] = v;
        }
        ar::DeClipper dclip(ar::DeClipperConfig{0.85, 128u, 0.0});
        const auto restored = dclip.process(clipped);
        ISO_CHECK(dclip.last_repaired_samples() > 0u);
        double mse_c = 0.0, mse_r = 0.0;
        for (std::size_t i = 0u; i < n; ++i) {
            mse_c += (clipped[i] - unclipped[i]) * (clipped[i] - unclipped[i]);
            mse_r += (restored[i] - unclipped[i]) * (restored[i] - unclipped[i]);
        }
        ISO_CHECK(mse_r < mse_c * 0.5);
    }

    // 5. DeEsser
    {
        const std::size_t n = 4096u;
        ar::DeEsser deess(sr, 1u, ar::DeEsserConfig{6500.0, 1.5, -24.0, 8.0, 1.0, 30.0, 12.0});
        ISO_CHECK(deess.max_pole_radius() < 1.0);
        std::vector<double> low(n), sib(n);
        for (std::size_t i = 0u; i < n; ++i) {
            low[i] = 0.5 * t_sin(2.0 * T_PI * 200.0 * static_cast<double>(i) / sr);
            sib[i] = 0.5 * t_sin(2.0 * T_PI * 6500.0 * static_cast<double>(i) / sr);
        }
        const auto out_low = deess.process(0u, low);
        double sli = 0.0, slo = 0.0;
        for (std::size_t i = n / 2u; i < n; ++i) {
            sli += low[i] * low[i];
            slo += out_low[i] * out_low[i];
        }
        ISO_CHECK(t_abs(t_sqrt(sli / static_cast<double>(n / 2u)) -
                        t_sqrt(slo / static_cast<double>(n / 2u))) < 0.01);

        deess.reset();
        const auto out_sib = deess.process(0u, sib);
        double ssi = 0.0, sso = 0.0;
        for (std::size_t i = n / 2u; i < n; ++i) {
            ssi += sib[i] * sib[i];
            sso += out_sib[i] * out_sib[i];
        }
        ISO_CHECK(t_sqrt(sso / static_cast<double>(n / 2u)) <
                  t_sqrt(ssi / static_cast<double>(n / 2u)) * 0.45);
    }

    // 6. SpectralDenoiser
    {
        const std::size_t n = 16384u;
        std::uint64_t st = UINT64_C(0x123456789ABCDEF0);
        std::vector<double> noise(n), noisy(n), clean(n);
        for (std::size_t i = 0u; i < n; ++i) {
            st = st * UINT64_C(6364136223846793005) + UINT64_C(1);
            noise[i] = (static_cast<double>(st >> 33) / 2147483648.0 - 0.5) * 0.06;
            clean[i] = 0.5 * t_sin(2.0 * T_PI * 1000.0 * static_cast<double>(i) / sr);
            noisy[i] = noise[i] + clean[i];
        }
        ar::SpectralDenoiser den(ar::SpectralDenoiserConfig{sr, 1024u, 256u, 24.0, 1.5, 3u, 0.7});
        den.capture_noise_profile(noise);
        const auto out = den.process(noisy);
        double mi = 0.0, mo = 0.0;
        for (std::size_t i = 1024u; i < n - 1024u; ++i) {
            mi += (noisy[i] - clean[i]) * (noisy[i] - clean[i]);
            mo += (out[i] - clean[i]) * (out[i] - clean[i]);
        }
        ISO_CHECK(mo < mi * 0.35);

        den.reset_temporal_state();
        std::vector<double> silent_prefix(1024u, 0.0);
        silent_prefix.insert(silent_prefix.end(), noisy.begin(), noisy.begin() + 4096);
        const auto edge_out = den.process(silent_prefix);
        double max_edge = 0.0;
        for (std::size_t i = 0u; i < 512u; ++i) {
            max_edge = std::max(max_edge, t_abs(edge_out[i]));
        }
        ISO_CHECK(max_edge < 1.0e-5);
    }

    // 7. PhaseRepair
    {
        const std::size_t n = 1024u;
        std::vector<double> ref(n), target(n);
        for (std::size_t i = 0u; i < n; ++i) {
            const double t = static_cast<double>(i) / sr;
            ref[i] = 0.6 * t_sin(2.0 * T_PI * 300.0 * t) + 0.3 * t_cos(2.0 * T_PI * 750.0 * t);
        }
        for (std::size_t i = 0u; i < n; ++i) {
            target[i] = (i >= 4u) ? -ref[i - 4u] : 0.0;
        }
        const auto align = ar::estimate_channel_phase_alignment(ref.data(), target.data(), n, 16u);
        ISO_CHECK(align.invert_polarity);
        ISO_CHECK_EQ_INT(static_cast<int>(align.delay_frames), 4);
        ISO_CHECK(align.correlation < -0.95);

        ar::PhaseRepairConfig pcfg;
        pcfg.per_channel[0].delay_samples = 4.0;
        pcfg.per_channel[1].invert_polarity = true;
        ar::PhaseRepair pr(sr, 2u, pcfg);
        const auto ch0_aligned = pr.process(0u, ref);
        const auto ch1_aligned = pr.process(1u, target);
        double max_diff = 0.0;
        for (std::size_t i = 8u; i < n; ++i) {
            max_diff = std::max(max_diff, t_abs(ch0_aligned[i] - ch1_aligned[i]));
        }
        ISO_CHECK(max_diff < 1.0e-12);

        ar::PhaseRepairConfig apcfg;
        apcfg.per_channel[0].delay_samples = 3.25;
        apcfg.per_channel[0].allpass_freq_hz = 1200.0;
        apcfg.per_channel[0].allpass_q = 1.0;
        apcfg.per_channel[0].allpass_stages = 2u;
        ar::PhaseRepair ap(sr, 1u, apcfg);
        ISO_CHECK(ap.max_pole_radius() < 1.0);
        std::vector<double> ap_in(n);
        for (std::size_t i = 0u; i < n; ++i) {
            ap_in[i] = 0.5 * t_sin(2.0 * T_PI * 1200.0 * static_cast<double>(i) / sr);
        }
        const auto ap_out = ap.process(0u, ap_in);
        assert_hygienic(ap_out);
        double ei = 0.0, eo = 0.0;
        for (std::size_t i = n / 2u; i < n; ++i) {
            ei += ap_in[i] * ap_in[i];
            eo += ap_out[i] * ap_out[i];
        }
        ISO_CHECK(t_abs(eo - ei) / ei < 0.02);
    }
}

void test_hostile_and_exact_heap_boundaries() {
    const double non_finites[3] = {make_nan(), make_pos_inf(), make_neg_inf()};
    for (double bad : non_finites) {
        ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { (void)ar::canonicalize_sample("s", bad); }));
        ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { ar::DcRemover(1u, ar::DcRemoverConfig{bad}); }));
        ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { ar::DeHummer(bad, 1u); }));
        ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { ar::DeClicker(ar::DeClickerConfig{bad}); }));
        ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { ar::DeClipper(ar::DeClipperConfig{bad}); }));
        ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] {
            ar::DeEsserConfig c;
            c.sibilance_freq_hz = bad;
            ar::DeEsser(48000.0, 1u, c);
        }));
        ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] {
            ar::SpectralDenoiserConfig c;
            c.reduction_db = bad;
            ar::SpectralDenoiser{c};
        }));
    }

    for (double tiny : {make_neg_zero(), 1.0e-31, -1.0e-31, 5.0e-324}) {
        const double clean = ar::canonicalize_sample("s", tiny);
        ISO_CHECK(clean == 0.0 && is_pos_zero_bits(clean));
    }

    // Atomic rollback on mid-block NaN & tight WorkBudget
    {
        ar::RestorationChain chain(48000.0, 2u);
        chain.add_dc_remover();
        chain.add_de_clipper();
        std::vector<std::vector<double>> bufs(2u, std::vector<double>(1024u, 0.5));
        const auto orig = bufs;
        ISO_CHECK(throws_err(ar::Error::LimitExceeded, [&] {
            chain.process_block_with_budget(bufs, 500u);
        }));
        ISO_CHECK(bufs == orig);

        bufs[1][1023] = make_nan();
        ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] {
            chain.process_block(bufs);
        }));
        ISO_CHECK(bufs[0] == orig[0]);
    }

    // Exact-size raw heap buffer boundaries
    static const std::size_t sizes[10] = {0u, 1u, 4u, 5u, 15u, 64u, 65u, 128u, 129u, 256u};
    for (std::size_t n : sizes) {
        std::vector<double> in(n);
        std::vector<double> out(n);
        for (std::size_t i = 0u; i < n; ++i) in[i] = 0.5 * t_sin(0.1 * static_cast<double>(i));
        if (n >= 10u) { in[0] = 0.99; in[n - 1u] = -0.99; }

        ar::DcRemover dc(1u);
        ar::DeHummer hum(48000.0, 1u);
        ar::DeClicker click(ar::DeClickerConfig::decrackle_default());
        ar::DeClipper clip;
        ar::DeEsser deess(48000.0, 1u);
        ar::PhaseRepairConfig pcfg;
        pcfg.per_channel[0].delay_samples = 2.5;
        pcfg.per_channel[0].allpass_stages = 1u;
        ar::PhaseRepair pr(48000.0, 1u, pcfg);
        ar::SpectralDenoiser den(ar::SpectralDenoiserConfig{48000.0, 64u, 16u, 12.0, 1.0, 3u, 0.7});
        den.capture_noise_profile(std::vector<double>(64u, 0.01));

        double* in_ptr = n > 0u ? in.data() : out.data();
        double* out_ptr = out.data();
        if (n > 0u) {
            ISO_CHECK(throws_err(ar::Error::Aliasing, [&] { dc.process(0u, in_ptr, in_ptr, n); }));
            ISO_CHECK(throws_err(ar::Error::NullPointer, [&] { dc.process(0u, nullptr, out_ptr, n); }));
        }
        dc.process(0u, in_ptr, out_ptr, n); assert_hygienic(out);
        hum.process(0u, in_ptr, out_ptr, n); assert_hygienic(out);
        click.process(in_ptr, out_ptr, n); assert_hygienic(out);
        clip.process(in_ptr, out_ptr, n); assert_hygienic(out);
        deess.process(0u, in_ptr, out_ptr, n); assert_hygienic(out);
        pr.process(0u, in_ptr, out_ptr, n); assert_hygienic(out);
        den.process(in_ptr, out_ptr, n); assert_hygienic(out);
    }
}

void test_max_frames_and_pbt() {
    const double sr = 48000.0;
    const std::size_t n = ar::MAX_INPUT_FRAMES;
    std::vector<double> sig(n);
    for (std::size_t i = 0u; i < n; ++i) {
        const double t = static_cast<double>(i) / sr;
        double s = 0.05 + 0.4 * t_sin(2.0 * T_PI * 440.0 * t) + 0.1 * t_sin(2.0 * T_PI * 60.0 * t);
        if ((i % 8192u) == 100u) s = 0.99;
        sig[i] = s;
    }

    ar::SpectralDenoiser den(ar::SpectralDenoiserConfig{sr, 1024u, 256u, 12.0, 1.0, 3u, 0.7});
    den.capture_noise_profile(std::vector<double>(2048u, 0.002));

    ar::RestorationChain chain(sr, 1u);
    chain.add_dc_remover();
    chain.add_de_hummer();
    chain.add_de_clicker();
    chain.add_de_clipper();
    chain.add_de_esser();
    chain.add_spectral_denoiser(den);

    std::vector<std::vector<double>> block;
    block.push_back(std::move(sig));
    chain.process_block(block);
    assert_hygienic_slice(block[0].data(), 1024u);
    assert_hygienic_slice(block[0].data() + (n - 1024u), 1024u);

    // SplitMix64 PBT: pole stability, 0dB bypass, chain equivalence
    SplitMix64 rng(UINT64_C(0xA0D3000111112222));
    for (int t = 0; t < 100; ++t) {
        const double r_sr = 8000.0 + rng.unit() * 376000.0;
        const std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(8u));
        const ar::HumFrequency freq = (rng.bounded(2u) == 0u) ? ar::HumFrequency::Hz50 : ar::HumFrequency::Hz60;
        const std::size_t harm = 1u + static_cast<std::size_t>(rng.bounded(ar::MAX_HUM_HARMONICS));
        const double q = 1.0 + rng.unit() * 99.0;
        ar::DeHummer hum(r_sr, ch, ar::DeHummerConfig{freq, harm, q});
        for (std::size_t s = 0u; s < hum.stage_count(); ++s) {
            ISO_CHECK(hum.stage_max_pole_radius(s) < 1.0);
        }
        const double max_sib = std::min(0.49 * r_sr, 12000.0);
        if (max_sib > 2050.0) {
            const double sib_f = 2000.0 + rng.unit() * (max_sib - 2000.0);
            ar::DeEsser de(r_sr, ch, ar::DeEsserConfig{
                sib_f, 0.5 + rng.unit() * 9.5, -60.0 + rng.unit() * 60.0,
                1.0 + rng.unit() * 19.0, 0.1 + rng.unit() * 99.9,
                5.0 + rng.unit() * 495.0, rng.unit() * 24.0
            });
            ISO_CHECK(de.max_pole_radius() < 1.0);
        }
    }

    for (int t = 0; t < 10; ++t) {
        const std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(4u));
        const std::size_t frames = 512u + static_cast<std::size_t>(rng.bounded(512u));
        std::vector<std::vector<double>> inputs(ch, std::vector<double>(frames));
        for (std::size_t c = 0u; c < ch; ++c) {
            for (std::size_t i = 0u; i < frames; ++i) {
                inputs[c][i] = rng.bipolar() * 0.9;
            }
        }
        ar::SpectralDenoiser sden(ar::SpectralDenoiserConfig{sr, 256u, 64u, 12.0, 1.0, 3u, 0.7});
        sden.capture_noise_profile(std::vector<double>(512u, 0.01));

        ar::RestorationChain c_chain(sr, ch);
        c_chain.add_dc_remover();
        c_chain.add_de_hummer();
        c_chain.add_de_clicker();
        c_chain.add_de_clipper(ar::DeClipperConfig{0.75, 128u, 0.0});
        c_chain.add_de_esser();
        c_chain.add_spectral_denoiser(sden);

        const auto chain_out = c_chain.process(inputs);
        for (std::size_t c = 0u; c < ch; ++c) {
            ar::DcRemover dc(1u);
            ar::DeHummer hum(sr, 1u);
            ar::DeClicker click;
            ar::DeClipper clip(ar::DeClipperConfig{0.75, 128u, 0.0});
            ar::DeEsser deess(sr, 1u);
            ar::SpectralDenoiser ch_den(sden);
            auto s1 = dc.process(0u, inputs[c]);
            auto s2 = hum.process(0u, s1);
            auto s3 = click.process(s2);
            auto s4 = clip.process(s3);
            auto s5 = deess.process(0u, s4);
            auto s6 = ch_den.process(s5);
            ISO_CHECK(chain_out[c] == s6);
        }
    }
}

// ---------------------------------------------------------------------------
// Round-1 audit regression tests (F3, F7, F8, F9, F10)
// ---------------------------------------------------------------------------

void test_audit_f3_moved_from_safety() {
    const double sr = 48000.0;
    std::vector<double> buf(256u, 0.1);

    {
        ar::SpectralDenoiser a(ar::SpectralDenoiserConfig{sr, 256u, 64u, 12.0, 1.0, 3u, 0.7});
        a.capture_noise_profile(std::vector<double>(512u, 0.01));
        ISO_CHECK(a.has_noise_profile());
        ar::SpectralDenoiser b(std::move(a));
        ISO_CHECK(b.has_noise_profile());
        ISO_CHECK(!a.has_noise_profile());  // NOLINT(bugprone-use-after-move)
        ISO_CHECK(a.noise_profile().empty());
        ISO_CHECK(throws_err(ar::Error::MissingNoiseProfile, [&] { (void)a.process(buf); }));
        ISO_CHECK(throws_err(ar::Error::MissingNoiseProfile, [&] { a.process_inplace(buf); }));
        ISO_CHECK(throws_err(ar::Error::MissingNoiseProfile, [&] {
            std::vector<double> o(buf.size());
            a.process(buf.data(), o.data(), buf.size());
        }));
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] {
            a.capture_noise_profile(std::vector<double>(512u, 0.01));
        }));
        a.reset_temporal_state();
        // Moved-to object is fully functional.
        std::vector<double> out = b.process(buf);
        ISO_CHECK(out.size() == buf.size());
        // Self-move-assignment keeps the object valid.
        ar::SpectralDenoiser& alias = b;
        b = std::move(alias);
        ISO_CHECK(b.has_noise_profile());
        ISO_CHECK(b.process(buf).size() == buf.size());
        // Move-assign into a moved-from object revives it.
        a = std::move(b);
        ISO_CHECK(a.has_noise_profile() && !b.has_noise_profile());  // NOLINT(bugprone-use-after-move)
        ISO_CHECK(a.process(buf).size() == buf.size());
        // A chain must refuse a moved-from denoiser.
        ar::RestorationChain chain(sr, 1u);
        ISO_CHECK(throws_err(ar::Error::MissingNoiseProfile, [&] { chain.add_spectral_denoiser(b); }));
    }

    {
        ar::DeHummer a(sr, 2u);
        ar::DeHummer b(std::move(a));
        ISO_CHECK(a.channels() == 0u && a.stage_count() == 0u);  // NOLINT(bugprone-use-after-move)
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { (void)a.process(0u, buf); }));
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { a.process_inplace(0u, buf); }));
        a.reset();
        ISO_CHECK(b.process(1u, buf).size() == buf.size());
        ar::DeHummer& alias = b;
        b = std::move(alias);
        ISO_CHECK(b.channels() == 2u && b.stage_count() == 5u);
        a = std::move(b);
        ISO_CHECK(a.channels() == 2u && b.channels() == 0u);  // NOLINT(bugprone-use-after-move)
    }
    {
        ar::DeEsser a(sr, 2u);
        ar::DeEsser b(std::move(a));
        ISO_CHECK(a.channels() == 0u);  // NOLINT(bugprone-use-after-move)
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { (void)a.process(0u, buf); }));
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { a.process_inplace(1u, buf); }));
        a.reset();
        ISO_CHECK(b.process(1u, buf).size() == buf.size());
        ar::DeEsser& alias = b;
        b = std::move(alias);
        ISO_CHECK(b.channels() == 2u);
        a = std::move(b);
        ISO_CHECK(a.process(0u, buf).size() == buf.size() && b.channels() == 0u);  // NOLINT(bugprone-use-after-move)
    }
    {
        ar::DcRemover a(2u);
        ar::DcRemover b(std::move(a));
        ISO_CHECK(a.channels() == 0u);  // NOLINT(bugprone-use-after-move)
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { (void)a.process(0u, buf); }));
        a.reset();
        ISO_CHECK(b.process(1u, buf).size() == buf.size());
        ar::DcRemover& alias = b;
        b = std::move(alias);
        ISO_CHECK(b.channels() == 2u);
        a = std::move(b);
        ISO_CHECK(a.process(1u, buf).size() == buf.size() && b.channels() == 0u);  // NOLINT(bugprone-use-after-move)
    }
    {
        ar::PhaseRepairConfig pcfg;
        pcfg.per_channel[0].delay_samples = 2.5;
        ar::PhaseRepair a(sr, 2u, pcfg);
        ar::PhaseRepair b(std::move(a));
        ISO_CHECK(a.channels() == 0u);  // NOLINT(bugprone-use-after-move)
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { (void)a.process(0u, buf); }));
        ISO_CHECK(a.max_pole_radius() == 0.0);
        a.reset();
        ISO_CHECK(b.process(0u, buf).size() == buf.size());
        ar::PhaseRepair& alias = b;
        b = std::move(alias);
        ISO_CHECK(b.channels() == 2u);
        a = std::move(b);
        ISO_CHECK(a.process(1u, buf).size() == buf.size() && b.channels() == 0u);  // NOLINT(bugprone-use-after-move)
    }
    {
        ar::RestorationChain a(sr, 2u);
        a.add_dc_remover();
        a.add_de_hummer();
        ar::RestorationChain b(std::move(a));
        ISO_CHECK(a.channels() == 0u && a.stage_count() == 0u);  // NOLINT(bugprone-use-after-move)
        std::vector<std::vector<double>> blk(2u, buf);
        std::vector<std::vector<double>> none;
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { a.process_block(blk); }));
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { a.process_block(none); }));
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { a.add_dc_remover(); }));
        a.reset();
        b.process_block(blk);
        ar::RestorationChain& alias = b;
        b = std::move(alias);
        ISO_CHECK(b.channels() == 2u && b.stage_count() == 2u);
        a = std::move(b);
        ISO_CHECK(a.stage_count() == 2u && b.channels() == 0u);  // NOLINT(bugprone-use-after-move)
        a.process_block(blk);
    }
}

void test_audit_f7_validators() {
    const double nan = make_nan();
    const double inf = make_pos_inf();
    ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { (void)ar::validate_finite_range("v", 5.0, nan, nan); }));
    ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { (void)ar::validate_finite_range("v", 5.0, 0.0, inf); }));
    ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { (void)ar::validate_finite_range("v", 5.0, -inf, 10.0); }));
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [&] { (void)ar::validate_finite_range("v", 5.0, 10.0, 0.0); }));
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [&] { (void)ar::validate_finite_range("v", 11.0, 0.0, 10.0); }));
    ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { (void)ar::validate_finite_range("v", nan, 0.0, 10.0); }));
    ISO_CHECK(ar::validate_finite_range("v", 5.0, 0.0, 10.0) == 5.0);
    ISO_CHECK(is_pos_zero_bits(ar::validate_finite_range("v", 1.0e-31, 0.0, 10.0)));
    // Raw bounds are checked BEFORE FTZ.
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [&] { (void)ar::validate_finite_range("v", -1.0e-31, 0.0, 10.0); }));

    ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { (void)ar::validate_positive_nonzero("v", 0.5, nan, 1.0); }));
    ISO_CHECK(throws_err(ar::Error::NonFiniteInput, [&] { (void)ar::validate_positive_nonzero("v", 0.5, 0.0, inf); }));
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [&] { (void)ar::validate_positive_nonzero("v", -0.5, -1.0, 1.0); }));
    ISO_CHECK(throws_err(ar::Error::ZeroDivision, [&] { (void)ar::validate_positive_nonzero("v", 0.0, -1.0, 1.0); }));
    ISO_CHECK(throws_err(ar::Error::ZeroDivision, [&] { (void)ar::validate_positive_nonzero("v", make_neg_zero(), -1.0, 1.0); }));
    ISO_CHECK(throws_err(ar::Error::ZeroDivision, [&] { (void)ar::validate_positive_nonzero("v", 1.0e-31, 0.0, 1.0); }));
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [&] { (void)ar::validate_positive_nonzero("v", 0.5, 1.0, 0.0); }));
    ISO_CHECK(throws_err(ar::Error::OutOfRange, [&] { (void)ar::validate_positive_nonzero("v", 2.0, 0.0, 1.0); }));
    ISO_CHECK(ar::validate_positive_nonzero("v", 0.5, 0.0, 1.0) == 0.5);
}

void test_audit_f8_budget_and_preallocation() {
    {
        ar::WorkBudget b(10u);
        ISO_CHECK(throws_err(ar::Error::LimitExceeded, [&] { b.charge(11u); }));
        ISO_CHECK(b.remaining() == 0u);  // exhaustion latches
        ISO_CHECK(throws_err(ar::Error::LimitExceeded, [&] { b.charge(1u); }));
        b.charge(0u);
        ISO_CHECK(ar::warrant::charge_work_budget(100u, 25u) == 75u);  // pure warrant op unchanged
        ar::WorkBudget capped(UINT64_MAX);
        ISO_CHECK(capped.limit() == ar::MAX_WORK_BUDGET && capped.remaining() == ar::MAX_WORK_BUDGET);
    }
    {
        ar::WorkBudget r(8u);
        ISO_CHECK(throws_err(ar::Error::LimitExceeded, [&] { r.require(9u); }));
        ISO_CHECK(r.remaining() == 0u);
    }
    {
        // Over-budget deterministic work is rejected up front; caller buffers stay untouched.
        ar::RestorationChain chain(48000.0, 16u);
        chain.add_dc_remover();
        const std::size_t frames = 4096u;
        std::vector<std::vector<double>> store(16u, std::vector<double>(frames, 0.25));
        std::vector<double*> ptrs;
        for (auto& v : store) ptrs.push_back(v.data());
        ISO_CHECK(throws_err(ar::Error::LimitExceeded, [&] { chain.process_block(ptrs.data(), 16u, frames, 0u); }));
        ISO_CHECK(throws_err(ar::Error::LimitExceeded, [&] { chain.process_block(ptrs.data(), 16u, frames, 1000u); }));
        for (const auto& v : store) ISO_CHECK(v == std::vector<double>(frames, 0.25));
    }
    {
        // Missing profile / bad channel are reported before any staging work.
        ar::SpectralDenoiser den(ar::SpectralDenoiserConfig{48000.0, 256u, 64u, 12.0, 1.0, 3u, 0.7});
        std::vector<double> in(1024u, 0.1), out(1024u, 0.0);
        ISO_CHECK(throws_err(ar::Error::MissingNoiseProfile, [&] { den.process(in.data(), out.data(), in.size()); }));
        std::vector<double> big_in(ar::MAX_INPUT_FRAMES + 1u, 0.0);
        ISO_CHECK(throws_err(ar::Error::MissingNoiseProfile, [&] { den.process_inplace(big_in); }));
        ISO_CHECK(throws_err(ar::Error::MissingNoiseProfile, [&] {
            den.process(big_in.data(), big_in.data() + 1, big_in.size());
        }));
        ar::DcRemover dc(1u);
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { dc.process(3u, in.data(), out.data(), in.size()); }));
        ISO_CHECK(throws_err(ar::Error::ShapeMismatch, [&] { (void)dc.process(3u, in); }));
        ar::WorkBudget tight(100u);
        ISO_CHECK(throws_err(ar::Error::LimitExceeded, [&] { dc.process_channel_with_budget(0u, in.data(), in.size(), tight); }));
        ISO_CHECK(tight.remaining() == 0u);
        ar::SpectralDenoiser den2(ar::SpectralDenoiserConfig{48000.0, 256u, 64u, 12.0, 1.0, 3u, 0.7});
        den2.capture_noise_profile(in.data(), 1u);  // frames == 1: tiny sampled allocation
        ISO_CHECK(den2.has_noise_profile());
        ar::WorkBudget tight2(5000u);
        ISO_CHECK(throws_err(ar::Error::LimitExceeded, [&] { den2.process_with_budget(in.data(), in.size(), tight2); }));
        // Correlation work above MAX_WORK_BUDGET is refused before scanning.
        const std::vector<double> big_a(ar::MAX_INPUT_FRAMES, 0.5);
        ISO_CHECK(throws_err(ar::Error::LimitExceeded, [&] {
            (void)ar::estimate_channel_phase_alignment(big_a.data(), big_a.data(), big_a.size(), ar::MAX_PHASE_LAG);
        }));
    }
}

void test_audit_f9_exp_accuracy() {
    // e^-38 = 3.1391327920480296e-17 (was flushed to 0.0 via 1 + expm1).
    const double e38 = ar::detail::d_exp(-38.0);
    ISO_CHECK(e38 > 0.0);
    ISO_CHECK(t_abs(e38 - 3.1391327920480296e-17) < 1.0e-27);
    ISO_CHECK(t_abs(ar::detail::d_exp(-100.0) - 3.720075976020836e-44) < 1.0e-54);
    ISO_CHECK(t_abs(ar::detail::d_exp(-1.0) - 0.36787944117144233) < 1.0e-15);
    ISO_CHECK(t_abs(ar::detail::d_exp(1.0) - 2.718281828459045) < 1.0e-14);
    ISO_CHECK(ar::detail::d_exp(0.0) == 1.0);
    ISO_CHECK(ar::detail::d_exp(-800.0) == 0.0);
    // -60 dB threshold conversion keeps ~1 ULP-level accuracy.
    const double p = ar::detail::d_pow10(-6.0);
    ISO_CHECK(t_abs(p - 1.0e-6) < 1.0e-6 * 1.0e-13);
}

void test_audit_f10_hygiene() {
    // NaN / Inf constructors are real non-finite values.
    const double nan = make_nan();
    ISO_CHECK(nan != nan);
    ISO_CHECK(make_pos_inf() > DBL_MAX && make_neg_inf() < -DBL_MAX);

    // (nullptr, 0) empty slices are accepted consistently.
    {
        ar::DcRemover dc(1u);
        ar::DeHummer hum(48000.0, 1u);
        ar::DeClicker click;
        ar::DeClipper clip;
        ar::DeEsser deess(48000.0, 1u);
        ar::PhaseRepair pr(48000.0, 1u);
        ar::SpectralDenoiser den;
        den.capture_noise_profile(std::vector<double>(4096u, 0.01));
        dc.process(0u, static_cast<const double*>(nullptr), static_cast<double*>(nullptr), 0u);
        dc.process_inplace(0u, static_cast<double*>(nullptr), 0u);
        hum.process(0u, static_cast<const double*>(nullptr), static_cast<double*>(nullptr), 0u);
        hum.process_inplace(0u, static_cast<double*>(nullptr), 0u);
        click.process(static_cast<const double*>(nullptr), static_cast<double*>(nullptr), 0u);
        click.process_inplace(static_cast<double*>(nullptr), 0u);
        clip.process(static_cast<const double*>(nullptr), static_cast<double*>(nullptr), 0u);
        clip.process_inplace(static_cast<double*>(nullptr), 0u);
        deess.process(0u, static_cast<const double*>(nullptr), static_cast<double*>(nullptr), 0u);
        deess.process_inplace(0u, static_cast<double*>(nullptr), 0u);
        pr.process(0u, static_cast<const double*>(nullptr), static_cast<double*>(nullptr), 0u);
        pr.process_inplace(0u, static_cast<double*>(nullptr), 0u);
        den.process(static_cast<const double*>(nullptr), static_cast<double*>(nullptr), 0u);
        den.process_inplace(static_cast<double*>(nullptr), 0u);
        ISO_CHECK(ar::remove_dc_mean_inplace(static_cast<double*>(nullptr), 0u) == 0.0);
        ISO_CHECK(ar::remove_dc_mean(static_cast<const double*>(nullptr), static_cast<double*>(nullptr), 0u) == 0.0);
        ar::RestorationChain chain(48000.0, 2u);
        chain.add_dc_remover();
        double* nulls[2] = {nullptr, nullptr};
        chain.process_block(nulls, 2u, 0u);
        // Non-empty slices still require real pointers.
        ISO_CHECK(throws_err(ar::Error::NullPointer, [&] {
            (void)ar::remove_dc_mean_inplace(static_cast<double*>(nullptr), 4u);
        }));
        ISO_CHECK(throws_err(ar::Error::NullPointer, [&] { chain.process_block(nulls, 2u, 4u); }));
    }
    // Zero-dimension is reported before null pointers.
    {
        ar::SpectralDenoiser den;
        ISO_CHECK(throws_err(ar::Error::ZeroDimension, [&] { den.capture_noise_profile(nullptr, 0u); }));
        ISO_CHECK(throws_err(ar::Error::NullPointer, [&] { den.capture_noise_profile(nullptr, 8u); }));
        ISO_CHECK(throws_err(ar::Error::ZeroDimension, [&] {
            (void)ar::estimate_channel_phase_alignment(nullptr, nullptr, 0u, 4u);
        }));
        ISO_CHECK(throws_err(ar::Error::NullPointer, [&] {
            (void)ar::estimate_channel_phase_alignment(nullptr, nullptr, 8u, 4u);
        }));
    }
    // De-Crackle never reports more repaired samples than frames (no Pass-1/Pass-2 double count).
    {
        SplitMix64 rng(UINT64_C(0xC0FFEE0042));
        for (int trial = 0; trial < 20; ++trial) {
            const std::size_t n = 64u + static_cast<std::size_t>(rng.bounded(1500u));
            std::vector<double> sig(n);
            for (std::size_t i = 0u; i < n; ++i) {
                sig[i] = 0.3 * t_sin(0.05 * static_cast<double>(i)) + 0.001 * rng.bipolar();
            }
            for (std::size_t i = 3u; i + 3u < n; i += 5u + static_cast<std::size_t>(rng.bounded(7u))) {
                sig[i] += (rng.bounded(2u) == 0u ? 0.8 : -0.8);
                if (rng.bounded(2u) == 0u) sig[i + 1u] -= 0.6;
            }
            ar::DeClicker dc(ar::DeClickerConfig::decrackle_default());
            std::vector<double> out = dc.process(sig);
            ISO_CHECK(out.size() == n);
            ISO_CHECK(dc.last_repaired_samples() <= n);
            assert_hygienic(out);
        }
    }
}

void test_audit_f8_r2_no_prevalidation_vector_clone() {
    struct AllocScope {
        AllocScope() noexcept {
            g_alloc_count = 0u;
            g_alloc_bytes = 0u;
            g_track_allocs = true;
        }
        ~AllocScope() noexcept {
            g_track_allocs = false;
        }
    };

    const std::vector<double> big(ar::MAX_INPUT_FRAMES + 100u, 0.25);
    const std::vector<double> normal(1024u, 0.1);
    const std::vector<double> nan_vec{0.1, make_nan(), 0.2};
    const std::vector<std::vector<double>> wrong_ch(4u, std::vector<double>(256u, 0.25));
    const std::vector<std::vector<double>> jagged_ch{
        std::vector<double>(256u, 0.25),
        std::vector<double>(128u, 0.25),
    };
    const std::vector<std::vector<double>> big_ch(1u, std::vector<double>(ar::MAX_INPUT_FRAMES + 1u, 0.25));
    const std::vector<std::vector<double>> nan_uniform_ch{
        std::vector<double>(3u, 0.25),
        nan_vec,
    };

    ar::SpectralDenoiser den_no_prof;
    ar::SpectralDenoiser den_with_prof(ar::SpectralDenoiserConfig{48000.0, 256u, 64u, 12.0, 1.0, 3u, 0.7});
    den_with_prof.capture_noise_profile(std::vector<double>(512u, 0.01));
    ar::SpectralDenoiser den_moved_from(den_with_prof);
    ar::SpectralDenoiser den_moved_to(std::move(den_moved_from));
    ISO_CHECK(den_moved_to.has_noise_profile());

    ar::DeClicker click;
    ar::DeClipper clip;
    ar::DeHummer hum(48000.0, 1u);
    ar::DeEsser deess(48000.0, 1u);
    ar::DcRemover dc(1u);
    ar::PhaseRepair pr(48000.0, 1u);

    ar::RestorationChain chain1(48000.0, 1u);
    chain1.add_dc_remover();
    ar::RestorationChain chain2(48000.0, 2u);
    chain2.add_dc_remover();
    ar::RestorationChain chain_moved_from(48000.0, 1u);
    ar::RestorationChain chain_moved_to(std::move(chain_moved_from));
    ISO_CHECK(chain_moved_to.channels() == 1u);

    auto check_zero_alloc = [&](ar::Error expected, auto&& fn) {
        bool threw = false;
        std::size_t count = 0u;
        std::size_t bytes = 0u;
        {
            AllocScope scope;
            threw = throws_err(expected, fn);
            count = g_alloc_count;
            bytes = g_alloc_bytes;
        }
        ISO_CHECK(threw);
        ISO_CHECK_EQ_UINT(count, 0u);
        ISO_CHECK_EQ_UINT(bytes, 0u);
    };

    // Sanity check: a valid std::vector::process call actually triggers the allocation tracker.
    {
        std::size_t count = 0u;
        std::size_t bytes = 0u;
        {
            AllocScope scope;
            std::vector<double> ok = dc.process(0u, normal);
            ISO_CHECK(ok.size() == normal.size());
            count = g_alloc_count;
            bytes = g_alloc_bytes;
        }
        ISO_CHECK(count > 0u);
        ISO_CHECK(bytes >= normal.size() * sizeof(double));
    }

    // 1. SpectralDenoiser
    check_zero_alloc(ar::Error::MissingNoiseProfile, [&] { (void)den_no_prof.process(normal); });
    check_zero_alloc(ar::Error::MissingNoiseProfile, [&] { (void)den_no_prof.process(big); });
    check_zero_alloc(ar::Error::MissingNoiseProfile, [&] { (void)den_moved_from.process(normal); });  // NOLINT(bugprone-use-after-move)
    check_zero_alloc(ar::Error::LimitExceeded, [&] { (void)den_with_prof.process(big); });
    check_zero_alloc(ar::Error::NonFiniteInput, [&] { (void)den_with_prof.process(nan_vec); });

    // 2. DeClicker
    check_zero_alloc(ar::Error::LimitExceeded, [&] { (void)click.process(big); });
    check_zero_alloc(ar::Error::NonFiniteInput, [&] { (void)click.process(nan_vec); });

    // 3. DeClipper
    check_zero_alloc(ar::Error::LimitExceeded, [&] { (void)clip.process(big); });
    check_zero_alloc(ar::Error::NonFiniteInput, [&] { (void)clip.process(nan_vec); });

    // 4. DeHummer
    check_zero_alloc(ar::Error::LimitExceeded, [&] { (void)hum.process(0u, big); });
    check_zero_alloc(ar::Error::ShapeMismatch, [&] { (void)hum.process(1u, normal); });
    check_zero_alloc(ar::Error::NonFiniteInput, [&] { (void)hum.process(0u, nan_vec); });

    // 5. DeEsser
    check_zero_alloc(ar::Error::LimitExceeded, [&] { (void)deess.process(0u, big); });
    check_zero_alloc(ar::Error::ShapeMismatch, [&] { (void)deess.process(1u, normal); });
    check_zero_alloc(ar::Error::NonFiniteInput, [&] { (void)deess.process(0u, nan_vec); });

    // 6. DcRemover
    check_zero_alloc(ar::Error::LimitExceeded, [&] { (void)dc.process(0u, big); });
    check_zero_alloc(ar::Error::ShapeMismatch, [&] { (void)dc.process(1u, normal); });
    check_zero_alloc(ar::Error::NonFiniteInput, [&] { (void)dc.process(0u, nan_vec); });

    // 7. remove_dc_mean
    check_zero_alloc(ar::Error::LimitExceeded, [&] { (void)ar::remove_dc_mean(big); });
    check_zero_alloc(ar::Error::NonFiniteInput, [&] { (void)ar::remove_dc_mean(nan_vec); });

    // 8. PhaseRepair
    check_zero_alloc(ar::Error::LimitExceeded, [&] { (void)pr.process(0u, big); });
    check_zero_alloc(ar::Error::ShapeMismatch, [&] { (void)pr.process(1u, normal); });
    check_zero_alloc(ar::Error::NonFiniteInput, [&] { (void)pr.process(0u, nan_vec); });

    // 9. RestorationChain
    check_zero_alloc(ar::Error::ShapeMismatch, [&] { (void)chain1.process(wrong_ch); });
    check_zero_alloc(ar::Error::ShapeMismatch, [&] { (void)chain2.process(jagged_ch); });
    check_zero_alloc(ar::Error::LimitExceeded, [&] { (void)chain1.process(big_ch); });
    check_zero_alloc(ar::Error::ShapeMismatch, [&] { (void)chain_moved_from.process(wrong_ch); });  // NOLINT(bugprone-use-after-move)
    check_zero_alloc(ar::Error::NonFiniteInput, [&] { (void)chain2.process(nan_uniform_ch); });

    // Exercise secure-zero destructors and move-assign on populated buffers.
    {
        ar::SpectralDenoiser d1(den_with_prof);
        ar::SpectralDenoiser d2(den_with_prof);
        d1 = std::move(d2);
        ISO_CHECK(d1.has_noise_profile() && !d2.has_noise_profile());  // NOLINT(bugprone-use-after-move)

        ar::PhaseRepairConfig pcfg;
        pcfg.per_channel[0].delay_samples = 8.5;
        ar::PhaseRepair p1(48000.0, 1u, pcfg);
        ar::PhaseRepair p2(48000.0, 1u, pcfg);
        (void)p1.process(0u, normal);
        (void)p2.process(0u, normal);
        p1 = std::move(p2);
        ISO_CHECK(p1.channels() == 1u && p2.channels() == 0u);  // NOLINT(bugprone-use-after-move)
    }
}

} // namespace

int main() {
    test_warrant_ops();
    test_core_unit_suite();
    test_hostile_and_exact_heap_boundaries();
    test_max_frames_and_pbt();
    test_audit_f3_moved_from_safety();
    test_audit_f7_validators();
    test_audit_f8_budget_and_preallocation();
    test_audit_f8_r2_no_prevalidation_vector_clone();
    test_audit_f9_exp_accuracy();
    test_audit_f10_hygiene();
    return ISO_TEST_RESULT();
}

#include "loopback_ring.h"

#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <thread>
#include <vector>

using audio::LoopbackRing;

namespace {

int failures = 0;

#define CHECK(cond)                                                        \
    do {                                                                   \
        if (!(cond)) {                                                     \
            std::printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);    \
            ++failures;                                                    \
        }                                                                  \
    } while (0)

constexpr uint32_t kCap = 1024;
constexpr uint32_t kCh = 2;

// Value encodes the absolute sample time so any misplaced frame is visible.
float val(int64_t t, uint32_t c) { return float(t % 100000) + 0.25f * float(c) + 1.0f; }

std::vector<float> block(int64_t start, uint32_t frames) {
    std::vector<float> v(size_t(frames) * kCh);
    for (uint32_t i = 0; i < frames; ++i)
        for (uint32_t c = 0; c < kCh; ++c) v[size_t(i) * kCh + c] = val(start + i, c);
    return v;
}

bool isSilent(const std::vector<float>& v, size_t fromFrame, size_t toFrame) {
    for (size_t i = fromFrame * kCh; i < toFrame * kCh; ++i)
        if (v[i] != 0.0f) return false;
    return true;
}

bool matches(const std::vector<float>& v, int64_t start, size_t fromFrame, size_t toFrame) {
    for (size_t i = fromFrame; i < toFrame; ++i)
        for (uint32_t c = 0; c < kCh; ++c)
            if (v[i * kCh + c] != val(start + int64_t(i), c)) return false;
    return true;
}

std::vector<float> readBlock(const LoopbackRing& r, int64_t start, uint32_t frames) {
    std::vector<float> out(size_t(frames) * kCh, -7.0f);
    r.read(start, out.data(), frames);
    return out;
}

void testEmptyReadsSilence() {
    LoopbackRing r(kCap, kCh);
    CHECK(isSilent(readBlock(r, 0, 256), 0, 256));
    CHECK(isSilent(readBlock(r, 123456, 256), 0, 256));
}

void testRoundTrip() {
    LoopbackRing r(kCap, kCh);
    auto in = block(5000, 256);
    r.write(5000, in.data(), 256);
    CHECK(matches(readBlock(r, 5000, 256), 5000, 0, 256));
}

void testPartialOverlap() {
    LoopbackRing r(kCap, kCh);
    auto in = block(1000, 200);
    r.write(1000, in.data(), 200);
    auto out = readBlock(r, 900, 200);
    CHECK(isSilent(out, 0, 100));
    CHECK(matches(out, 900, 100, 200));
    out = readBlock(r, 1100, 200);
    CHECK(matches(out, 1100, 0, 100));
    CHECK(isSilent(out, 100, 200));
}

void testReaderAheadOfWriter() {
    LoopbackRing r(kCap, kCh);
    auto in = block(0, 256);
    r.write(0, in.data(), 256);
    CHECK(isSilent(readBlock(r, 256, 256), 0, 256));
    CHECK(isSilent(readBlock(r, 100000, 256), 0, 256));
}

void testWraparound() {
    LoopbackRing r(kCap, kCh);
    int64_t t = 0;
    for (int i = 0; i < 40; ++i) {
        auto in = block(t, 300);
        r.write(t, in.data(), 300);
        CHECK(matches(readBlock(r, t, 300), t, 0, 300));
        t += 300;
    }
    // Most recent capacity window is still readable, older is silent.
    auto out = readBlock(r, t - kCap, kCap);
    CHECK(matches(out, t - kCap, 0, kCap));
    out = readBlock(r, t - kCap - 200, 200);
    CHECK(isSilent(out, 0, 200));
}

void testOversizedWrite() {
    LoopbackRing r(kCap, kCh);
    auto in = block(0, 3 * kCap);
    r.write(0, in.data(), 3 * kCap);
    auto out = readBlock(r, 2 * kCap, kCap);
    CHECK(matches(out, 2 * kCap, 0, kCap));
    CHECK(isSilent(readBlock(r, 0, kCap), 0, kCap));
}

void testWriterStoppedThenResumed() {
    LoopbackRing r(kCap, kCh);
    int64_t t = 0;
    for (int i = 0; i < 4; ++i) {
        auto in = block(t, 128);
        r.write(t, in.data(), 128);
        t += 128;
    }
    // Writer stops. The reader clock keeps advancing and must only see silence,
    // including at positions that map to slots still holding old audio.
    for (int64_t rt = t; rt < t + 5 * kCap; rt += 128) {
        CHECK(isSilent(readBlock(r, rt, 128), 0, 128));
    }
    // Writer resumes much later: only the new range is valid, the gap and the
    // pre-stop audio stay silent.
    int64_t resume = t + 3000;
    auto in = block(resume, 128);
    r.write(resume, in.data(), 128);
    CHECK(matches(readBlock(r, resume, 128), resume, 0, 128));
    CHECK(isSilent(readBlock(r, t, 128), 0, 128));
    CHECK(isSilent(readBlock(r, resume - 128, 128), 0, 128));
    CHECK(isSilent(readBlock(r, 0, 128), 0, 128));
}

void testWriterJumpsBack() {
    LoopbackRing r(kCap, kCh);
    auto a = block(5000, 256);
    r.write(5000, a.data(), 256);
    auto b = block(100, 256);
    r.write(100, b.data(), 256);
    CHECK(matches(readBlock(r, 100, 256), 100, 0, 256));
    CHECK(isSilent(readBlock(r, 5000, 256), 0, 256));
}

// A writer producing contiguous blocks and a reader chasing it. Every frame
// the reader gets must either be silence or the exact value for its sample
// time, never a torn or stale one.
void testConcurrentStress() {
    LoopbackRing r(kCap, kCh);
    constexpr uint32_t kBlock = 64;
    constexpr int64_t kTotal = 4'000'000;
    std::atomic<int64_t> written{0};
    std::atomic<bool> done{false};

    std::thread writer([&] {
        for (int64_t t = 0; t < kTotal; t += kBlock) {
            auto in = block(t, kBlock);
            r.write(t, in.data(), kBlock);
            written.store(t + kBlock, std::memory_order_release);
        }
        done.store(true, std::memory_order_release);
    });

    int64_t bad = 0;
    int64_t nonSilent = 0;
    std::vector<float> out(size_t(kBlock) * kCh);
    int64_t rt = 0;
    while (!done.load(std::memory_order_acquire)) {
        // Stay close behind the writer so reads race with overwrites.
        const int64_t w = written.load(std::memory_order_acquire);
        rt = w > int64_t(kCap) ? w - kCap + 8 : 0;
        r.read(rt, out.data(), kBlock);
        for (uint32_t i = 0; i < kBlock; ++i) {
            const float l = out[size_t(i) * kCh];
            const float rr = out[size_t(i) * kCh + 1];
            if (l == 0.0f && rr == 0.0f) continue;
            ++nonSilent;
            if (l != val(rt + i, 0) || rr != val(rt + i, 1)) ++bad;
        }
    }
    writer.join();
    CHECK(bad == 0);
    std::printf("stress: %lld non-silent frames checked, %lld bad\n",
                static_cast<long long>(nonSilent), static_cast<long long>(bad));
    CHECK(nonSilent > 0);
}

} // namespace

int main() {
    testEmptyReadsSilence();
    testRoundTrip();
    testPartialOverlap();
    testReaderAheadOfWriter();
    testWraparound();
    testOversizedWrite();
    testWriterStoppedThenResumed();
    testWriterJumpsBack();
    testConcurrentStress();
    if (failures) {
        std::printf("%d check(s) failed\n", failures);
        return 1;
    }
    std::printf("all ring tests passed\n");
    return 0;
}

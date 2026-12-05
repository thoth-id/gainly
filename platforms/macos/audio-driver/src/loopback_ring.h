#pragma once

#include "ring_view.h"

#include <cstdint>
#include <vector>

namespace audio {

// The ring behind a loopback device pair: RingView over storage allocated in the
// constructor, so nothing is allocated on the IO threads.
class LoopbackRing {
public:
    LoopbackRing(uint32_t capacityFrames, uint32_t channels)
        : capacity_(roundUpPow2(capacityFrames)),
          samples_(static_cast<size_t>(capacity_) * channels),
          view_(&control_, samples_.data(), capacity_, channels) {
        for (auto& s : samples_) {
            s.store(0.0f, std::memory_order_relaxed);
        }
    }

    uint32_t capacity() const { return view_.capacity(); }
    uint32_t channels() const { return view_.channels(); }

    // Writer thread only.
    void write(int64_t start, const float* in, uint32_t frames) { view_.write(start, in, frames); }

    // Any thread.
    void read(int64_t start, float* out, uint32_t frames) const { view_.read(start, out, frames); }

    static uint32_t roundUpPow2(uint32_t v) {
        uint32_t p = 1;
        while (p < v) {
            p <<= 1;
        }
        return p;
    }

private:
    const uint32_t capacity_;
    RingControl control_;
    std::vector<std::atomic<float>> samples_;
    RingView view_;
};

} // namespace audio

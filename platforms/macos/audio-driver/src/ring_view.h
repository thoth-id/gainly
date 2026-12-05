#pragma once

#include <algorithm>
#include <atomic>
#include <cstdint>

namespace audio {

// Cursor state of one ring. Lives next to the samples, in process memory or in the shared
// memory object (shm_layout.h), so it is laid out for both: 64 bytes, zero is a valid start.
struct alignas(64) RingControl {
    std::atomic<uint32_t> gen{0};
    uint32_t reserved{0};
    std::atomic<int64_t> validStart{0};
    std::atomic<int64_t> writeEnd{0};
    std::atomic<int64_t> claimEnd{0};
};

static_assert(sizeof(RingControl) == 64, "RingControl is part of the shared memory layout");
static_assert(std::atomic<float>::is_always_lock_free && std::atomic<int64_t>::is_always_lock_free
                  && std::atomic<uint32_t>::is_always_lock_free,
    "the shared memory layout needs lock-free atomics");
static_assert(sizeof(std::atomic<float>) == sizeof(float), "samples are plain 32-bit floats in memory");

// Single-writer, multi-reader ring indexed by absolute sample time, over storage it does not own.
//
// Valid data is the window [validStart, writeEnd) clipped to the last
// `capacity` frames. Anything outside it reads as silence, so a stopped or
// late writer never causes old audio to replay: the reader's sample time keeps
// moving with the device clock while writeEnd stands still.
//
// Real-time safe: read and write use atomics only and never block, allocate or
// loop on another thread.
//
// Samples are relaxed atomics so a reader overlapping an overwrite is defined
// behavior; the claimEnd check afterwards discards the frames it may have torn.
// `capacity` must be a power of two.
class RingView {
public:
    RingView(RingControl* control, std::atomic<float>* samples, uint32_t capacityFrames, uint32_t channels)
        : control_(control), samples_(samples), capacity_(capacityFrames), channels_(channels) {}

    uint32_t capacity() const { return capacity_; }
    uint32_t channels() const { return channels_; }

    // Writer thread only. `in` is interleaved, `frames` frames starting at
    // absolute sample time `start`.
    void write(int64_t start, const float* in, uint32_t frames) {
        if (frames == 0) {
            return;
        }
        if (frames > capacity_) {
            const uint32_t skip = frames - capacity_;
            in += static_cast<size_t>(skip) * channels_;
            start += skip;
            frames = capacity_;
        }
        const int64_t end = start + frames;
        const int64_t curEnd = control_->writeEnd.load(std::memory_order_relaxed);
        const bool contiguous = (start == curEnd);

        if (!contiguous) {
            // New session or a gap: readers see silence until the copy is done,
            // then only the new range is valid.
            control_->gen.store(control_->gen.load(std::memory_order_relaxed) + 1, std::memory_order_release);
            std::atomic_thread_fence(std::memory_order_seq_cst);
            control_->validStart.store(start, std::memory_order_relaxed);
            control_->writeEnd.store(start, std::memory_order_relaxed);
        }

        control_->claimEnd.store(end, std::memory_order_relaxed);
        std::atomic_thread_fence(std::memory_order_seq_cst);

        const size_t mask = capacity_ - 1;
        for (uint32_t i = 0; i < frames; ++i) {
            const size_t slot = (static_cast<size_t>(start + i) & mask) * channels_;
            for (uint32_t c = 0; c < channels_; ++c) {
                samples_[slot + c].store(in[static_cast<size_t>(i) * channels_ + c],
                                         std::memory_order_relaxed);
            }
        }

        control_->writeEnd.store(end, std::memory_order_release);

        if (!contiguous) {
            control_->gen.store(control_->gen.load(std::memory_order_relaxed) + 1, std::memory_order_release);
        }
    }

    // Any thread. Fills `out` with `frames` interleaved frames starting at
    // absolute sample time `start`; frames that are not valid become silence.
    void read(int64_t start, float* out, uint32_t frames) const {
        const size_t total = static_cast<size_t>(frames) * channels_;

        const uint32_t g1 = control_->gen.load(std::memory_order_acquire);
        if (g1 & 1u) {
            std::fill(out, out + total, 0.0f);
            return;
        }
        const int64_t end = control_->writeEnd.load(std::memory_order_acquire);
        const int64_t validStart = control_->validStart.load(std::memory_order_relaxed);
        const int64_t lo0 = std::max<int64_t>({validStart, end - static_cast<int64_t>(capacity_), start});
        const int64_t hi = std::min<int64_t>(end, start + frames);

        if (lo0 >= hi) {
            std::fill(out, out + total, 0.0f);
            return;
        }

        const size_t mask = capacity_ - 1;
        for (int64_t t = lo0; t < hi; ++t) {
            const size_t slot = (static_cast<size_t>(t) & mask) * channels_;
            float* dst = out + static_cast<size_t>(t - start) * channels_;
            for (uint32_t c = 0; c < channels_; ++c) {
                dst[c] = samples_[slot + c].load(std::memory_order_relaxed);
            }
        }

        std::atomic_thread_fence(std::memory_order_seq_cst);
        const int64_t claim = control_->claimEnd.load(std::memory_order_relaxed);
        const uint32_t g2 = control_->gen.load(std::memory_order_acquire);

        // Frames older than claim - capacity may have been overwritten while we
        // copied. A generation change means a restart raced us: drop everything.
        int64_t lo = (g1 == g2) ? std::max<int64_t>(lo0, claim - static_cast<int64_t>(capacity_)) : hi;
        lo = std::min(lo, hi);

        if (lo0 > start) {
            std::fill(out, out + static_cast<size_t>(lo0 - start) * channels_, 0.0f);
        }
        if (lo > lo0) {
            std::fill(out + static_cast<size_t>(lo0 - start) * channels_,
                      out + static_cast<size_t>(lo - start) * channels_, 0.0f);
        }
        if (hi < start + static_cast<int64_t>(frames)) {
            std::fill(out + static_cast<size_t>(hi - start) * channels_, out + total, 0.0f);
        }
    }

private:
    RingControl* const control_;
    std::atomic<float>* const samples_;
    const uint32_t capacity_;
    const uint32_t channels_;
};

} // namespace audio

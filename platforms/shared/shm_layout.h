#pragma once

#include "ring_view.h"

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <new>

// Layout of the shared memory object the driver publishes for the core (ADR-0029). The core maps
// it read-only and reads the same rings the hidden tap devices carry, so the core never opens an
// input device for them. The Rust reader (crates/audio/src/shm.rs) mirrors every number
// here, and shm_golden.bin is checked by both sides.
//
//   offset 0                      Header (64 bytes)
//   offset 64 + 64 * i            RingControl of ring i
//   offset 64 + 64 * ringCount    samples of ring 0, then ring 1 ...: capacityFrames * channels
//                                 little-endian float32, interleaved, indexed by sample time
namespace audio::shm {

constexpr uint32_t kMagic = 0x4853584d; // "MXSH" in memory
constexpr uint32_t kVersion = 1;
constexpr uint32_t kChannels = 2;
constexpr uint32_t kRingCount = 2;
constexpr uint32_t kRingSystem = 0; // Virtual Output, what apps play
constexpr uint32_t kRingAlerts = 1; // Virtual Alerts, the macOS alert sounds
constexpr uint32_t kCapacityFrames = 16384;
constexpr uint32_t kSampleRate = 48000;
constexpr size_t kHeaderBytes = 64;
constexpr size_t kControlBytes = sizeof(RingControl);

struct Header {
    uint32_t magic;
    uint32_t version;
    uint32_t channels;
    uint32_t ringCount;
    uint32_t capacityFrames;
    uint32_t sampleRate;
    // Zero while the driver builds the object, then a nonzero value that stays for the life of the
    // object. A reader that sees it change or return to zero must drop what it mapped.
    std::atomic<uint32_t> generation;
    uint32_t reserved0;
    uint64_t totalBytes;
    uint8_t reserved1[24];
};

static_assert(sizeof(Header) == kHeaderBytes, "Header is part of the shared memory layout");
static_assert(offsetof(Header, generation) == 24, "layout");
static_assert(offsetof(Header, totalBytes) == 32, "layout");

constexpr size_t controlOffset(uint32_t ring) { return kHeaderBytes + kControlBytes * ring; }

constexpr size_t samplesOffset(uint32_t ring, uint32_t ringCount, uint32_t capacityFrames, uint32_t channels) {
    return kHeaderBytes + kControlBytes * ringCount
        + static_cast<size_t>(ring) * capacityFrames * channels * sizeof(float);
}

constexpr size_t totalBytes(uint32_t ringCount, uint32_t capacityFrames, uint32_t channels) {
    return samplesOffset(ringCount, ringCount, capacityFrames, channels);
}

constexpr size_t kObjectBytes = totalBytes(kRingCount, kCapacityFrames, kChannels);

// Builds an empty object in `base`, which is zero-filled and at least
// totalBytes(kRingCount, capacityFrames, kChannels) long. The generation is published last so a
// reader that sees it nonzero sees a complete header. Tests use a small capacity.
inline void initObject(void* base, uint32_t generation, uint32_t capacityFrames = kCapacityFrames) {
    auto* bytes = static_cast<uint8_t*>(base);
    auto* header = new (bytes) Header{};
    header->magic = kMagic;
    header->version = kVersion;
    header->channels = kChannels;
    header->ringCount = kRingCount;
    header->capacityFrames = capacityFrames;
    header->sampleRate = kSampleRate;
    header->totalBytes = totalBytes(kRingCount, capacityFrames, kChannels);
    for (uint32_t i = 0; i < kRingCount; ++i) {
        new (bytes + controlOffset(i)) RingControl{};
    }
    header->generation.store(generation, std::memory_order_release);
}

inline Header* headerOf(void* base) { return static_cast<Header*>(base); }

inline RingView ringOf(void* base, uint32_t ring, uint32_t capacityFrames = kCapacityFrames) {
    auto* bytes = static_cast<uint8_t*>(base);
    return RingView(reinterpret_cast<RingControl*>(bytes + controlOffset(ring)),
        reinterpret_cast<std::atomic<float>*>(bytes + samplesOffset(ring, kRingCount, capacityFrames, kChannels)),
        capacityFrames, kChannels);
}

} // namespace audio::shm

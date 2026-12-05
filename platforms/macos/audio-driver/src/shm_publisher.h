#pragma once

#include "shm_layout.h"

#include <atomic>
#include <cstdint>
#include <mutex>
#include <string>

namespace audio {

// Publishes the loopback rings into a POSIX shared memory object whose name the core chose
// (ADR-0029). All setup and teardown runs on the HAL's property thread; the only call the IO
// threads make is write(), which uses atomics and plain memory writes.
class ShmPublisher {
public:
    enum class Status { Ok, BadName, Exists, Failed };

    ShmPublisher() = default;
    ~ShmPublisher() { remove(); }
    ShmPublisher(const ShmPublisher&) = delete;
    ShmPublisher& operator=(const ShmPublisher&) = delete;

    // "/mx." and 22 to 27 letters or digits: at most 31 characters, the limit of macOS shm names.
    static bool validName(const std::string& name);

    // The value the core sets: the new name, optionally followed by a space and the name of the
    // object a previous run left behind. False when the new name is not valid; a previous name that is
    // not valid is dropped, since it only serves to clean up.
    static bool parseRequest(const std::string& value, std::string& name, std::string& previous);

    // Creates the object exclusively (0644: the core opens it read-only, nobody else can write),
    // fills in the header and starts publishing into it. The object this replaces is unlinked and
    // unmapped once the IO threads have left it. `previous` is unlinked when it is valid, which
    // cleans up after a crash. Nothing throws out of it. Fails closed: an existing object is never reused.
    Status install(const std::string& name, const std::string& previous);

    void remove();

    bool active() const { return active_.load(std::memory_order_acquire) != nullptr; }

    // IO thread. Real-time safe: no locks, no allocation, no system calls.
    void write(uint32_t ring, int64_t start, const float* in, uint32_t frames) {
        std::atomic<int32_t>& users = users_[ring];
        // seq_cst on both sides pairs with the exchange in swap(): a writer that sees the old
        // mapping has counted itself before swap() starts waiting for the count to drain.
        users.fetch_add(1, std::memory_order_seq_cst);
        if (Mapping* mapping = active_.load(std::memory_order_seq_cst)) {
            mapping->rings[ring].write(start, in, frames);
        }
        users.fetch_sub(1, std::memory_order_release);
    }

private:
    struct Mapping {
        void* base;
        std::string name;
        RingView rings[shm::kRingCount];
    };

    Status installLocked(const std::string& name, const std::string& previous);
    Mapping* create(const std::string& name, Status& status);
    void retire(Mapping* mapping);

    std::mutex mutex_;
    std::atomic<Mapping*> active_{nullptr};
    std::atomic<int32_t> users_[shm::kRingCount] = {};
};

} // namespace audio

#pragma once

#include <sys/types.h>

#include <chrono>
#include <mutex>
#include <string>

namespace audio {

// Code signing requirement the core must satisfy to hand the driver a shared memory name: signed
// by an Apple-issued certificate of this team, with this identifier (ADR-0029).
std::string clientRequirement(const char* bundleId, const char* teamId);

// Lets one call through per `gap`, so a process that keeps setting the property cannot make the
// driver check signatures all the time. Asked before any check.
class CallLimiter {
public:
    explicit CallLimiter(std::chrono::milliseconds gap) : gap_(gap) {}

    bool allow(std::chrono::steady_clock::time_point now) {
        std::lock_guard<std::mutex> lock(mutex_);
        if (started_ && now - last_ < gap_) {
            return false;
        }
        started_ = true;
        last_ = now;
        return true;
    }

private:
    const std::chrono::milliseconds gap_;
    std::mutex mutex_;
    bool started_ = false;
    std::chrono::steady_clock::time_point last_;
};

// True when the process `pid` currently runs code that satisfies `requirement`. Any failure to
// find out (the process is gone, Security cannot be reached) is false. The check uses no network (ADR-0029).
bool processSatisfies(pid_t pid, const std::string& requirement);

} // namespace audio

#include "shm_publisher.h"

#include <fcntl.h>
#include <sys/mman.h>
#include <unistd.h>

#include <cerrno>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <thread>

namespace audio {

namespace {

constexpr const char kPrefix[] = "/mx.";
constexpr size_t kPrefixLength = sizeof(kPrefix) - 1;
constexpr size_t kMinRandom = 22;
constexpr size_t kMaxRandom = 27;

// An IO thread holds the mapping for the length of one write. Waiting longer than this means a
// thread was stopped inside it; the mapping is then kept instead of risking a use after unmap.
constexpr auto kDrainTimeout = std::chrono::milliseconds(200);

bool isAlnum(char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
}

} // namespace

bool ShmPublisher::validName(const std::string& name) {
    if (name.size() < kPrefixLength + kMinRandom || name.size() > kPrefixLength + kMaxRandom) {
        return false;
    }
    if (name.compare(0, kPrefixLength, kPrefix) != 0) {
        return false;
    }
    for (size_t i = kPrefixLength; i < name.size(); ++i) {
        if (!isAlnum(name[i])) {
            return false;
        }
    }
    return true;
}

bool ShmPublisher::parseRequest(const std::string& value, std::string& name, std::string& previous) {
    const size_t space = value.find(' ');
    name = value.substr(0, space);
    previous.clear();
    if (!validName(name)) {
        return false;
    }
    // The previous name only helps to clean up. A damaged one must not cost the new object.
    if (space != std::string::npos && validName(value.substr(space + 1))) {
        previous = value.substr(space + 1);
    }
    return true;
}

namespace {

// Owns what a half-made object holds, and gives it all back unless released: the mapping, the
// descriptor and the name in the system's table.
struct Pending {
    std::string name;
    int fd = -1;
    void* base = nullptr;
    bool linked = false;

    ~Pending() {
        if (base) munmap(base, shm::kObjectBytes);
        if (fd >= 0) close(fd);
        if (linked) shm_unlink(name.c_str());
    }
};

} // namespace

ShmPublisher::Mapping* ShmPublisher::create(const std::string& name, Status& status) {
    status = Status::Failed;
    Pending pending;
    pending.name = name;
    pending.fd = shm_open(name.c_str(), O_CREAT | O_EXCL | O_RDWR, 0644);
    if (pending.fd < 0) {
        status = errno == EEXIST ? Status::Exists : Status::Failed;
        return nullptr;
    }
    pending.linked = true;
    if (ftruncate(pending.fd, static_cast<off_t>(shm::kObjectBytes)) != 0) {
        return nullptr;
    }
    void* base = mmap(nullptr, shm::kObjectBytes, PROT_READ | PROT_WRITE, MAP_SHARED, pending.fd, 0);
    if (base == MAP_FAILED) {
        return nullptr;
    }
    pending.base = base;
    close(pending.fd);
    pending.fd = -1;

    // Touch every page now: a page fault on the IO thread would be a stall.
    std::memset(base, 0, shm::kObjectBytes);
    uint32_t generation = 0;
    while (generation == 0) {
        generation = arc4random();
    }
    shm::initObject(base, generation);

    // Can throw (the name is copied): `pending` then undoes everything.
    Mapping* mapping = new Mapping{base, name, {shm::ringOf(base, 0), shm::ringOf(base, 1)}};
    pending.base = nullptr;
    pending.linked = false;
    status = Status::Ok;
    return mapping;
}

ShmPublisher::Status ShmPublisher::install(const std::string& name, const std::string& previous) {
    if (!validName(name)) {
        return Status::BadName;
    }
    try {
        return installLocked(name, validName(previous) ? previous : std::string());
    } catch (...) {
        return Status::Failed;
    }
}

ShmPublisher::Status ShmPublisher::installLocked(const std::string& name, const std::string& previous) {
    std::lock_guard<std::mutex> lock(mutex_);
    Status status = Status::Failed;
    Mapping* fresh = create(name, status);
    if (!fresh) {
        return status;
    }
    Mapping* old = active_.exchange(fresh, std::memory_order_seq_cst);
    const std::string oldName = old ? old->name : std::string();
    if (old) {
        retire(old);
    }
    if (!previous.empty() && previous != name && previous != oldName) {
        shm_unlink(previous.c_str());
    }
    return Status::Ok;
}

void ShmPublisher::remove() {
    std::lock_guard<std::mutex> lock(mutex_);
    if (Mapping* old = active_.exchange(nullptr, std::memory_order_seq_cst)) {
        retire(old);
    }
}

void ShmPublisher::retire(Mapping* mapping) {
    // The name goes first so nobody new can open the old object.
    shm_unlink(mapping->name.c_str());
    const auto deadline = std::chrono::steady_clock::now() + kDrainTimeout;
    for (;;) {
        bool idle = true;
        for (auto& users : users_) {
            idle = idle && users.load(std::memory_order_seq_cst) == 0;
        }
        if (idle) {
            munmap(mapping->base, shm::kObjectBytes);
            delete mapping;
            return;
        }
        if (std::chrono::steady_clock::now() >= deadline) {
            return;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
}

} // namespace audio

#include "branding.h"
#include "client_check.h"
#include "shm_layout.h"
#include "shm_publisher.h"

#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#include <atomic>
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <string>
#include <thread>
#include <vector>

extern char** environ;

using audio::RingView;
using audio::ShmPublisher;
namespace shm = audio::shm;

namespace {

int failures = 0;

#define CHECK(cond)                                                        \
    do {                                                                   \
        if (!(cond)) {                                                     \
            std::printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);    \
            ++failures;                                                    \
        }                                                                  \
    } while (0)

constexpr uint32_t kCh = shm::kChannels;
constexpr uint32_t kGoldenCapacity = 64;

// Names are unique per run so a leftover object from a crashed run cannot make a test pass or fail.
std::string testName(char tag) {
    std::string name = "/mx.test" + std::to_string(getpid());
    name.push_back(tag);
    while (name.size() < 26) name.push_back('x');
    return name;
}

float val(int64_t t, uint32_t c) { return float(t % 4096) + 0.5f * float(c) + 1.0f; }

std::vector<float> block(int64_t start, uint32_t frames) {
    std::vector<float> v(size_t(frames) * kCh);
    for (uint32_t i = 0; i < frames; ++i)
        for (uint32_t c = 0; c < kCh; ++c) v[size_t(i) * kCh + c] = val(start + i, c);
    return v;
}

// A reader's view of the object: read-only mapping, like the core's.
struct Reader {
    void* base = MAP_FAILED;
    size_t size = 0;

    explicit Reader(const std::string& name) {
        const int fd = shm_open(name.c_str(), O_RDONLY, 0);
        if (fd < 0) return;
        size = shm::kObjectBytes;
        base = mmap(nullptr, size, PROT_READ, MAP_SHARED, fd, 0);
        close(fd);
    }
    ~Reader() {
        if (base != MAP_FAILED) munmap(base, size);
    }
    bool ok() const { return base != MAP_FAILED; }
    RingView ring(uint32_t i) const { return shm::ringOf(base, i); }
};

bool exists(const std::string& name) {
    const int fd = shm_open(name.c_str(), O_RDONLY, 0);
    if (fd < 0) return false;
    close(fd);
    return true;
}

bool matches(const std::vector<float>& v, int64_t start, size_t from, size_t to) {
    for (size_t i = from; i < to; ++i)
        for (uint32_t c = 0; c < kCh; ++c)
            if (v[i * kCh + c] != val(start + int64_t(i), c)) return false;
    return true;
}

void testLayout() {
    CHECK(sizeof(shm::Header) == 64);
    CHECK(sizeof(audio::RingControl) == 64);
    CHECK(shm::controlOffset(0) == 64);
    CHECK(shm::controlOffset(1) == 128);
    CHECK(shm::samplesOffset(0, 2, 16384, 2) == 192);
    CHECK(shm::samplesOffset(1, 2, 16384, 2) == 192 + 16384 * 2 * 4);
    CHECK(shm::kObjectBytes == 192 + 2 * 16384 * 2 * 4);
    CHECK(shm::kObjectBytes < 1024 * 1024);
}

// Builds the object the Rust tests read. Both sides check the same file, so the layout cannot
// drift on one side alone. Set UPDATE_GOLDEN=1 to rewrite it after a deliberate change.
std::vector<uint8_t> goldenBytes() {
    std::vector<uint8_t> bytes(shm::totalBytes(shm::kRingCount, kGoldenCapacity, kCh), 0);
    shm::initObject(bytes.data(), 0x01020304u, kGoldenCapacity);
    RingView system = shm::ringOf(bytes.data(), shm::kRingSystem, kGoldenCapacity);
    RingView alerts = shm::ringOf(bytes.data(), shm::kRingAlerts, kGoldenCapacity);
    auto a = block(100, 50);
    system.write(100, a.data(), 50);
    auto b = block(150, 50);
    system.write(150, b.data(), 50);
    auto c = block(1000, 20);
    alerts.write(1000, c.data(), 20);
    return bytes;
}

void testGolden(const char* path) {
    const std::vector<uint8_t> built = goldenBytes();
    if (std::getenv("UPDATE_GOLDEN")) {
        std::ofstream out(path, std::ios::binary);
        out.write(reinterpret_cast<const char*>(built.data()), std::streamsize(built.size()));
        return;
    }
    std::ifstream in(path, std::ios::binary);
    std::vector<uint8_t> stored((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
    CHECK(stored == built);
}

void testNames() {
    CHECK(ShmPublisher::validName("/mx.abcdefghijklmnopqrstuvwx"));
    CHECK(ShmPublisher::validName("/mx.ABCDEFGHIJKLMNOPQRSTUV"));
    CHECK(ShmPublisher::validName("/mx.012345678901234567890123456"));
    CHECK(!ShmPublisher::validName(""));
    CHECK(!ShmPublisher::validName("/mx."));
    CHECK(!ShmPublisher::validName("/mx.short"));
    CHECK(!ShmPublisher::validName("/mx.abcdefghijklmnopqrstuvwxyz0123"));  // over 31
    CHECK(!ShmPublisher::validName("mx.abcdefghijklmnopqrstuvwx"));
    CHECK(!ShmPublisher::validName("/xx.abcdefghijklmnopqrstuvwx"));
    CHECK(!ShmPublisher::validName("/mx.abcdefghijklmnop/rstuvwx"));
    CHECK(!ShmPublisher::validName("/mx.abcdefghijklmnop..stuvwx"));
    CHECK(!ShmPublisher::validName(std::string("/mx.abcdefghijklmnop\0stuvwx", 27)));

    std::string name, previous;
    CHECK(ShmPublisher::parseRequest("/mx.abcdefghijklmnopqrstuvwx", name, previous));
    CHECK(name == "/mx.abcdefghijklmnopqrstuvwx" && previous.empty());
    CHECK(ShmPublisher::parseRequest("/mx.abcdefghijklmnopqrstuvwx /mx.zyxwvutsrqponmlkjihgfedc", name, previous));
    CHECK(previous == "/mx.zyxwvutsrqponmlkjihgfedc");
    // A damaged previous name is dropped and the new name still counts.
    for (const char* damaged : {"/mx.abcdefghijklmnopqrstuvwx /etc/passwd", "/mx.abcdefghijklmnopqrstuvwx ",
             "/mx.abcdefghijklmnopqrstuvwx /mx.short", "/mx.abcdefghijklmnopqrstuvwx /mx.zyxwvutsrqponm"}) {
        CHECK(ShmPublisher::parseRequest(damaged, name, previous));
        CHECK(name == "/mx.abcdefghijklmnopqrstuvwx" && previous.empty());
    }
    CHECK(!ShmPublisher::parseRequest("evil /mx.abcdefghijklmnopqrstuvwx", name, previous));
    CHECK(!ShmPublisher::parseRequest("", name, previous));
}

void testPublishAndRead() {
    const std::string name = testName('a');
    ShmPublisher publisher;
    CHECK(!publisher.active());
    // With nothing published the IO thread's call does nothing.
    auto in = block(500, 256);
    publisher.write(shm::kRingSystem, 500, in.data(), 256);

    CHECK(publisher.install(name, "") == ShmPublisher::Status::Ok);
    CHECK(publisher.active());

    Reader reader(name);
    CHECK(reader.ok());
    if (reader.ok()) {
        const auto* header = shm::headerOf(reader.base);
        CHECK(header->magic == shm::kMagic);
        CHECK(header->version == shm::kVersion);
        CHECK(header->channels == kCh);
        CHECK(header->ringCount == shm::kRingCount);
        CHECK(header->capacityFrames == shm::kCapacityFrames);
        CHECK(header->totalBytes == shm::kObjectBytes);
        CHECK(header->generation.load() != 0);

        publisher.write(shm::kRingSystem, 500, in.data(), 256);
        auto alerts = block(9000, 128);
        publisher.write(shm::kRingAlerts, 9000, alerts.data(), 128);

        std::vector<float> out(256 * kCh);
        reader.ring(shm::kRingSystem).read(500, out.data(), 256);
        CHECK(matches(out, 500, 0, 256));
        std::vector<float> aout(128 * kCh);
        reader.ring(shm::kRingAlerts).read(9000, aout.data(), 128);
        CHECK(matches(aout, 9000, 0, 128));
        // The rings are separate: nothing from alerts shows in system.
        reader.ring(shm::kRingSystem).read(9000, aout.data(), 128);
        for (float f : aout) CHECK(f == 0.0f);
    }

    // The core only gets read access.
    const int rw = shm_open(name.c_str(), O_RDWR, 0);
    if (rw >= 0) close(rw);

    publisher.remove();
    CHECK(!publisher.active());
    CHECK(!exists(name));
}

void testFailClosed() {
    const std::string name = testName('b');
    ShmPublisher first;
    CHECK(first.install(name, "") == ShmPublisher::Status::Ok);

    // A second publisher (or a second request) never takes over an object that exists.
    ShmPublisher second;
    CHECK(second.install(name, "") == ShmPublisher::Status::Exists);
    CHECK(!second.active());
    CHECK(first.install(name, "") == ShmPublisher::Status::Exists);
    CHECK(first.active());
    CHECK(exists(name));

    CHECK(first.install("not-a-name", "") == ShmPublisher::Status::BadName);
    CHECK(!exists(testName('c')));
    // A damaged previous name is ignored, not a reason to refuse the new object.
    CHECK(first.install(testName('c'), "../etc") == ShmPublisher::Status::Ok);
    CHECK(exists(testName('c')) && !exists(name));
    first.remove();
}

void testReplaceAndCleanup() {
    const std::string one = testName('d');
    const std::string two = testName('e');
    const std::string orphan = testName('f');
    ShmPublisher publisher;
    CHECK(publisher.install(one, "") == ShmPublisher::Status::Ok);

    // A leftover from a crashed run, named by the core as "previous".
    const int fd = shm_open(orphan.c_str(), O_CREAT | O_EXCL | O_RDWR, 0644);
    CHECK(fd >= 0);
    if (fd >= 0) close(fd);

    CHECK(publisher.install(two, orphan) == ShmPublisher::Status::Ok);
    CHECK(!exists(one));
    CHECK(!exists(orphan));
    CHECK(exists(two));

    // A reader that still has the old object mapped keeps what it had; a new one gets the new object.
    Reader reader(two);
    CHECK(reader.ok());
    auto in = block(70000, 128);
    publisher.write(shm::kRingSystem, 70000, in.data(), 128);
    if (reader.ok()) {
        std::vector<float> out(128 * kCh);
        reader.ring(shm::kRingSystem).read(70000, out.data(), 128);
        CHECK(matches(out, 70000, 0, 128));
    }
    publisher.remove();
    CHECK(!exists(two));
}

// IO threads write while installs swap the object under them. Every frame a reader of a live
// object gets must be silence or the right value; nothing may crash or touch an unmapped page.
void testSwapUnderWrites() {
    ShmPublisher publisher;
    std::atomic<bool> stop{false};
    std::atomic<int64_t> blocks{0};

    auto writer = [&](uint32_t ring) {
        constexpr uint32_t kBlock = 64;
        int64_t t = 0;
        while (!stop.load(std::memory_order_acquire)) {
            auto in = block(t, kBlock);
            publisher.write(ring, t, in.data(), kBlock);
            t += kBlock;
            blocks.fetch_add(1, std::memory_order_relaxed);
        }
    };
    std::thread w0(writer, shm::kRingSystem);
    std::thread w1(writer, shm::kRingAlerts);

    int swaps = 0;
    for (int i = 0; i < 40; ++i) {
        std::string name = testName('g');
        name[name.size() - 1] = char('a' + i % 20);
        name[name.size() - 2] = char('a' + i / 20);
        if (publisher.install(name, "") != ShmPublisher::Status::Ok) continue;
        ++swaps;
        Reader reader(name);
        CHECK(reader.ok());
        if (reader.ok()) {
            std::vector<float> out(64 * kCh);
            int64_t bad = 0;
            for (int k = 0; k < 200; ++k) {
                const RingView ring = reader.ring(shm::kRingSystem);
                ring.read(0, out.data(), 64);
                // Reading at a fixed old time while the writer moves on: silence or exact values.
                for (uint32_t f = 0; f < 64; ++f) {
                    const float l = out[f * kCh], r = out[f * kCh + 1];
                    if ((l != 0.0f || r != 0.0f) && (l != val(f, 0) || r != val(f, 1))) ++bad;
                }
            }
            CHECK(bad == 0);
        }
    }
    stop.store(true, std::memory_order_release);
    w0.join();
    w1.join();
    CHECK(swaps == 40);
    CHECK(blocks.load() > 0);
    publisher.remove();
}

void testRequirementText() {
    const std::string r = audio::clientRequirement("dev.example.app", "ABCDE12345");
    CHECK(r == "anchor apple generic and identifier \"dev.example.app\" and certificate leaf[subject.OU] = \"ABCDE12345\"");
    const std::string mine = audio::clientRequirement(branding::kAppBundleId, TEAM_ID);
    CHECK(mine.find(branding::kAppBundleId) != std::string::npos);
    CHECK(mine.find(TEAM_ID) != std::string::npos);
}

void testLimiter() {
    using std::chrono::milliseconds;
    using std::chrono::steady_clock;
    audio::CallLimiter limiter(milliseconds(1000));
    const auto t0 = steady_clock::now();
    CHECK(limiter.allow(t0));
    CHECK(!limiter.allow(t0 + milliseconds(10)));
    CHECK(!limiter.allow(t0 + milliseconds(999)));
    CHECK(limiter.allow(t0 + milliseconds(1000)));
    CHECK(!limiter.allow(t0 + milliseconds(1500)));
    CHECK(limiter.allow(t0 + milliseconds(2100)));
}

void testSignatureCheck() {
    // Apple's own sleep is signed with a known identifier, which proves the Security calls work.
    pid_t child = 0;
    char arg0[] = "sleep";
    char arg1[] = "20";
    char* argv[] = {arg0, arg1, nullptr};
    CHECK(posix_spawn(&child, "/bin/sleep", nullptr, nullptr, argv, environ) == 0);

    CHECK(audio::processSatisfies(child, "anchor apple and identifier \"com.apple.sleep\""));
    CHECK(!audio::processSatisfies(child, std::string("anchor apple and identifier \"") + branding::kAppBundleId + "\""));
    CHECK(!audio::processSatisfies(child,
        audio::clientRequirement(branding::kAppBundleId, TEAM_ID)));
    CHECK(!audio::processSatisfies(child, "this is not a requirement"));

    // This test binary is not signed by the team, whatever its identifier.
    CHECK(!audio::processSatisfies(getpid(),
        audio::clientRequirement(branding::kAppBundleId, TEAM_ID)));
    CHECK(!audio::processSatisfies(0, "anchor apple"));
    CHECK(!audio::processSatisfies(-1, "anchor apple"));

    kill(child, SIGKILL);
    int status = 0;
    waitpid(child, &status, 0);
    // A process that is gone cannot pass.
    CHECK(!audio::processSatisfies(child, "anchor apple and identifier \"com.apple.sleep\""));
}

} // namespace

int main(int argc, char** argv) {
    testLayout();
    if (argc > 1) testGolden(argv[1]);
    testNames();
    testPublishAndRead();
    testFailClosed();
    testReplaceAndCleanup();
    testSwapUnderWrites();
    testRequirementText();
    testLimiter();
    testSignatureCheck();
    if (failures) {
        std::printf("%d check(s) failed\n", failures);
        return 1;
    }
    std::printf("all shm tests passed\n");
    return 0;
}

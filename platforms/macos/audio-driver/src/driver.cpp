#include "branding.h"
#include "client_check.h"
#include "loopback_ring.h"
#include "shm_publisher.h"

#include <aspl/Driver.hpp>

#include <CoreAudio/AudioServerPlugIn.h>
#include <mach/mach_time.h>

#include <chrono>
#include <cmath>
#include <cstdio>
#include <functional>
#include <memory>
#include <string>

namespace {

constexpr UInt32 kSampleRate = 48000;
constexpr UInt32 kChannels = 2;
constexpr UInt32 kBytesPerFrame = kChannels * sizeof(Float32);

// One zero-timestamp period for every device. Power of two so the ring index
// math stays aligned with it.
constexpr UInt32 kZeroTimeStampPeriod = 16384;
constexpr UInt32 kRingFrames = 65536;

// All eight devices report the same nonzero domain so HAL treats them as one
// clock and never inserts drift compensation between a feed and its tap.
constexpr UInt32 kClockDomain = branding::kClockDomain;

// A loopback adds no delay on the sample timeline (the reader sees a frame at
// the same sample time it was written), so latency is 0. The safety offset
// is the margin HAL keeps between its IO cycle and the clock; 64 frames
// (1.3 ms) absorbs the writer and reader threads waking at slightly
// different times without adding audible delay.
constexpr UInt32 kLatencyFrames = 0;
constexpr UInt32 kSafetyOffsetFrames = 64;

// Host-time anchor shared by all devices. Zero timestamps are a pure function
// of it, so every device reports identical values and the clock runs whether
// or not any device is started.
struct SharedClock {
    UInt64 anchorHostTime;
    Float64 hostTicksPerPeriod;

    SharedClock() : anchorHostTime(mach_absolute_time()) {
        mach_timebase_info_data_t tb;
        mach_timebase_info(&tb);
        const Float64 ticksPerSecond = 1.0e9 * Float64(tb.denom) / Float64(tb.numer);
        hostTicksPerPeriod = ticksPerSecond / kSampleRate * kZeroTimeStampPeriod;
    }
};

class LoopbackDevice : public aspl::Device {
public:
    LoopbackDevice(std::shared_ptr<const aspl::Context> context,
        const aspl::DeviceParameters& params,
        bool hidden,
        std::shared_ptr<const SharedClock> clock)
        : aspl::Device(std::move(context), params), hidden_(hidden), clock_(std::move(clock)) {}

    bool GetIsHidden() const override { return hidden_; }

    OSStatus GetZeroTimeStampImpl(UInt32 clientID,
        Float64* outSampleTime,
        UInt64* outHostTime,
        UInt64* outSeed) override {
        const UInt64 now = mach_absolute_time();
        const UInt64 elapsed = now > clock_->anchorHostTime ? now - clock_->anchorHostTime : 0;
        const UInt64 period = UInt64(Float64(elapsed) / clock_->hostTicksPerPeriod);

        *outSampleTime = Float64(period) * kZeroTimeStampPeriod;
        *outHostTime = clock_->anchorHostTime + UInt64(Float64(period) * clock_->hostTicksPerPeriod);
        *outSeed = 1;
        return kAudioHardwareNoError;
    }

private:
    const bool hidden_;
    const std::shared_ptr<const SharedClock> clock_;
};

// Custom property on the plug-in object. The core sets it to the name of the shared memory
// object the driver creates (ADR-0029). The value can never be read back.
constexpr AudioObjectPropertySelector kShmNameSelector = 0x6d787368; // 'mxsh'
constexpr UInt32 kShmRequestMaxChars = 96;

// Writes what a feed receives into its in-driver ring, for the tap devices, and into the shared
// memory object when one is published. `shmRing` is the ring's number there, or -1 for none.
class RingWriter : public aspl::IORequestHandler {
public:
    explicit RingWriter(std::shared_ptr<audio::LoopbackRing> ring,
        std::shared_ptr<audio::ShmPublisher> publisher = nullptr, int shmRing = -1)
        : ring_(std::move(ring)), publisher_(std::move(publisher)), shmRing_(shmRing) {}

    void OnProcessMixedOutput(const std::shared_ptr<aspl::Stream>&, Float64, Float64, Float32*,
        UInt32, UInt32) override {}

    void OnWriteMixedOutput(const std::shared_ptr<aspl::Stream>&,
        Float64 zeroTimestamp,
        Float64 timestamp,
        const void* bytes,
        UInt32 bytesCount) override {
        const int64_t start = int64_t(std::llround(timestamp));
        const float* in = static_cast<const float*>(bytes);
        const uint32_t frames = bytesCount / kBytesPerFrame;
        ring_->write(start, in, frames);
        if (publisher_) {
            publisher_->write(uint32_t(shmRing_), start, in, frames);
        }
    }

private:
    std::shared_ptr<audio::LoopbackRing> ring_;
    std::shared_ptr<audio::ShmPublisher> publisher_;
    int shmRing_;
};

class RingReader : public aspl::IORequestHandler {
public:
    explicit RingReader(std::shared_ptr<audio::LoopbackRing> ring) : ring_(std::move(ring)) {}

    void OnReadClientInput(const std::shared_ptr<aspl::Client>&,
        const std::shared_ptr<aspl::Stream>&,
        Float64 zeroTimestamp,
        Float64 timestamp,
        void* bytes,
        UInt32 bytesCount) override {
        ring_->read(int64_t(std::llround(timestamp)), static_cast<float*>(bytes),
            bytesCount / kBytesPerFrame);
    }

    void OnProcessClientInput(const std::shared_ptr<aspl::Client>&,
        const std::shared_ptr<aspl::Stream>&, Float64, Float64, Float32*, UInt32, UInt32) override {}

private:
    std::shared_ptr<audio::LoopbackRing> ring_;
};

// The plug-in object, with the one property the core uses to give the driver a shared memory
// name. HAL passes the pid of the calling process to SetPropertyData, which libASPL's property
// setters do not receive, so the call is handled here before the generic custom property path.
class DriverPlugin : public aspl::Plugin {
public:
    DriverPlugin(std::shared_ptr<const aspl::Context> context, std::shared_ptr<audio::ShmPublisher> publisher)
        : aspl::Plugin(std::move(context)),
          publisher_(std::move(publisher)),
          requirement_(audio::clientRequirement(branding::kAppBundleId, TEAM_ID)),
          limiter_(std::chrono::seconds(1)) {
        char text[17];
        std::snprintf(text, sizeof(text), "%08x%08x", arc4random(), arc4random());
        nonce_ = text;
        // Registered so HAL lists the property and reports it as settable. The getter gives the
        // nonce of this driver process, never the name, which is a secret that only the core and the
        // driver hold. The core compares the nonce to know the driver restarted. The setter is
        // never reached because SetPropertyData below takes the property first.
        RegisterCustomProperty(kShmNameSelector,
            std::function<CFStringRef()>([this] { return CFStringCreateWithCString(nullptr, nonce_.c_str(), kCFStringEncodingASCII); }),
            std::function<void(CFStringRef)>([](CFStringRef) {}));
    }

    OSStatus SetPropertyData(AudioObjectID objectID,
        pid_t clientPID,
        const AudioObjectPropertyAddress* address,
        UInt32 qualifierDataSize,
        const void* qualifierData,
        UInt32 inDataSize,
        const void* inData) override {
        if (objectID == GetID() && address && address->mSelector == kShmNameSelector) {
            return setShmName(clientPID, inDataSize, inData);
        }
        return aspl::Plugin::SetPropertyData(
            objectID, clientPID, address, qualifierDataSize, qualifierData, inDataSize, inData);
    }

private:
    // Nothing may throw out of a HAL property call.
    OSStatus setShmName(pid_t clientPID, UInt32 inDataSize, const void* inData) {
        try {
            return trySetShmName(clientPID, inDataSize, inData);
        } catch (...) {
            return kAudioHardwareUnspecifiedError;
        }
    }

    OSStatus trySetShmName(pid_t clientPID, UInt32 inDataSize, const void* inData) {
        if (inDataSize != sizeof(CFStringRef) || !inData) {
            return kAudioHardwareBadPropertySizeError;
        }
        // Before any signature check, so a process that keeps trying cannot keep the HAL busy.
        if (!limiter_.allow(std::chrono::steady_clock::now())) {
            return kAudioHardwareIllegalOperationError;
        }
        // Only the signed app may hand over a name. The pid is the one HAL reports for the caller;
        // a process that exits and whose pid is reused between this check and the call's end could
        // be mistaken for it (ADR-0029), which needs the app to die at that exact moment.
        if (clientPID <= 0 || !audio::processSatisfies(clientPID, requirement_)) {
            return kAudioHardwareIllegalOperationError;
        }
        const CFStringRef value = *static_cast<const CFStringRef*>(inData);
        if (!value || CFGetTypeID(value) != CFStringGetTypeID()) {
            return kAudioHardwareIllegalOperationError;
        }
        char text[kShmRequestMaxChars];
        if (!CFStringGetCString(value, text, sizeof(text), kCFStringEncodingASCII)) {
            return kAudioHardwareIllegalOperationError;
        }
        std::string name;
        std::string previous;
        if (!audio::ShmPublisher::parseRequest(text, name, previous)) {
            return kAudioHardwareIllegalOperationError;
        }
        return publisher_->install(name, previous) == audio::ShmPublisher::Status::Ok
            ? kAudioHardwareNoError
            : kAudioHardwareUnspecifiedError;
    }

    const std::shared_ptr<audio::ShmPublisher> publisher_;
    const std::string requirement_;
    audio::CallLimiter limiter_;
    std::string nonce_;
};

AudioStreamBasicDescription makeFormat() {
    AudioStreamBasicDescription f = {};
    f.mSampleRate = kSampleRate;
    f.mFormatID = kAudioFormatLinearPCM;
    f.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagsNativeEndian | kAudioFormatFlagIsPacked;
    f.mBitsPerChannel = 32;
    f.mChannelsPerFrame = kChannels;
    f.mBytesPerFrame = kBytesPerFrame;
    f.mFramesPerPacket = 1;
    f.mBytesPerPacket = kBytesPerFrame;
    return f;
}

std::shared_ptr<LoopbackDevice> makeDevice(const std::shared_ptr<aspl::Context>& context,
    const std::shared_ptr<const SharedClock>& clock,
    const char* name,
    const char* uid,
    aspl::Direction direction,
    bool hidden,
    bool canBeDefault,
    bool canBeDefaultForSystemSounds,
    bool hasOutputControls = false) {
    aspl::DeviceParameters params;
    params.Name = name;
    params.Manufacturer = branding::kManufacturer;
    params.DeviceUID = uid;
    params.SampleRate = kSampleRate;
    params.ChannelCount = kChannels;
    params.Latency = kLatencyFrames;
    params.SafetyOffset = kSafetyOffsetFrames;
    params.ZeroTimeStampPeriod = kZeroTimeStampPeriod;
    params.ClockDomain = kClockDomain;
    params.ClockIsStable = true;
    params.CanBeDefault = canBeDefault;
    params.CanBeDefaultForSystemSounds = canBeDefaultForSystemSounds;
    params.EnableMixing = true;

    auto device = std::make_shared<LoopbackDevice>(context, params, hidden, clock);

    aspl::StreamParameters stream;
    stream.Direction = direction;
    stream.Format = makeFormat();
    stream.Latency = kLatencyFrames;
    device->AddStreamAsync(stream);

    if (hasOutputControls) {
        // Only report the level: the controls are not attached to the stream, so the driver
        // never scales the samples. The core reads the level and applies it to the mixes, which
        // also covers the apps that reach the core through process taps.
        device->AddVolumeControlAsync(aspl::VolumeControlParameters{});
        device->AddMuteControlAsync(aspl::MuteControlParameters{});
    }
    return device;
}

std::shared_ptr<aspl::Driver> createDriver() {
    auto context = std::make_shared<aspl::Context>();
    auto publisher = std::make_shared<audio::ShmPublisher>();
    auto clock = std::make_shared<const SharedClock>();

    auto micRing = std::make_shared<audio::LoopbackRing>(kRingFrames, kChannels);
    auto outputRing = std::make_shared<audio::LoopbackRing>(kRingFrames, kChannels);
    auto alertsRing = std::make_shared<audio::LoopbackRing>(kRingFrames, kChannels);
    auto streamRing = std::make_shared<audio::LoopbackRing>(kRingFrames, kChannels);

    auto mic = makeDevice(context, clock, branding::kMicName, branding::kMicUid,
        aspl::Direction::Input, false, true, false);
    mic->SetIOHandler(std::make_shared<RingReader>(micRing));

    auto micFeed = makeDevice(context, clock, branding::kMicFeedName, branding::kMicFeedUid,
        aspl::Direction::Output, true, false, false);
    micFeed->SetIOHandler(std::make_shared<RingWriter>(micRing));

    auto output = makeDevice(context, clock, branding::kOutputName, branding::kOutputUid,
        aspl::Direction::Output, false, true, true, true);
    output->SetIOHandler(std::make_shared<RingWriter>(outputRing, publisher, audio::shm::kRingSystem));

    auto outputTap = makeDevice(context, clock, branding::kOutputTapName, branding::kOutputTapUid,
        aspl::Direction::Input, true, false, false);
    outputTap->SetIOHandler(std::make_shared<RingReader>(outputRing));

    // Visible so macOS lists it for "Play sound effects through", but never offered as the
    // default output: the core points the system sounds at it and nothing else.
    auto alerts = makeDevice(context, clock, branding::kAlertsName, branding::kAlertsUid,
        aspl::Direction::Output, false, false, true);
    alerts->SetIOHandler(std::make_shared<RingWriter>(alertsRing, publisher, audio::shm::kRingAlerts));

    auto alertsTap = makeDevice(context, clock, branding::kAlertsTapName, branding::kAlertsTapUid,
        aspl::Direction::Input, true, false, false);
    alertsTap->SetIOHandler(std::make_shared<RingReader>(alertsRing));

    auto stream = makeDevice(context, clock, branding::kStreamName, branding::kStreamUid,
        aspl::Direction::Input, false, true, false);
    stream->SetIOHandler(std::make_shared<RingReader>(streamRing));

    auto streamFeed = makeDevice(context, clock, branding::kStreamFeedName, branding::kStreamFeedUid,
        aspl::Direction::Output, true, false, false);
    streamFeed->SetIOHandler(std::make_shared<RingWriter>(streamRing));

    auto plugin = std::make_shared<DriverPlugin>(context, publisher);
    for (const auto& device : {mic, micFeed, output, outputTap, alerts, alertsTap, stream, streamFeed}) {
        plugin->AddDevice(device);
    }

    return std::make_shared<aspl::Driver>(context, plugin);
}

} // namespace

extern "C" __attribute__((visibility("default"))) void* DRIVER_ENTRY_POINT(
    CFAllocatorRef allocator, CFUUIDRef typeUUID) {
    if (!CFEqual(typeUUID, kAudioServerPlugInTypeUUID)) {
        return nullptr;
    }

    static std::shared_ptr<aspl::Driver> driver = createDriver();
    return driver->GetReference();
}

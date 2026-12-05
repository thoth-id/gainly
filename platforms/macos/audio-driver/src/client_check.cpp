#include "client_check.h"

#include <CoreFoundation/CoreFoundation.h>
#include <Security/Security.h>

namespace audio {

namespace {

template <typename T>
struct Ref {
    T ref = nullptr;
    ~Ref() {
        if (ref) {
            CFRelease(ref);
        }
    }
    Ref() = default;
    Ref(const Ref&) = delete;
    Ref& operator=(const Ref&) = delete;
};

} // namespace

std::string clientRequirement(const char* bundleId, const char* teamId) {
    return std::string("anchor apple generic and identifier \"") + bundleId
        + "\" and certificate leaf[subject.OU] = \"" + teamId + "\"";
}

bool processSatisfies(pid_t pid, const std::string& requirement) {
    Ref<CFNumberRef> number;
    number.ref = CFNumberCreate(kCFAllocatorDefault, kCFNumberIntType, &pid);
    if (!number.ref) {
        return false;
    }
    const void* keys[] = {kSecGuestAttributePid};
    const void* values[] = {number.ref};
    Ref<CFDictionaryRef> attributes;
    attributes.ref = CFDictionaryCreate(kCFAllocatorDefault, keys, values, 1,
        &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    if (!attributes.ref) {
        return false;
    }

    Ref<SecCodeRef> code;
    if (SecCodeCopyGuestWithAttributes(nullptr, attributes.ref, kSecCSDefaultFlags, &code.ref) != errSecSuccess) {
        return false;
    }

    Ref<CFStringRef> text;
    text.ref = CFStringCreateWithCString(kCFAllocatorDefault, requirement.c_str(), kCFStringEncodingUTF8);
    if (!text.ref) {
        return false;
    }
    Ref<SecRequirementRef> compiled;
    if (SecRequirementCreateWithString(text.ref, kSecCSDefaultFlags, &compiled.ref) != errSecSuccess) {
        return false;
    }
    // The requirement is evaluated in full against the running code, whose pages the kernel keeps
    // checking against its code directory. A running process is not checked against its bundle's
    // resources, and no network is used (revocation lookups could stall the property thread).
    return SecCodeCheckValidity(code.ref, kSecCSNoNetworkAccess, compiled.ref) == errSecSuccess;
}

} // namespace audio

#pragma once
#include <cstdint>

namespace crashrecord {

inline constexpr uint32_t kMaxModules = 128;
inline constexpr uint32_t kNameMax = 32;

inline bool IsFault(uint32_t code) {
    constexpr uint32_t kCppException = 0xE06D7363;
    return (code & 0xC0000000u) == 0xC0000000u && code != kCppException;
}

struct ModuleEntry {
    uint32_t base;
    uint32_t size;
    char name[kNameMax];
};

struct ModuleTable {
    ModuleEntry entries[kMaxModules];
    uint32_t count = 0;

    int Find(uint32_t address) const {
        for (uint32_t i = 0; i < count; i++) {
            if (address - entries[i].base < entries[i].size) return (int)i;
        }
        return -1;
    }
};

}

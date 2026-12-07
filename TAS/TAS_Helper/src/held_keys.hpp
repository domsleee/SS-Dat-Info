#pragma once
#include <cstdint>

namespace heldkeys {

struct Key {
    uint32_t code;
    uint8_t bit;
};

inline constexpr Key kKeys[] = {
    {0x3A, 0x01},
    {0x3B, 0x02},
    {0x38, 0x04},
    {0x39, 0x08},
    {0x27, 0x10},
    {0x28, 0x10},
    {0x29, 0x10},
    {0x24, 0x20},
    {0x25, 0x20},
    {0x26, 0x20},
};

inline bool IsTasCode(uint32_t code) {
    for (const auto& k : kKeys) {
        if (k.code == code) return true;
    }
    return false;
}

inline void Clear(volatile uint8_t* held, uint8_t bits) {
    for (const auto& k : kKeys) {
        if (bits & k.bit) held[k.code] = 0;
    }
}

inline constexpr Key kRealKeys[] = {
    {0x3A, 0x01}, {0x3B, 0x02}, {0x38, 0x04}, {0x39, 0x08}, {0x27, 0x10}, {0x24, 0x20},
};
inline constexpr uint32_t kAliasCodes[] = {0x28, 0x29, 0x25, 0x26};

inline void WriteReal(volatile uint8_t* keys, uint8_t mask) {
    for (const auto& k : kRealKeys) keys[k.code] = (mask & k.bit) ? 1 : 0;
    for (uint32_t code : kAliasCodes) keys[code] = 0;
}

inline uint8_t MaskOf(const volatile uint8_t* held) {
    uint8_t mask = 0;
    for (const auto& k : kKeys) {
        if (held[k.code]) mask |= k.bit;
    }
    return mask;
}

inline void Write(volatile uint8_t* held, uint8_t mask) {
    for (const auto& k : kKeys) held[k.code] = (mask & k.bit) ? 1 : 0;
}

inline void SimulateInjected(const uint8_t* log, uint32_t count, uint8_t* out) {
    struct Event {
        uint8_t bit;
        uint8_t pressed;
    };
    constexpr uint32_t kCap = 128;
    Event queue[kCap];
    uint32_t queued = 0;
    uint8_t held = 0, prev = 0;
    for (uint32_t t = 0; t < count; t++) {
        uint8_t applied_bits = 0;
        uint32_t i = 0;
        while (i < queued) {
            const Event e = queue[i];
            if (applied_bits & e.bit) {
                i++;
                continue;
            }
            held = e.pressed ? (uint8_t)(held | e.bit) : (uint8_t)(held & ~e.bit);
            applied_bits |= e.bit;
            for (uint32_t j = i; j + 1 < queued; j++) queue[j] = queue[j + 1];
            queued--;
            i++;
        }
        out[t] = held;
        const uint8_t transitions = log[t] ^ prev;
        for (uint8_t bit = 1; bit < 0x40; bit <<= 1) {
            if ((transitions & bit) && queued < kCap) {
                queue[queued++] = {bit, (uint8_t)((log[t] & bit) ? 1 : 0)};
            }
        }
        prev = log[t];
    }
}

inline uint32_t ConvertInjectedPrefix(uint8_t* log, const uint8_t* observed, const uint8_t* seen,
                                      uint32_t count, uint8_t* scratch) {
    SimulateInjected(log, count, scratch);
    uint32_t disagreements = 0;
    for (uint32_t i = 0; i < count; i++) {
        if (seen[i]) {
            if (observed[i] != scratch[i]) disagreements++;
            log[i] = observed[i];
        } else {
            log[i] = scratch[i];
        }
    }
    return disagreements;
}

}

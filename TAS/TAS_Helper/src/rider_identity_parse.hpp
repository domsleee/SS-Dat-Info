#pragma once
#include <cstdint>
#include <string.h>

namespace riderparse {

constexpr uint32_t CHARACTER_UNKNOWN = 0;
constexpr uint32_t CHARACTER_KEITH   = 1;
constexpr uint32_t CHARACTER_VINCENT = 2;
constexpr uint32_t CHARACTER_AKIKO   = 3;
constexpr uint32_t CHARACTER_KARL    = 4;
constexpr uint32_t CHARACTER_MIKE    = 5;
constexpr uint32_t CHARACTER_ULRIKA  = 6;
constexpr uint32_t CHARACTER_OTHER   = 7;
constexpr uint32_t STANCE_UNKNOWN    = 0xFFFFFFFFu;

inline bool IsPrintableAscii(const char* s, uint32_t n) {
    if (n == 0) return false;
    for (uint32_t i = 0; i < n; i++) {
        if (s[i] < 0x20 || s[i] > 0x7E) return false;
    }
    return true;
}

inline bool StringHeaderUsable(uint32_t ptr, uint32_t len, uint32_t capacity, uint32_t cap) {
    if (ptr < 0x10000 || cap == 0) return false;
    if (len == 0 || len >= cap) return false;
    if (capacity < len) return false;
    return true;
}

template <typename Reader>
bool ReadStdString(Reader&& read, uint32_t obj, char* out, uint32_t cap) {
    uint32_t hdr[4] = {};
    if (!read(obj, hdr, (uint32_t)sizeof hdr)) return false;
    const uint32_t ptr = hdr[1], len = hdr[2], capacity = hdr[3];
    if (!StringHeaderUsable(ptr, len, capacity, cap)) return false;
    if (!read(ptr, out, len)) return false;
    out[len] = 0;
    return IsPrintableAscii(out, len);
}

inline uint32_t CharacterFromName(const char* name) {
    if (!name || !*name) return CHARACTER_UNKNOWN;
    static const struct { const char* name; uint32_t id; } kTable[] = {
        {"keith", CHARACTER_KEITH},   {"vincent", CHARACTER_VINCENT},
        {"akiko", CHARACTER_AKIKO},   {"karl", CHARACTER_KARL},
        {"mike", CHARACTER_MIKE},     {"ulrika", CHARACTER_ULRIKA},
    };
    for (const auto& e : kTable) {
        if (_stricmp(name, e.name) == 0) return e.id;
    }
    return CHARACTER_OTHER;
}

inline uint32_t StanceForRider(uint32_t setup_stance, const char* setup_character,
                               const char* live_character) {
    if (setup_stance > 1 || !setup_character || !live_character) return STANCE_UNKNOWN;
    return _stricmp(setup_character, live_character) == 0 ? setup_stance : STANCE_UNKNOWN;
}

}

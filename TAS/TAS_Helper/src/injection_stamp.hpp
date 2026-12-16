#pragma once
#include <cstdint>

inline void InjectionStamp(uint32_t now_hi, uint32_t* lo, uint32_t* hi) {
    *lo = 0;
    *hi = now_hi ? now_hi - 1 : 0;
}

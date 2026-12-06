#pragma once
#include <cstdint>
#include <cstring>
#include <safetyhook.hpp>

inline volatile uint16_t g_hookFpuControlWord = 0;

template <void (*Body)(SafetyHookContext&)>
static void FpuSafeHook(SafetyHookContext& ctx) {
    uint8_t fpu[108];
    __asm { fsave [fpu] }
    uint16_t cw;
    std::memcpy(&cw, fpu, sizeof(cw));
    g_hookFpuControlWord = cw;
    Body(ctx);
    __asm { frstor [fpu] }
}

template <void (*Body)(SafetyHookContext&)>
inline SafetyHookMid CreateMidHook(void* site) {
    return safetyhook::create_mid(site, FpuSafeHook<Body>);
}

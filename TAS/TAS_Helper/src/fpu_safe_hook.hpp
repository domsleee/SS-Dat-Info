#pragma once
#include <cstdint>
#include <cstring>
#include <safetyhook/safetyhook.hpp>

inline thread_local uint16_t g_hookFpuControlWord = 0;

template <void (*Body)(SafetyHookContext&)>
static void FpuSafeHook(SafetyHookContext& ctx) {
    uint8_t fpu[108];
    __asm { fsave [fpu] }
    uint16_t cw;
    std::memcpy(&cw, fpu, sizeof(cw));
    const uint16_t prev = g_hookFpuControlWord;
    g_hookFpuControlWord = cw;
    Body(ctx);
    g_hookFpuControlWord = prev;
    __asm { frstor [fpu] }
}

template <void (*Body)(SafetyHookContext&)>
inline SafetyHookMid CreateMidHook(void* site) {
    return safetyhook::create_mid(site, FpuSafeHook<Body>);
}

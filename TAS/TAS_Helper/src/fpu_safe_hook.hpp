#pragma once
#include <cstdint>
#include <cstring>
#include <safetyhook/safetyhook.hpp>

inline thread_local uint16_t g_hookFpuControlWord = 0;

struct ScopedFpuState {
    uint8_t fpu[108];
    uint16_t prev;

    ScopedFpuState() {
        uint8_t* dst = fpu;
        __asm {
            mov eax, dst
            fsave [eax]
        }
        uint16_t cw = 0;
        std::memcpy(&cw, fpu, sizeof(cw));
        prev = g_hookFpuControlWord;
        g_hookFpuControlWord = cw;
    }

    ~ScopedFpuState() {
        g_hookFpuControlWord = prev;
        uint8_t* src = fpu;
        __asm {
            mov eax, src
            frstor [eax]
        }
    }

    ScopedFpuState(const ScopedFpuState&) = delete;
    ScopedFpuState& operator=(const ScopedFpuState&) = delete;
};

template <void (*Body)(SafetyHookContext&)>
static void FpuSafeHook(SafetyHookContext& ctx) {
    ScopedFpuState guard;
    Body(ctx);
}

template <void (*Body)(SafetyHookContext&)>
inline SafetyHookMid CreateMidHook(void* site) {
    return safetyhook::create_mid(site, FpuSafeHook<Body>);
}

template <void (*Body)(SafetyHookContext&)>
inline SafetyHookMid CreateIntegerMidHook(void* site) {
    return safetyhook::create_mid(site, Body);
}

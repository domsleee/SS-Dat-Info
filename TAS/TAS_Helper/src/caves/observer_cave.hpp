#pragma once
#include "../stdafx.h"
#include "../log.hpp"
#include "../shared_state.hpp"
#include "../game_addresses.hpp"
#include "../input_gate.hpp"
#include "key_handler_cave.hpp"
#include <safetyhook/safetyhook.hpp>

inline TasSharedState* g_observerCaveState = nullptr;
static SafetyHookInline observerHook{};
static SafetyHookInline keyQueueHook{};

inline void UninstallObserverCave() {
    keyQueueHook = {};
    observerHook = {};
    if (g_observerCaveState) g_observerCaveState->observer_cave_hooked = 0;
    g_observerCaveState = nullptr;
}

void __fastcall Observer_Detour(void* ecx, void* edx, uint32_t keyIndex,
                                     uint32_t pressed, uint32_t unk, uint32_t arg4) {
    auto* s = g_observerCaveState;
    if (s) {
        s->bb3b10_call_count++;

        if (IsTasInjectionThread()) {
            observerHook.thiscall<void>(ecx, keyIndex, pressed, unk, arg4);
            return;
        }

        if (s->cont_suppress_input && keyIndex != GameAddresses::KEY_ESC) {
            if ((pressed & 0xFF) == 0 && !heldkeys::IsTasCode(keyIndex)) {
                ClearHeldCode(keyIndex);
            }
            s->bb3b10_block_count++;
            return;
        }

        if (s->mode == MODE_PLAY && (pressed & 0xFF) == 0 && keyIndex != GameAddresses::KEY_ESC &&
            !heldkeys::IsTasCode(keyIndex) && !MenuPauseNow()) {
            ClearHeldCode(keyIndex);
            s->bb3b10_block_count++;
            return;
        }
    }

    observerHook.thiscall<void>(ecx, keyIndex, pressed, unk, arg4);
}

void __fastcall KeyQueue_Detour(void* ecx, const uint32_t* event, const void* stamp) {
    auto* s = g_observerCaveState;
    if (s && s->mode == MODE_PLAY && event[0] == GameAddresses::KEY_ESC && !IsTasInjectionThread()) {
        const uint8_t pressed = (uint8_t)event[1];
        WithHeld([=](volatile uint8_t* held) { held[GameAddresses::KEY_ESC] = pressed; });
        return;
    }
    keyQueueHook.fastcall<void>(ecx, event, stamp);
}

bool InstallObserverCave(GameAddresses& addr, TasSharedState* state) {
    if (!addr.bb3b10) {
        Log("Observer cave: hook site not resolved");
        return false;
    }

    g_observerCaveState = state;
    Log(std::format("Observer cave: hooking BB3B10 at {:p} (HMG+3B10)", (void*)addr.bb3b10));

    observerHook = safetyhook::create_inline(addr.bb3b10, Observer_Detour);
    if (!observerHook) {
        Log("Observer cave: SafetyHook create_inline FAILED on BB3B10 (+3B10)");
        g_observerCaveState = nullptr;
        return false;
    }

    keyQueueHook = safetyhook::create_inline(addr.key_queue_site, KeyQueue_Detour);
    if (!keyQueueHook) {
        Log("Observer cave: SafetyHook create_inline FAILED on the key queue (EXE+0x10950)");
        UninstallObserverCave();
        return false;
    }

    state->observer_cave_hooked = 1;
    Log("Observer cave: inline hook installed successfully");
    return true;
}

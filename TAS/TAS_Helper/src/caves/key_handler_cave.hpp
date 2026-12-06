#pragma once
#include "../stdafx.h"
#include "../log.hpp"
#include "../shared_state.hpp"
#include "../game_addresses.hpp"
#include "../input_gate.hpp"
#include "cycle_cave.hpp"
#include "menu_cave.hpp"
#include <safetyhook/safetyhook.hpp>

inline TasSharedState* g_keyHandlerCaveState = nullptr;

inline bool MenuPauseNow() {
    const uint64_t last_menu = menustate::g_lastExecuteMs.load(std::memory_order_relaxed);
    const uint64_t now = GetTickCount64();
    const uint64_t age = (last_menu && now >= last_menu) ? (now - last_menu) : 0;
    return IsMenuPause(GetTickCount() - g_lastCycleMs, last_menu != 0, age);
}

static SafetyHookInline keyDownHook{};
static SafetyHookInline keyUpHook{};

inline void UninstallKeyHandlerCave() {
    keyUpHook = {};
    keyDownHook = {};
    if (g_keyHandlerCaveState) g_keyHandlerCaveState->key_handler_cave_hooked = 0;
    g_keyHandlerCaveState = nullptr;
}

static bool BlockReal(uint32_t vk, bool release) {
    auto* s = g_keyHandlerCaveState;
    if (!s || !ShouldBlockRealInput({
            s->mode,
            s->cont_suppress_input != 0,
            IsTasInjectionThread(),
            MenuPauseNow(),
            vk == VK_ESCAPE,
            IsTasVirtualKey(vk),
            release,
        })) {
        return false;
    }
    s->handler_block_count++;
    return true;
}

void __fastcall KeyDown_Detour(void* ecx, void* edx, uint32_t a1, uint32_t a2, uint32_t a3) {
    if (!BlockReal(a1, false)) keyDownHook.thiscall<void>(ecx, a1, a2, a3);
}

void __fastcall KeyUp_Detour(void* ecx, void* edx, uint32_t a1, uint32_t a2, uint32_t a3) {
    if (!BlockReal(a1, true)) keyUpHook.thiscall<void>(ecx, a1, a2, a3);
}

bool InstallKeyHandlerCave(GameAddresses& addr, TasSharedState* state) {
    if (!addr.key_down_site || !addr.key_up_site) {
        Log("Key-handler cave: hook sites not resolved");
        return false;
    }

    g_keyHandlerCaveState = state;
    Log(std::format("Key-handler cave: hooking keyDown at {:p} (HMG+3940)", (void*)addr.key_down_site));
    Log(std::format("Key-handler cave: hooking keyUp at {:p} (HMG+3980)", (void*)addr.key_up_site));

    keyDownHook = safetyhook::create_inline(addr.key_down_site, KeyDown_Detour);
    if (!keyDownHook) {
        Log("Key-handler cave: SafetyHook create_inline FAILED on keyDown (+3940)");
        g_keyHandlerCaveState = nullptr;
        return false;
    }

    keyUpHook = safetyhook::create_inline(addr.key_up_site, KeyUp_Detour);
    if (!keyUpHook) {
        Log("Key-handler cave: SafetyHook create_inline FAILED on keyUp (+3980)");
        UninstallKeyHandlerCave();
        return false;
    }

    state->key_handler_cave_hooked = 1;
    Log("Key-handler cave: both inline hooks installed successfully");
    return true;
}

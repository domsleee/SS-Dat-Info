#pragma once
#include "../stdafx.h"
#include "../log.hpp"
#include "../game_addresses.hpp"
#include "../fpu_safe_hook.hpp"
#include "../safe_read.hpp"

namespace f5restart {

inline GameAddresses* g_addr = nullptr;

inline volatile LONG g_request = 0;
inline volatile LONG g_accepted = 0;
inline volatile LONG g_done = 0;
inline LONG g_nextGeneration = 0;

inline SafetyHookMid g_acceptHook{};
inline SafetyHookMid g_doneHook{};

static uint32_t KeyBuffer() {
    if (!g_addr) return 0;
    const uint32_t root = SafeRead32((uint32_t)(uintptr_t)g_addr->player_base);
    const uint32_t keyboard = SafeRead32(root + GameAddresses::KEYBOARD_OBJ_OFFSET);
    return SafeRead32(keyboard + GameAddresses::DI_BUFFER_PTR_OFFSET);
}

static void WriteF5(bool down) {
    const uint32_t buffer = KeyBuffer();
    if (!buffer) return;
    __try {
        ((volatile uint8_t*)buffer)[GameAddresses::KEY_F5] = down ? 1 : 0;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

static void OnAccept(SafetyHookContext&) {
    WriteF5(false);
    const LONG request = g_request;
    if (request) InterlockedExchange(&g_accepted, request);
}

static void OnDone(SafetyHookContext&) {
    const LONG request = g_request;
    if (request && g_accepted == request) InterlockedExchange(&g_done, request);
}

inline void Request() {
    InterlockedExchange(&g_request, ++g_nextGeneration);
    WriteF5(true);
}

inline bool Step() {
    const LONG request = g_request;
    if (!request) return false;
    if (g_done == request) {
        InterlockedExchange(&g_request, 0);
        return true;
    }
    if (g_accepted != request) WriteF5(true);
    return false;
}

inline void Cancel() {
    const LONG request = InterlockedExchange(&g_request, 0);
    if (request && g_accepted != request) WriteF5(false);
}

inline bool Install(GameAddresses& addr) {
    g_addr = &addr;
    g_acceptHook = CreateMidHook<OnAccept>(addr.f5_accept_site);
    g_doneHook = CreateMidHook<OnDone>(addr.f5_done_site);
    const bool ok = g_acceptHook && g_doneHook;
    Log(ok ? std::format("F5 restart: hooked accept {:p} (EXE+0x25C3F), done {:p} (SG+0x14199F)",
                         (void*)addr.f5_accept_site, (void*)addr.f5_done_site)
           : std::string("F5 restart: hook installation FAILED"));
    return ok;
}

inline void Uninstall() {
    g_doneHook = {};
    g_acceptHook = {};
    g_request = 0;
}

}

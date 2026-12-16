#pragma once
#include "../stdafx.h"
#include "../log.hpp"
#include "../game_addresses.hpp"
#include "../fpu_safe_hook.hpp"
#include "../shared_state.hpp"
#include "menu_cave.hpp"

namespace racetimer {

inline TasSharedState* g_state = nullptr;

static SafetyHookMid g_tickHook{};

static bool ReadRaceClock(uint32_t player, uint32_t* bits, uint32_t* flags) {
    if (player < 0x10000) return false;
    __try {
        const uint32_t timer = *(uint32_t*)(player + GameAddresses::PLAYER_RACE_TIMER_OFFSET);
        if (timer < 0x10000) return false;
        *bits = *(uint32_t*)(timer + 0x0C);
        *flags = (*(uint8_t*)(timer + 0x10) ? TAS_RACE_CLOCK_STARTED : 0u) |
                 (*(uint8_t*)(timer + 0x11) ? TAS_RACE_CLOCK_FINISHED : 0u);
        return true;
    } __except(EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

inline void PublishClock(bool inGame) {
    auto* s = g_state;
    if (!s) return;
    uint32_t bits = 0xFFFFFFFFu, flags = 0;
    if (!inGame || !ReadRaceClock(s->player_ptr, &bits, &flags)) {
        bits = 0xFFFFFFFFu;
        flags = 0;
    }
    if (s->race_clock_bits == bits && s->race_clock_flags == flags) return;
    InterlockedIncrement((volatile LONG*)&s->race_seq);
    s->race_clock_bits = bits;
    s->race_clock_flags = flags;
    InterlockedIncrement((volatile LONG*)&s->race_seq);
}

static void TickCb(SafetyHookContext&) {
    auto* s = g_state;
    if (!s) return;
    if (s->game_in_game) menustate::ClearForLevel();
    PublishClock(s->game_in_game != 0);
}

inline bool Install(GameAddresses& addr, TasSharedState* state) {
    if (!addr.sg) { Log("Race timer: no SG base"); return false; }
    auto sg = (uint8_t*)addr.sg;
    static constexpr uint8_t kRaceTick[] =
        { 0x66, 0xFF, 0x05, 0x34, 0x53, 0x1D, 0x10, 0xC3 };
    if (!GameAddresses::ValidateCodeAbs<3>("Supreme_Game.dll+0xB4B80", sg + 0xB4B80,
                                           kRaceTick, sg, 0x1D5334)) {
        Log("Race timer: unavailable - site validation failed");
        return false;
    }

    g_state = state;
    if (g_state->race_seq & 1) InterlockedIncrement((volatile LONG*)&g_state->race_seq);
    g_tickHook = CreateIntegerMidHook<TickCb>(sg + 0xB4B80);
    if (!g_tickHook) g_state = nullptr;
    Log(std::format("Race timer: tick={}", (bool)g_tickHook));
    return (bool)g_tickHook;
}

inline void Uninstall() {
    g_tickHook = {};
    g_state = nullptr;
}

}

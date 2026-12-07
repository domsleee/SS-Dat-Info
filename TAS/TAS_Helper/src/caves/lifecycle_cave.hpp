#pragma once
#include "../stdafx.h"
#include "../log.hpp"
#include "../game_addresses.hpp"
#include "../shared_state.hpp"
#include "../level_context.hpp"
#include "cycle_cave.hpp"
#include "menu_cave.hpp"
#include "owner_cave.hpp"
#include "race_timer_cave.hpp"
#include "replay_capture_cave.hpp"
#include "../fpu_safe_hook.hpp"

namespace lifecycle {

inline TasSharedState* g_state = nullptr;
inline SafetyHookMid g_launchHook{};
inline SafetyHookMid g_stopHook{};
inline SafetyHookMid g_pumpHook{};

inline bool g_sawLaunch = false;
inline uint32_t g_frameAtInstall = 0;
inline uint32_t g_frameAtLastIdentify = 0;

static void OnLaunch(SafetyHookContext&) {
    auto* s = g_state;
    if (!s) return;
    g_sawLaunch = true;
    levelcontext::PublishRunning(s);
    s->game_in_game = 1;
    g_refreshStamps = REFRESH_STAMP_TICKS;
}

static void OnStop(SafetyHookContext&) {
    auto* s = g_state;
    if (!s) return;
    StopForLeftRace(s);
    ResetReplayCapture(s);
    racetimer::PublishClock(false);
    levelcontext::PublishLeft(s);
    s->game_in_game = 0;
}

static void OnPump(SafetyHookContext&) {
    auto* s = g_state;
    if (!s) return;
    owner::Process(s);
    ProcessFrozenCommands(s);
    if (!g_sawLaunch && s->frame_count != g_frameAtInstall) {
        g_sawLaunch = true;
        levelcontext::PublishRunning(s);
        s->game_in_game = 1;
        g_refreshStamps = REFRESH_STAMP_TICKS;
    }
    if (s->game_in_game && s->frame_count != g_frameAtLastIdentify) {
        g_frameAtLastIdentify = s->frame_count;
        levelcontext::RetryIfUnresolved(s);
    }
    menustate::Housekeeping();
    crash::Maintain();
    FlushPendingLog();
}

inline bool Install(GameAddresses& addr, TasSharedState* s) {
    g_state = s;
    g_frameAtInstall = s->frame_count;
    levelcontext::Init(s, (uint32_t)(uintptr_t)addr.level_path_ptr);
    s->game_in_game = 0;
    g_launchHook = CreateMidHook<OnLaunch>(addr.launch_site);
    g_stopHook = CreateMidHook<OnStop>(addr.stop_site);
    g_pumpHook = CreateMidHook<OnPump>(addr.pump_site);
    const bool ok = g_launchHook && g_stopHook && g_pumpHook;
    Log(ok ? std::format("Lifecycle: hooked launch {:p} (EXE+0x25BD7), stop {:p} (SG+0x1408F0), pump {:p} (EXE+0x55920)",
                         (void*)addr.launch_site, (void*)addr.stop_site, (void*)addr.pump_site)
           : std::string("Lifecycle: hook installation FAILED"));
    return ok;
}

inline void Uninstall() {
    g_pumpHook = {};
    owner::Uninstall();
    g_stopHook = {};
    g_launchHook = {};
    g_state = nullptr;
}

}

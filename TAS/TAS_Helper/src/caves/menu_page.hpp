#pragma once
#include "../shared_state.hpp"
#include <cstring>

namespace menustate {

inline char g_changedName[TAS_MENU_SCREEN_MAX] = {};
inline volatile uint32_t g_pageGen = 0;
inline uint32_t g_snapGen = 0;
inline char g_screen[TAS_MENU_SCREEN_MAX] = {};

static bool AdoptPendingPage() {
    const uint32_t gen = g_pageGen;
    if (gen == g_snapGen) return false;
    g_snapGen = gen;
    memcpy(g_screen, g_changedName, sizeof g_screen);
    return true;
}

static uint32_t ValidateScreen(const char* screen) {
    if (!g_screen[0]) return TAS_MENU_RESULT_NO_MENU;
    if (screen[0] && strncmp(screen, g_screen, TAS_MENU_SCREEN_MAX) != 0)
        return TAS_MENU_RESULT_STALE_PAGE;
    return TAS_MENU_RESULT_OK;
}

}

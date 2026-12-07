#pragma once
#include <cstdint>

struct InputGateInputs {
    uint32_t mode;
    bool cont_suppress;
    bool injecting;
    bool game_paused;
    bool is_escape;
    bool is_tas_key;
    bool is_release;
};

inline thread_local uint32_t g_tasInjectionDepth = 0;

inline bool IsTasInjectionThread() {
    return g_tasInjectionDepth != 0;
}

inline constexpr uint32_t INPUT_GATE_PAUSE_MS = 250;

inline bool IsMenuPause(uint32_t cycle_age_ms, bool menu_seen, uint64_t menu_age_ms) {
    return cycle_age_ms > INPUT_GATE_PAUSE_MS && menu_seen && menu_age_ms <= INPUT_GATE_PAUSE_MS;
}

inline constexpr uint32_t INPUT_GATE_MODE_OFF = 0;
inline constexpr uint32_t INPUT_GATE_MODE_REC = 1;
inline constexpr uint32_t INPUT_GATE_MODE_PLAY = 2;

inline bool IsTasVirtualKey(uint32_t vk) {
    switch (vk) {
        case 0x25: case 0x26: case 0x27: case 0x28:
        case 0x10: case 0x11:
            return true;
        default:
            return false;
    }
}

inline bool ShouldBlockRealInput(const InputGateInputs& in) {
    if (in.injecting) return false;
    if (in.is_escape) return false;
    if (in.is_release && !in.is_tas_key) return false;

    if (in.cont_suppress) return true;

    if (in.mode == INPUT_GATE_MODE_PLAY && !in.game_paused) return true;
    if (in.mode == INPUT_GATE_MODE_REC && !in.is_tas_key && !in.game_paused) return true;

    return false;
}

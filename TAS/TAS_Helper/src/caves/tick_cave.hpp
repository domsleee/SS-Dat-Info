#pragma once
#include "../stdafx.h"
#include "../log.hpp"
#include "../shared_state.hpp"
#include "../gate_alignment.hpp"
#include "../game_addresses.hpp"
#include "../fpu_safe_hook.hpp"

inline TasSharedState* g_tickCaveState = nullptr;
static SafetyHookMid tickCaveHook{};

inline float g_privateTickAdvance = 0.01f;

static constexpr uint32_t TICK_ADVANCE_OPERANDS[] = {
    0x25CE2, 0x25D8B, 0x25DB4, 0x25E2D,
};

static constexpr uint32_t RESULTS_TIMER_OPERAND = 0x25E2D;
inline float g_resultsTimerFrameAdvance = 0.0f;

static LONG TickAdvanceTarget(uint32_t rva) {
    return (LONG)(uintptr_t)(rva == RESULTS_TIMER_OPERAND ? &g_resultsTimerFrameAdvance
                                                          : &g_privateTickAdvance);
}

static constexpr uint32_t TICK_CAVE_PATCH_FIRST = 0x25C83;
static constexpr uint32_t TICK_CAVE_PATCH_END = 0x26005;

template <typename Patch>
static bool PatchTickCaveCode(uint8_t* exeBase, Patch patch) {
    void* span = exeBase + TICK_CAVE_PATCH_FIRST;
    const size_t len = TICK_CAVE_PATCH_END - TICK_CAVE_PATCH_FIRST;
    DWORD old = 0;
    if (!VirtualProtect(span, len, PAGE_EXECUTE_READWRITE, &old)) {
        Log(std::format("Tick cave: VirtualProtect on EXE+0x{:X}..0x{:X} FAILED (err={})",
                        TICK_CAVE_PATCH_FIRST, TICK_CAVE_PATCH_END, GetLastError()));
        return false;
    }
    patch();
    FlushInstructionCache(GetCurrentProcess(), span, len);
    VirtualProtect(span, len, old, &old);
    return true;
}

inline bool g_tickCaveRedirectApplied = false;
inline uint8_t* g_tickCaveExeBase = nullptr;
inline bool g_tickCaveClampApplied = false;

static constexpr float TICK_ADVANCE_DEFAULT = 0.01f;

static float g_nativeTickAdvance = TICK_ADVANCE_DEFAULT;

static constexpr int32_t TICK_CAVE_PER_FRAME_CAP = 512;

static constexpr int32_t NATIVE_GAME_CLAMP_AT_1X = 20;

inline bool g_spliceDrainPending = false;

inline uint32_t g_predictedGate = 0;

inline uint32_t LiveGate(const TasSharedState* s) {
    return g_predictedGate ? g_predictedGate : s->gate_index;
}

static bool ResumedFromFreeze(bool fast_forward) {
    static uint32_t s_lastRunMs = 0;
    uint32_t nowMs = GetTickCount();
    const uint32_t threshold = fast_forward ? 1500u : 250u;
    bool resumed_from_freeze =
        s_lastRunMs != 0 && (nowMs - s_lastRunMs) > threshold;
    s_lastRunMs = nowMs;
    return resumed_from_freeze;
}

static bool IsSpliceParked(TasSharedState* s) {
    bool splice_parked = false;
    if (s->continue_from_frame > 0 && s->mode == MODE_PLAY
        && s->gate_align_rec != 0 && s->cont_splice_approved == 0) {
        uint32_t park_at = GateAlignedSplicePos(
            s->continue_from_frame, LiveGate(s), s->gate_align_rec);
        splice_parked = s->playback_pos >= park_at;
    }
    return splice_parked;
}

static int32_t LimitTicksToSplice(TasSharedState* s, int32_t realTick) {
    uint32_t aligned_splice = GateAlignedSplicePos(
        s->continue_from_frame, LiveGate(s), s->gate_align_rec);
    if (s->continue_from_frame > 0 && s->mode == MODE_PLAY) {
        int32_t remaining = (int32_t)ContinueSpliceTickLimit(
            s->playback_pos, aligned_splice,
            s->gate_align_rec == 0 || s->cont_splice_approved != 0,
            s->gate_align_rec);
        if (realTick > remaining) realTick = remaining;
    }
    return realTick;
}

static void ChooseTickCount(SafetyHookContext& ctx, TasSharedState* s, int32_t owed,
                            int32_t realTick, bool catchup_drain, bool splice_parked) {
    if (catchup_drain) {
        g_privateTickAdvance = (float)owed * g_nativeTickAdvance;
        ctx.esi = 1;
    } else {
        if (realTick < 0) realTick = 0;
        if (realTick > TICK_CAVE_PER_FRAME_CAP) realTick = TICK_CAVE_PER_FRAME_CAP;

        if ((s->mode == MODE_OFF || s->playback_speed <= 1.0f) && realTick > NATIVE_GAME_CLAMP_AT_1X) {
            realTick = NATIVE_GAME_CLAMP_AT_1X;
        }

        if (splice_parked) realTick = 0;

        ctx.esi = (uintptr_t)realTick;
    }
}

static void ApplyPlaybackSpeed(TasSharedState* s, bool catchup_drain) {
    if (!catchup_drain) {
        if (s->mode != MODE_OFF && s->playback_speed > 0.0f && s->playback_speed != 1.0f) {
            g_privateTickAdvance = g_nativeTickAdvance / s->playback_speed;
        } else {
            g_privateTickAdvance = g_nativeTickAdvance;
        }
    }
}

static void PublishTickCount(SafetyHookContext& ctx) {
    if (auto* sp = g_tickCaveState) {
        uint32_t emitted = (uint32_t)ctx.esi;
        if (emitted > (uint32_t)TICK_CAVE_PER_FRAME_CAP) {
            emitted = (uint32_t)TICK_CAVE_PER_FRAME_CAP;
        }
        sp->tick_count += emitted;
    }
}

static void TickCave_Callback(SafetyHookContext& ctx) {
    auto* s = g_tickCaveState;
    if (s) {
        int32_t realTick = (int32_t)ctx.esi;

        const int32_t CATCHUP_THRESHOLD = 50;

        const bool fast_forward = s->mode == MODE_PLAY && s->playback_speed > 1.0f;
        bool resumed_from_freeze = ResumedFromFreeze(fast_forward);

        bool splice_parked = IsSpliceParked(s);

        bool catchup_drain =
            !splice_parked
            && ((realTick > CATCHUP_THRESHOLD
                    && (s->mode == MODE_OFF || s->playback_speed == 1.0f || resumed_from_freeze))
                || (g_spliceDrainPending && realTick > 1));
        g_spliceDrainPending = false;

        const int32_t owed = realTick;
        if (fast_forward && !catchup_drain && !splice_parked) {
            realTick = ScaleFastForwardTicks(realTick, s->playback_speed, TICK_CAVE_PER_FRAME_CAP);
        }
        realTick = LimitTicksToSplice(s, realTick);

        ChooseTickCount(ctx, s, owed, realTick, catchup_drain, splice_parked);

        ApplyPlaybackSpeed(s, catchup_drain);
    }

    PublishTickCount(ctx);
}

inline void UninstallTickCave();

bool InstallTickCave(GameAddresses& addr, TasSharedState* state) {
    if (!addr.tick_cave_site) {
        Log("Tick cave: hook site not resolved");
        return false;
    }

    auto* exeBase = (uint8_t*)addr.exe;
    g_nativeTickAdvance = *(float*)(exeBase + 0x6DB08);
    g_privateTickAdvance = g_nativeTickAdvance;
    Log(std::format("Tick cave: native tick advance constant = {}", g_nativeTickAdvance));

    static const uint8_t kFmulTickAdvance[6] = { 0xD8, 0x0D, 0x08, 0xDB, 0x46, 0x00 };
    for (uint32_t rva : TICK_ADVANCE_OPERANDS) {
        if (memcmp(exeBase + rva - 2, kFmulTickAdvance, sizeof(kFmulTickAdvance)) != 0) {
            Log(std::format("Tick cave: fmul at EXE+0x{:X} is not the expected instruction", rva - 2));
            return false;
        }
    }

    uint8_t* cmp_imm = exeBase + 0x25C83;
    uint32_t* mov_imm = (uint32_t*)(exeBase + 0x26001);
    const bool clampOk = *cmp_imm == 0x14 && *mov_imm == 0x14u;
    if (!clampOk) {
        Log(std::format("Tick cave: tick clamp bytes unexpected (cmp_imm=0x{:02X} mov_imm=0x{:X}); not patching",
                        *cmp_imm, *mov_imm));
    }

    g_tickCaveExeBase = exeBase;
    if (!PatchTickCaveCode(exeBase, [&] {
            for (uint32_t rva : TICK_ADVANCE_OPERANDS) {
                InterlockedExchange((volatile LONG*)(exeBase + rva), TickAdvanceTarget(rva));
            }
            g_tickCaveRedirectApplied = true;
            if (clampOk) {
                *cmp_imm = 0xFF;
                *mov_imm = (uint32_t)TICK_CAVE_PER_FRAME_CAP;
                g_tickCaveClampApplied = true;
            }
        })) {
        return false;
    }
    Log(std::format("Tick cave: {} in-game tick-advance readers redirected to DLL float at {:p}{}",
                    (int)(sizeof(TICK_ADVANCE_OPERANDS) / sizeof(uint32_t)), (void*)&g_privateTickAdvance,
                    clampOk ? std::format("; tick clamp 20 -> {}", TICK_CAVE_PER_FRAME_CAP) : ""));

    g_tickCaveState = state;

    Log(std::format("Tick cave: hooking tick override at {:p} (EXE+0x25C81)", (void*)addr.tick_cave_site));

    tickCaveHook = CreateMidHook<TickCave_Callback>(addr.tick_cave_site);

    if (!tickCaveHook) {
        Log("Tick cave: SafetyHook create_mid FAILED");
        UninstallTickCave();
        return false;
    }

    state->tick_cave_hooked = 1;
    Log("Tick cave: hook installed successfully");
    return true;
}

inline void UninstallTickCave() {
    tickCaveHook = {};
    if (!g_tickCaveExeBase) return;

    uint8_t* exeBase = g_tickCaveExeBase;
    PatchTickCaveCode(exeBase, [&] {
        if (g_tickCaveRedirectApplied) {
            const LONG original = (LONG)(uintptr_t)(exeBase + 0x6DB08);
            for (uint32_t rva : TICK_ADVANCE_OPERANDS) {
                InterlockedExchange((volatile LONG*)(exeBase + rva), original);
            }
            g_tickCaveRedirectApplied = false;
        }
        if (g_tickCaveClampApplied) {
            exeBase[0x25C83] = 0x14;
            *(uint32_t*)(exeBase + 0x26001) = 0x14u;
            g_tickCaveClampApplied = false;
        }
    });

    if (g_tickCaveState) g_tickCaveState->tick_cave_hooked = 0;
    g_tickCaveState = nullptr;
    Log("Tick cave: hook and all supporting patches removed");
}

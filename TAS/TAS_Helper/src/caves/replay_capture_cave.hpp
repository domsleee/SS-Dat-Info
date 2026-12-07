#pragma once
#include "../stdafx.h"
#include "../log.hpp"
#include "../shared_state.hpp"
#include "../game_addresses.hpp"
#include "../replay_capture_policy.hpp"
#include "../replay_identity.hpp"
#include "../menu_model.hpp"
#include "../safe_read.hpp"
#include "../fpu_safe_hook.hpp"

inline TasSharedState* g_replayState = nullptr;
inline GameAddresses* g_replayAddr = nullptr;
static SafetyHookMid replayCaptureHook{};

inline void UninstallReplayCapture() {
    replayCaptureHook = {};
    if (g_replayState) g_replayState->replay_capture_hooked = 0;
    g_replayState = nullptr;
    g_replayAddr = nullptr;
}

inline ReplayCaptureState g_capture;
inline uint32_t g_seenRejected[8] = {};
inline uint32_t g_seenRejectedCount = 0;

static bool RememberRejected(uint32_t ptr) {
    for (uint32_t i = 0; i < g_seenRejectedCount; i++) {
        if (g_seenRejected[i] == ptr) return false;
    }
    if (g_seenRejectedCount < 8) {
        g_seenRejected[g_seenRejectedCount++] = ptr;
    } else {
        g_seenRejected[ptr & 7u] = ptr;
    }
    return true;
}

inline void ResetReplayCapture(TasSharedState* s) {
    g_capture = ReplayCaptureState{};
    g_seenRejectedCount = 0;
    if (s) {
        s->replay_ptr = 0;
        s->player_ptr = 0;
    }
}

static uint32_t RawRead32(uint32_t address) {
    return address < 0x10000 ? 0u : *(const uint32_t*)(uintptr_t)address;
}

static ReplayOwnerKind ClassifyRecorderOwnerSafe(uint32_t recorder, uint32_t player_vtable,
                                                 ReplayIdentityTrace* trace) {
    __try {
        return ClassifyRecorderOwner(recorder, player_vtable, RawRead32, trace);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        if (trace) *trace = ReplayIdentityTrace{};
        return OWNER_UNREADABLE;
    }
}

static void __declspec(noinline) LogReplayDropped(TasSharedState* s, uint32_t newPtr,
                                                  ReplayOwnerKind kind) {
    char msg[TAS_LOG_ENTRY_SIZE];
    menumodel::TextWriter w{msg, sizeof msg};
    w.Put("replay-capture ecx=");
    w.PutHex(newPtr);
    w.Put(" now ");
    w.Put(ReplayOwnerKindName(kind));
    w.Put(" - DROPPED (address reused)");
    LogRing(s, LOG_DEBUG, w.Finish());
}

static void __declspec(noinline) LogReplayObserved(TasSharedState* s, uint32_t newPtr,
                                                   const ReplayIdentityTrace& trace,
                                                   ReplayOwnerKind kind, bool adopted) {
    char msg[TAS_LOG_ENTRY_SIZE];
    menumodel::TextWriter w{msg, sizeof msg};
    w.Put("replay-capture ecx=");
    w.PutHex(newPtr);
    w.Put(" owner=");
    w.PutHex(trace.owner);
    w.Put(" vt=");
    w.PutHex(trace.owner_vtable);
    w.Put(" ");
    w.Put(ReplayOwnerKindName(kind));
    w.Put(adopted
        ? ((s->mode == MODE_OFF) ? " adopted (idle)" : " adopted (MID-RUN re-creation)")
        : " ignored");
    LogRing(s, LOG_DEBUG, w.Finish());
}

static void ReplayCaptureCb(SafetyHookContext& ctx) {
    auto* s = g_replayState;
    auto* addr = g_replayAddr;
    if (!s || !addr) return;

    auto newPtr = (uint32_t)ctx.ecx;

    static uint32_t s_logged = 0;
    if (newPtr != 0 && newPtr == g_capture.cached) {
        const ReplayOwnerKind kind =
            ClassifyRecorderOwnerSafe(newPtr, addr->player_vtable, nullptr);
        if (ReplayCaptureRevalidate(kind == OWNER_HUMAN, g_capture)) {
            s->replay_ptr = 0;
            s->player_ptr = 0;
            if (++s_logged <= 60) {
                LogReplayDropped(s, newPtr, kind);
            }
        }
    } else if (newPtr != g_capture.cached) {
        ReplayIdentityTrace trace{};
        const ReplayOwnerKind kind =
            ClassifyRecorderOwnerSafe(newPtr, addr->player_vtable, &trace);
        const bool human = kind == OWNER_HUMAN;
        const uint32_t rejectedBefore = g_capture.rejected;
        const bool adopted = ReplayCaptureAdopt(newPtr, human, g_capture);
        if (adopted) {
            s->replay_ptr = newPtr;
            s->player_ptr = trace.owner;
        }
        const bool shouldLog = adopted || (g_capture.rejected != rejectedBefore && RememberRejected(newPtr));
        if (shouldLog && ++s_logged <= 60) {
            LogReplayObserved(s, newPtr, trace, kind, adopted);
        }
    }
}

bool InstallReplayCapture(GameAddresses& addr, TasSharedState* state) {
    if (!addr.replay_capture_site) {
        Log("Replay capture: hook site not resolved");
        return false;
    }
    if (!addr.player_vtable) {
        Log("Replay capture: Player vtable not resolved - cannot identify the human rider");
        return false;
    }

    g_replayState = state;
    g_replayAddr = &addr;
    ResetReplayCapture(state);
    Log(std::format("Replay capture: hooking at {:p} (SG+0x9E8F0), human = Player vtable {:#010x}",
                    (void*)addr.replay_capture_site, addr.player_vtable));

    replayCaptureHook = CreateIntegerMidHook<ReplayCaptureCb>(addr.replay_capture_site);

    if (!replayCaptureHook) {
        Log("Replay capture: SafetyHook create_mid FAILED");
        g_replayState = nullptr;
        g_replayAddr = nullptr;
        return false;
    }

    state->replay_capture_hooked = 1;
    Log("Replay capture: hook installed successfully");
    return true;
}

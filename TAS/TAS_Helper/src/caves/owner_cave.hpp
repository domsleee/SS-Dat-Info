#pragma once
#include "../shared_state.hpp"
#include "../owner_os_win32.hpp"
#include "cycle_cave.hpp"

namespace owner {

inline OwnerTracker g_tracker{owner_os::kWin32};

static void Publish(TasSharedState* s) {
    s->owner_pid = g_tracker.pid();
    s->owner_generation = g_tracker.generation();
}

static void AbortForGoneOwner(TasSharedState* s) {
    LogRing(s, LOG_ERROR, "The controller driving the TAS exited: stopped the TAS");
    ApplyStopTransition(s, false);
    InterlockedExchange((volatile LONG*)&s->command, CMD_IDLE);
}

static void HandleRequest(TasSharedState* s) {
    const uint32_t seq = s->owner_request_seq;
    if (seq == s->owner_ack_seq) return;
    MemoryBarrier();
    const uint32_t kind = s->owner_request_kind;
    const uint32_t pid = s->owner_request_pid;
    const uint64_t created =
        ((uint64_t)s->owner_request_created_hi << 32) | s->owner_request_created_lo;
    MemoryBarrier();
    if (s->owner_request_seq != seq) return;
    const uint32_t result = g_tracker.Handle(kind, pid, created);
    if (result == OWNER_RESULT_RELEASED) s->cont_suppress_input = 0;
    s->owner_result = result;
    Publish(s);
    InterlockedExchange((volatile LONG*)&s->owner_ack_seq, (LONG)seq);
}

inline void Process(TasSharedState* s) {
    if (g_tracker.OwnerGone()) {
        AbortForGoneOwner(s);
        Publish(s);
    }
    HandleRequest(s);
    if (s->cont_suppress_input && g_tracker.pid() == 0) {
        s->cont_suppress_input = 0;
        LogRing(s, LOG_WARN, "Cleared a live-input block that no controller owns");
    }
}

inline void Uninstall() { g_tracker.Drop(); }

}

#pragma once
#include <intrin.h>
#include "../stdafx.h"
#include "../log.hpp"
#include "../gate_alignment.hpp"
#include "../injection_stamp.hpp"
#include "../held_keys.hpp"
#include "../input_gate.hpp"
#include "../shared_state.hpp"
#include "../game_addresses.hpp"
#include "../renderer_info.hpp"
#include "../rider_identity.hpp"
#include "../safe_read.hpp"
#include "f5_restart_cave.hpp"
#include "../fpu_safe_hook.hpp"
#include "../crash_report.hpp"
#include "tick_cave.hpp"

inline TasSharedState* g_cycleCaveState = nullptr;
inline GameAddresses* g_cycleCaveAddr = nullptr;
static SafetyHookMid cycleCaveHook{};

inline void UninstallCycleCave() {
    cycleCaveHook = {};
    if (g_cycleCaveState) g_cycleCaveState->cycle_cave_hooked = 0;
    g_cycleCaveState = nullptr;
    g_cycleCaveAddr = nullptr;
}

typedef void(__thiscall* BB3B10Fn)(void* thisPtr, uint32_t keyIndex, uint32_t pressed,
                                    uint32_t unk, uint32_t arg4);

static inline uint32_t GetKeyboardObject(GameAddresses* addr) {
    __try {
        uint32_t root = *(uint32_t*)addr->player_base;
        if (root < 0x10000) return 0;
        return *(uint32_t*)(uintptr_t)(root + GameAddresses::KEYBOARD_OBJ_OFFSET);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

static inline uint32_t GetDIBuffer(uint32_t kbobj) {
    return SafeRead32(kbobj + GameAddresses::DI_BUFFER_PTR_OFFSET);
}

static inline uint32_t ExeBase() {
    if (g_cycleCaveAddr && g_cycleCaveAddr->exe) {
        return (uint32_t)(uintptr_t)g_cycleCaveAddr->exe;
    }
    static const uint32_t exe = (uint32_t)(uintptr_t)GetModuleHandleA(nullptr);
    return exe;
}

static uint32_t ObserverObject(uint32_t exe) {
    __try {
        uint32_t p = *(uint32_t*)(uintptr_t)(exe + GameAddresses::APP_STATE_PTR_RVA);
        if (p < 0x10000) return 0;
        p = *(uint32_t*)(uintptr_t)(p + GameAddresses::APP_GAME_OFFSET);
        if (p < 0x10000) return 0;
        return *(uint32_t*)(uintptr_t)(p + GameAddresses::GAME_KEYBOARD_OBSERVER_OFFSET);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

static uint32_t ObserverObject() {
    return ObserverObject(ExeBase());
}

static volatile uint8_t* ObserverHeldPtr(uint32_t exe) {
    __try {
        uint32_t p = *(uint32_t*)(uintptr_t)(exe + GameAddresses::APP_STATE_PTR_RVA);
        if (p < 0x10000) return nullptr;
        p = *(uint32_t*)(uintptr_t)(p + GameAddresses::APP_GAME_OFFSET);
        if (p < 0x10000) return nullptr;
        p = *(uint32_t*)(uintptr_t)(p + GameAddresses::GAME_KEYBOARD_OBSERVER_OFFSET);
        if (p < 0x10000) return nullptr;
        uint32_t held = *(uint32_t*)(uintptr_t)(p + GameAddresses::OBSERVER_HELD_PTR_OFFSET);
        return held >= 0x10000 ? (volatile uint8_t*)(uintptr_t)held : nullptr;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return nullptr;
    }
}

template <typename Op>
static bool WithHeld(Op op, uint32_t exe = 0) {
    const uint32_t base = exe ? exe : ExeBase();
    __try {
        uint32_t p = *(uint32_t*)(uintptr_t)(base + GameAddresses::APP_STATE_PTR_RVA);
        if (p < 0x10000) return false;
        p = *(uint32_t*)(uintptr_t)(p + GameAddresses::APP_GAME_OFFSET);
        if (p < 0x10000) return false;
        p = *(uint32_t*)(uintptr_t)(p + GameAddresses::GAME_KEYBOARD_OBSERVER_OFFSET);
        if (p < 0x10000) return false;
        uint32_t held_addr = *(uint32_t*)(uintptr_t)(p + GameAddresses::OBSERVER_HELD_PTR_OFFSET);
        if (held_addr < 0x10000) return false;
        op((volatile uint8_t*)(uintptr_t)held_addr);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

static bool WritePlayInputs(uint32_t kbobj, uint32_t exe, uint8_t mask, bool writeHeld,
                            bool* heldOk) {
    bool ok = true;
    __try {
        uint32_t buffer = *(uint32_t*)(uintptr_t)(kbobj + GameAddresses::DI_BUFFER_PTR_OFFSET);
        if (buffer >= 0x10000) {
            auto* buf = (uint8_t*)(uintptr_t)buffer;
            buf[GameAddresses::KEY_LEFT]   = (mask & INPUT_LEFT)  ? 0x01 : 0x00;
            buf[GameAddresses::KEY_RIGHT]  = (mask & INPUT_RIGHT) ? 0x01 : 0x00;
            buf[GameAddresses::KEY_UP]     = (mask & INPUT_UP)    ? 0x01 : 0x00;
            buf[GameAddresses::KEY_DOWN]   = (mask & INPUT_DOWN)  ? 0x01 : 0x00;
            buf[GameAddresses::KEY_JUMP]   = (mask & INPUT_JUMP)  ? 0x01 : 0x00;
            buf[GameAddresses::KEY_JUMP2]  = (mask & INPUT_JUMP)  ? 0x01 : 0x00;
            buf[GameAddresses::KEY_SHIFT]  = (mask & INPUT_SHIFT) ? 0x01 : 0x00;
            buf[GameAddresses::KEY_SHIFT2] = (mask & INPUT_SHIFT) ? 0x01 : 0x00;
        }
        if (writeHeld) {
            uint32_t p = *(uint32_t*)(uintptr_t)(exe + GameAddresses::APP_STATE_PTR_RVA);
            if (p < 0x10000) {
                ok = false;
            } else {
                p = *(uint32_t*)(uintptr_t)(p + GameAddresses::APP_GAME_OFFSET);
                if (p < 0x10000) {
                    ok = false;
                } else {
                    p = *(uint32_t*)(uintptr_t)(p + GameAddresses::GAME_KEYBOARD_OBSERVER_OFFSET);
                    if (p < 0x10000) {
                        ok = false;
                    } else {
                        uint32_t held_addr = *(uint32_t*)(uintptr_t)(p + GameAddresses::OBSERVER_HELD_PTR_OFFSET);
                        if (held_addr < 0x10000) {
                            ok = false;
                        } else {
                            heldkeys::Write((volatile uint8_t*)(uintptr_t)held_addr, mask);
                        }
                    }
                }
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        ok = false;
    }
    if (heldOk) *heldOk = ok;
    return ok;
}

static bool FlushObserverQueue() {
    const uint32_t observer = ObserverObject();
    const uint32_t vtable = SafeRead32(observer);
    if (!observer || vtable != ExeBase() + GameAddresses::OBSERVER_VTABLE_RVA) return false;
    const uint32_t flush = SafeRead32(vtable + GameAddresses::OBSERVER_FLUSH_SLOT);
    if (flush != ExeBase() + GameAddresses::OBSERVER_FLUSH_RVA) return false;
    crash::ScopedGameCall call(TAS_GAME_CALL_OBSERVER_FLUSH);
    ((void(__fastcall*)(uint32_t, uint32_t))(uintptr_t)flush)(observer, 0);
    return true;
}

static void WriteDIBufferReal(uint32_t buffer, uint8_t mask) {
    if (!buffer) return;
    __try {
        heldkeys::WriteReal((uint8_t*)buffer, mask);
    } __except (EXCEPTION_EXECUTE_HANDLER) {}
}

static bool GameHasFocus() {
    DWORD pid = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &pid);
    return pid == GetCurrentProcessId();
}

static uint8_t SampleGAKS() {
    uint8_t mask = 0;
    if (GetAsyncKeyState(VK_LEFT) & 0x8000)    mask |= INPUT_LEFT;
    if (GetAsyncKeyState(VK_RIGHT) & 0x8000)   mask |= INPUT_RIGHT;
    if (GetAsyncKeyState(VK_UP) & 0x8000)       mask |= INPUT_UP;
    if (GetAsyncKeyState(VK_DOWN) & 0x8000)     mask |= INPUT_DOWN;
    if (GetAsyncKeyState(VK_CONTROL) & 0x8000)  mask |= INPUT_JUMP;
    if (GetAsyncKeyState(VK_SHIFT) & 0x8000)    mask |= INPUT_SHIFT;
    return mask;
}

static void WriteDIBuffer(uint32_t buffer, uint8_t mask) {
    if (!buffer) return;
    __try {
        auto buf = (uint8_t*)buffer;
        buf[GameAddresses::KEY_LEFT]   = (mask & INPUT_LEFT)  ? 0x01 : 0x00;
        buf[GameAddresses::KEY_RIGHT]  = (mask & INPUT_RIGHT) ? 0x01 : 0x00;
        buf[GameAddresses::KEY_UP]     = (mask & INPUT_UP)    ? 0x01 : 0x00;
        buf[GameAddresses::KEY_DOWN]   = (mask & INPUT_DOWN)  ? 0x01 : 0x00;
        buf[GameAddresses::KEY_JUMP]   = (mask & INPUT_JUMP)  ? 0x01 : 0x00;
        buf[GameAddresses::KEY_JUMP2]  = (mask & INPUT_JUMP)  ? 0x01 : 0x00;
        buf[GameAddresses::KEY_SHIFT]  = (mask & INPUT_SHIFT) ? 0x01 : 0x00;
        buf[GameAddresses::KEY_SHIFT2] = (mask & INPUT_SHIFT) ? 0x01 : 0x00;
    } __except(EXCEPTION_EXECUTE_HANDLER) {}
}

inline volatile uint32_t g_lastCycleMs = 0;

static uint8_t g_prevMask = 0;

static uint8_t g_ownedBits = 0;

static bool g_recReconcile = false;

static uint8_t g_observedHeld[TAS_MAX_TICKS];
static uint8_t g_observedSeen[TAS_MAX_TICKS];
static uint8_t g_convertScratch[TAS_MAX_TICKS];

inline volatile uint32_t g_execMode = MODE_OFF;
inline volatile uint32_t g_execTick = 0xFFFFFFFFu;

static void CallBB3B10OnTransitions(TasSharedState* s, GameAddresses* addr,
                                     uint32_t kbobj, uint8_t mask, uint8_t transitions) {
    if (!transitions || !kbobj) return;

    auto bb3b10 = (BB3B10Fn)(addr->bb3b10);
    void* thisPtr = (void*)(kbobj + GameAddresses::BB3B10_THIS_OFFSET);

    KernelTime t = { 0, 0 };
    if (s->test_arg4_override) {
        t.hi = s->test_arg4_override;
        s->arg4_source = ARG4_SOURCE_OVERRIDE;
    } else {
        {
            crash::ScopedGameCall call(TAS_GAME_CALL_TIME_CURRENT);
            addr->time_current(&t, nullptr);
        }
        InjectionStamp(t.hi, &t.lo, &t.hi);
        s->arg4_source = ARG4_SOURCE_TIME_CURRENT;
    }

    struct ScopedInjection {
        ScopedInjection() { ++g_tasInjectionDepth; }
        ~ScopedInjection() { --g_tasInjectionDepth; }
    };
    {
        ScopedInjection scope;
        for (const auto& k : heldkeys::kRealKeys) {
            if (transitions & k.bit) bb3b10(thisPtr, k.code, (mask & k.bit) ? 1 : 0, t.lo, t.hi);
        }
    }

    s->bb3b10_call_count++;
}

static void StorePlayerCoords(TasSharedState* s, uint32_t index, bool isRec,
                              bool hasPos, const uint32_t raw[3]) {
    if (!s->player_ptr || !hasPos) {
        s->capture_ok = 0;
        return;
    }

    if (index < TAS_MAX_TICKS) {
        memcpy(isRec ? s->rec_coords[index] : s->play_coords[index], raw, sizeof(uint32_t) * 3);

        if (s->capture_ok && s->gate_index == 0 && index > 0) {
            const uint32_t* z = isRec ? (const uint32_t*)&s->rec_coords[0][0]
                                      : (const uint32_t*)&s->play_coords[0][0];
            if (raw[0] != z[0] || raw[1] != z[1] || raw[2] != z[2]) {
                s->gate_index = index;
                if (g_predictedGate && index != g_predictedGate) {
                    LogRing(s, LOG_ERROR, "Observed gate differs from the countdown's prediction");
                    s->capture_ok = 0;
                }
            }
        }
    }
}

static uint8_t ClearTasInputState(GameAddresses* addr) {
    const uint8_t held = g_prevMask | g_ownedBits;
    g_prevMask = 0;
    g_ownedBits = 0;
    if (!held) return 0;
    uint32_t kbobj = GetKeyboardObject(addr);
    if (!kbobj) return held;
    WriteDIBuffer(GetDIBuffer(kbobj), 0);
    return held;
}

static void ClearHeldCode(uint32_t code) {
    if (code < 256) WithHeld([=](volatile uint8_t* held) { held[code] = 0; });
}

static void ReleaseTasInput(TasSharedState* s, GameAddresses* addr) {
    (void)s;
    const uint8_t held = ClearTasInputState(addr);
    if (!held) return;
    FlushObserverQueue();
    WithHeld([=](volatile uint8_t* keys) { heldkeys::Clear(keys, held); });
}

static inline void ClearGateAlign(TasSharedState* s) {
    s->gate_align_rec = 0;
    g_predictedGate = 0;
    s->cont_splice_approved = 0;
}

static volatile uint32_t g_cyclePendingLog = 0;
static volatile uint32_t g_cycleLogParam = 0;

inline volatile LONG g_refreshStamps = 0;
static constexpr LONG REFRESH_STAMP_TICKS = 100;

static volatile uint32_t g_contArmed = 0;

static void ApplyStopTransition(TasSharedState* s, bool protectRestart) {
    const bool wasFast = s->mode != MODE_OFF && s->playback_speed > 1.0f;
    s->cont_suppress_input = protectRestart ? 1u : 0u;
    s->mode = MODE_OFF;
    if (s->restart_state == 1) {
        f5restart::Cancel();
        s->restart_state = 0;
    }
    ReleaseTasInput(s, g_cycleCaveAddr);
    s->playback_pos = 0;
    s->continue_from_frame = 0;
    g_contArmed = 0;
    ClearGateAlign(s);
    if (wasFast) g_spliceDrainPending = true;
    g_cyclePendingLog = 3;
}

static bool TryProcessStopCommand(TasSharedState* s) {
    const uint32_t peek = *(volatile uint32_t*)&s->command;
    if (peek != CMD_STOP && peek != CMD_STOP_FOR_RESTART) return false;
    const LONG cmd = InterlockedCompareExchange((volatile LONG*)&s->command, CMD_IDLE, CMD_IDLE);
    if (cmd != CMD_STOP && cmd != CMD_STOP_FOR_RESTART) return false;
    ApplyStopTransition(s, cmd == CMD_STOP_FOR_RESTART);
    InterlockedCompareExchange((volatile LONG*)&s->command, CMD_IDLE, cmd);
    return true;
}

static void ResetArmCounters(TasSharedState* s) {
    s->playback_pos = 0;
    g_prevMask = 0;
    s->bb3b10_call_count = 0;
    s->handler_block_count = 0;
    s->bb3b10_block_count = 0;
}

static void ArmRec(TasSharedState* s) {
    s->recorded_count = 0;
    ResetArmCounters(s);
    s->input_model = TAS_INPUT_MODEL_HELD;
    g_recReconcile = false;
    s->segment_count = 1;
    s->segment_start_frame = 0;
    memset(s->segment_boundaries, 0, sizeof(s->segment_boundaries));
    s->segment_boundaries[0].frame = 0;
    s->mode = MODE_REC;
    g_contArmed = 0;
    ClearGateAlign(s);
    g_cyclePendingLog = 1;
}

static void ResetObservedHeld(const TasSharedState* s) {
    if (s->input_model != TAS_INPUT_MODEL_HELD) {
        memset(g_observedSeen, 0, sizeof(g_observedSeen));
    }
}

static void ArmPlay(TasSharedState* s) {
    g_cycleLogParam = s->recorded_count;
    ResetArmCounters(s);
    ResetObservedHeld(s);

    s->continue_from_frame = 0;
    g_contArmed = 0;

    s->mode = MODE_PLAY;
    g_cyclePendingLog = 2;
}

static void RefuseArmContinue(TasSharedState* s, const char* reason) {
    LogRing(s, LOG_ERROR, reason);
    s->mode = MODE_OFF;
    s->playback_pos = 0;
    s->continue_from_frame = 0;
    g_contArmed = 0;
    ClearGateAlign(s);
    g_cyclePendingLog = 3;
}

static void ArmContinue(TasSharedState* s) {
    const uint32_t maxFrame = s->recorded_count < TAS_MAX_TICKS ? s->recorded_count : TAS_MAX_TICKS;
    if (s->continue_from_frame == 0 || s->continue_from_frame > maxFrame) {
        RefuseArmContinue(s, "ARM_CONTINUE: invalid splice point");
        return;
    }
    if (s->mode != MODE_OFF) {
        RefuseArmContinue(s,
            "ARM_CONTINUE: refused — game is REC/PLAY; CONT requires a fresh restart first");
        return;
    }
    g_cycleLogParam = s->continue_from_frame;
    ResetArmCounters(s);
    ResetObservedHeld(s);
    s->mode = MODE_PLAY;
    g_contArmed = 1;
    s->cont_splice_approved = 0;
    g_cyclePendingLog = 5;
}

static void BeginRestart(TasSharedState* s) {
    if (s->mode != MODE_OFF) {
        ApplyStopTransition(s, s->cont_suppress_input != 0);
    }
    f5restart::Cancel();
    f5restart::Request();
    s->restart_state = 1;
    ClearGateAlign(s);
    g_cyclePendingLog = 7;
}

static bool TryProcessRestartCommand(TasSharedState* s) {
    if (*(volatile uint32_t*)&s->command != CMD_RESTART) return false;
    const LONG cmd = InterlockedCompareExchange((volatile LONG*)&s->command, CMD_IDLE, CMD_IDLE);
    if (cmd != CMD_RESTART) return false;
    BeginRestart(s);
    InterlockedCompareExchange((volatile LONG*)&s->command, CMD_IDLE, cmd);
    return true;
}

static void TryProcessTestFault(TasSharedState* s) {
    if (s->command != CMD_TEST_FAULT) return;
    crash::ScopedGameCall call(TAS_GAME_CALL_TEST_FAULT);
    if (g_cycleCaveAddr) {
        g_cycleCaveAddr->time_current(nullptr, nullptr);
    }
    *(volatile uint32_t*)nullptr = 0;
}

static void ProcessFrozenCommands(TasSharedState* s) {
    TryProcessTestFault(s);
    if (!TryProcessStopCommand(s) && s->game_in_game) TryProcessRestartCommand(s);
}

static void ProcessCommand(TasSharedState* s) {
    if (*(volatile uint32_t*)&s->command == CMD_IDLE) return;
    uint32_t cmd = (uint32_t)InterlockedCompareExchange(
        (volatile LONG*)&s->command, CMD_IDLE, CMD_IDLE);
    if (cmd == CMD_IDLE) return;
    if (cmd == CMD_STOP || cmd == CMD_STOP_FOR_RESTART) {
        TryProcessStopCommand(s);
        return;
    }
    if (cmd == CMD_RESTART) {
        TryProcessRestartCommand(s);
        return;
    }
    if (cmd == CMD_TEST_FAULT) return;

    const bool arm = cmd == CMD_ARM_PLAY || cmd == CMD_ARM_CONTINUE || cmd == CMD_ARM_REC;
    if (arm) {
        ReleaseTasInput(s, g_cycleCaveAddr);
    }

    switch (cmd) {
        case CMD_ARM_REC:      ArmRec(s);       break;
        case CMD_ARM_PLAY:     ArmPlay(s);      break;
        case CMD_ARM_CONTINUE: ArmContinue(s);  break;
    }

    if (arm) {
        g_predictedGate = 0;
        s->gate_index = 0;
        s->capture_ok = 1;
        s->arm_generation++;
    }

    InterlockedCompareExchange((volatile LONG*)&s->command, CMD_IDLE, (LONG)cmd);
}

static void FlushPendingLog() {
    uint32_t log = g_cyclePendingLog;
    if (!log) return;
    g_cyclePendingLog = 0;
    uint32_t param = g_cycleLogParam;
    switch (log) {
        case 1: Log("Cycle cave: entering REC mode"); break;
        case 2: Log(std::format("Cycle cave: entering PLAY mode ({} ticks recorded)", param)); break;
        case 3: Log("Cycle cave: stopped"); break;
        case 4: Log(std::format("Cycle cave: playback complete at frame {}", param)); break;
        case 5: Log(std::format("Cycle cave: continue record (PLAY until frame {})", param)); break;
        case 6: Log(std::format("Cycle cave: spliced to REC at frame {}", param)); break;
        case 7: Log("Cycle cave: in-process F5 restart initiated"); break;
        case 8: Log("Cycle cave: restart complete (the game rebuilt the level)"); break;
    }
}

static void CompleteContinueSplice(TasSharedState* s) {
    uint32_t aligned_splice = GateAlignedSplicePos(
        s->continue_from_frame, LiveGate(s), s->gate_align_rec);
    if (g_contArmed && s->continue_from_frame > 0
            && s->playback_pos >= aligned_splice
            && (s->gate_align_rec == 0 || s->cont_splice_approved != 0)) {
        uint32_t rec_splice = s->continue_from_frame;
        s->recorded_count = rec_splice;
        if (s->input_model != TAS_INPUT_MODEL_HELD && rec_splice <= TAS_MAX_TICKS) {
            const uint32_t off = heldkeys::ConvertInjectedPrefix(
                (uint8_t*)s->input_log, g_observedHeld, g_observedSeen, rec_splice,
                g_convertScratch);
            if (off) LogRing(s, LOG_WARN, "CONT: the replayed prefix held keys its simulation did not");
            s->input_model = TAS_INPUT_MODEL_HELD;
        }
        g_recReconcile = true;
        s->cont_suppress_input = 0;
        if (s->cont_resume_speed > 0.0f) {
            s->playback_speed = s->cont_resume_speed;
        }

        uint32_t segIdx = s->segment_count;
        if (segIdx < TAS_MAX_SEGMENTS) {
            s->segment_boundaries[segIdx].frame = rec_splice;
            s->segment_count = segIdx + 1;
        }
        s->segment_start_frame = rec_splice;

        s->mode = MODE_REC;
        s->continue_from_frame = 0;
        g_contArmed = 0;
        g_predictedGate = 0;
        s->cont_splice_approved = 0;
        g_spliceDrainPending = true;
        g_cycleLogParam = rec_splice;
        g_cyclePendingLog = 6;
    }
}

static void PublishLivePosition(TasSharedState* s, bool hasPos, const uint32_t raw[3]) {
    if (!hasPos) return;
    float p[3];
    memcpy(p, raw, sizeof p);
    s->velocity_x = p[0] - s->player_x;
    s->velocity_y = p[1] - s->player_y;
    s->velocity_z = p[2] - s->player_z;
    s->player_x = p[0];
    s->player_y = p[1];
    s->player_z = p[2];
}

static void StepInProcessRestart(TasSharedState* s) {
    if (s->restart_state == 1 && f5restart::Step()) {
        s->restart_state = 2;
        g_cyclePendingLog = 8;
    }
}

static void StopForLeftRace(TasSharedState* s) {
    if (s->mode != MODE_OFF) {
        ApplyStopTransition(s, false);
        LogRing(s, LOG_WARN, "TAS stopped: the race was left");
    }
    if (s->restart_state == 1) {
        f5restart::Cancel();
        s->restart_state = 0;
    }
    InterlockedExchange((volatile LONG*)&s->command, CMD_IDLE);
    s->cont_suppress_input = 0;
}

static void RecTick(TasSharedState* s, GameAddresses* addr, uint32_t kbobj, uint32_t exe,
                    bool hasPos, const uint32_t rawPos[3]) {
    uint32_t index = s->recorded_count;
    if (index >= TAS_MAX_TICKS) {
        LogRing(s, LOG_WARN, "REC stopped: recording buffer full (TAS_MAX_TICKS)");
        s->mode = MODE_OFF;
        ClearGateAlign(s);
        ReleaseTasInput(s, addr);
        g_cyclePendingLog = 3;
        return;
    }

    if (g_recReconcile) {
        g_recReconcile = false;
        if (!FlushObserverQueue()) {
            LogRing(s, LOG_WARN, "REC start: could not flush the keyboard observer's queue");
        }
        const uint8_t physical = GameHasFocus() ? SampleGAKS() : (uint8_t)0;
        WithHeld([=](volatile uint8_t* held) { heldkeys::WriteReal(held, physical); }, exe);
        WriteDIBufferReal(GetDIBuffer(kbobj), physical);
        g_prevMask = 0;
        g_ownedBits = 0;
    }
    g_execMode = MODE_REC;
    g_execTick = index;
    uint8_t mask = 0;
    if (!WithHeld([&](volatile uint8_t* held) { mask = heldkeys::MaskOf(held); }, exe)) {
        LogRing(s, LOG_ERROR, "REC could not read the keyboard observer's held keys");
        s->capture_ok = 0;
    }
    s->input_log[index] = mask;

    StorePlayerCoords(s, index, true, hasPos, rawPos);

    _ReadWriteBarrier();
    *(volatile uint32_t*)&s->recorded_count = index + 1;
}

static bool ReadCountdownTicks(uint32_t player, uint32_t* ticks) {
    if (!player) return false;
    __try {
        const uint32_t countdown = *(uint32_t*)(player + GameAddresses::PLAYER_COUNTDOWN_OFFSET);
        if (countdown < 0x10000) return false;
        const float t = *(float*)countdown;
        if (!(t >= 0.0f && t < 1000.0f)) return false;
        *ticks = (uint32_t)(t * 100.0f + 0.5f);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

static void PlayTick(TasSharedState* s, GameAddresses* addr, uint32_t kbobj, uint32_t exe,
                     bool hasPos, const uint32_t rawPos[3]) {
    uint32_t pos = s->playback_pos;

    uint32_t countdown = 0;
    if (s->gate_align_rec > 0 && pos == 0 && ReadCountdownTicks(s->player_ptr, &countdown)) {
        g_predictedGate = PredictedGate(pos, countdown);
    }
    const uint32_t live_gate = LiveGate(s);

    const uint32_t rec_count =
        s->recorded_count < TAS_MAX_TICKS ? s->recorded_count : TAS_MAX_TICKS;
    uint32_t play_end = rec_count;
    if (s->gate_align_rec > 0 && live_gate > 0 && rec_count > s->gate_align_rec) {
        play_end = live_gate + (rec_count - s->gate_align_rec);
    }
    if (pos >= play_end) {
        const bool wasFast = s->playback_speed > 1.0f;
        s->mode = MODE_OFF;
        s->continue_from_frame = 0;
        ClearGateAlign(s);
        ReleaseTasInput(s, addr);
        g_contArmed = 0;
        if (wasFast) g_spliceDrainPending = true;
        g_cycleLogParam = pos;
        g_cyclePendingLog = 4;
        return;
    }

    uint32_t src = pos;
    if (s->gate_align_rec > 0) {
        src = GateAlignedInputSource(pos, live_gate, s->gate_align_rec, rec_count);
    }
    g_execMode = MODE_PLAY;
    g_execTick = pos;
    const bool valid = src != GATE_ALIGN_INVALID_SOURCE;
    uint8_t mask = valid ? s->input_log[src] : (uint8_t)0;

    if (s->input_model == TAS_INPUT_MODEL_HELD) {
        bool heldOk = false;
        WritePlayInputs(kbobj, exe, mask, true, &heldOk);
        if (!heldOk) s->capture_ok = 0;
    } else {
        WritePlayInputs(kbobj, exe, mask, false, nullptr);
        uint8_t observed = 0;
        if (valid && src < TAS_MAX_TICKS &&
            WithHeld([&](volatile uint8_t* held) { observed = heldkeys::MaskOf(held); }, exe)) {
            g_observedHeld[src] = observed;
            g_observedSeen[src] = 1;
        }
        uint8_t transitions = mask ^ g_prevMask;
        if (transitions) {
            CallBB3B10OnTransitions(s, addr, kbobj, mask, transitions);
        }
    }

    g_prevMask = mask;
    g_ownedBits |= mask;

    StorePlayerCoords(s, pos, false, hasPos, rawPos);

    _ReadWriteBarrier();
    *(volatile uint32_t*)&s->playback_pos = pos + 1;

    CompleteContinueSplice(s);
}

static void StepResultsTimer(uint32_t exe) {
    using GA = GameAddresses;
    __try {
        const uint32_t app = *(uint32_t*)(uintptr_t)(exe + GA::APP_STATE_PTR_RVA);
        if (app < 0x10000) return;
        const uint32_t game = *(uint32_t*)(uintptr_t)(app + GA::APP_STRUCTURE_GAME_OFFSET);
        if (game < 0x10000 || *(uint32_t*)(uintptr_t)game != exe + GA::STRUCTURE_GAME_VTABLE_RVA) return;
        const uint32_t race = *(uint32_t*)(uintptr_t)(game + GA::GAME_RACE_STATE_OFFSET);
        if (race < 0x10000 || !*(uint8_t*)(uintptr_t)(race + GA::RACE_STATE_FINISHED_OFFSET)) return;
        const uint32_t supreme = *(uint32_t*)(uintptr_t)(app + GA::APP_SUPREME_OFFSET);
        if (supreme < 0x10000) return;
        if (*(uint32_t*)(uintptr_t)(supreme + GA::SUPREME_MODE_OVERRIDE_OFFSET) != 1 &&
            *(uint32_t*)(uintptr_t)(supreme + GA::SUPREME_MODE_OFFSET) == 1) {
            return;
        }
        *(volatile float*)(uintptr_t)(game + GA::GAME_RESULTS_TIMER_OFFSET) += g_nativeTickAdvance;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

static void __declspec(noinline) CycleCave_Logic() {
    auto* s = g_cycleCaveState;
    auto* addr = g_cycleCaveAddr;
    if (!s || !addr) return;
    const uint32_t exe = ExeBase();

    s->frame_count++;
    g_lastCycleMs = GetTickCount();

    if (s->replay_ptr) {
        s->player_ptr = SafeRead32(s->replay_ptr + GameAddresses::REPLAY_PLAYER_OFFSET);
    }

    if (g_refreshStamps > 0 && s->player_ptr) {
        g_refreshStamps--;
        rider::Refresh(s);
        renderer::Refresh(s);
        if (s->rider_character != TAS_CHARACTER_UNKNOWN &&
            s->renderer_id != TAS_RENDERER_UNKNOWN &&
            s->fpu_control_word != 0) {
            g_refreshStamps = 0;
        }
    }

    uint32_t rawPos[3] = {};
    const bool hasPos = s->player_ptr &&
                        SafeCopy(s->player_ptr + GameAddresses::PLAYER_X, rawPos, sizeof rawPos);
    PublishLivePosition(s, hasPos, rawPos);

    StepResultsTimer(exe);

    g_execMode = MODE_OFF;
    g_execTick = 0xFFFFFFFFu;

    ProcessCommand(s);

    StepInProcessRestart(s);

    if (s->mode == MODE_OFF) return;

    uint32_t kbobj = GetKeyboardObject(addr);
    if (!kbobj) return;

    if (s->mode == MODE_PLAY) CompleteContinueSplice(s);

    if (s->mode == MODE_REC) {
        RecTick(s, addr, kbobj, exe, hasPos, rawPos);
    } else if (s->mode == MODE_PLAY) {
        PlayTick(s, addr, kbobj, exe, hasPos, rawPos);
    }
}

static void CycleCave_Callback(SafetyHookContext&) {
    if (auto* s = g_cycleCaveState) {
        if (s->fpu_control_word != g_hookFpuControlWord) {
            s->fpu_control_word = g_hookFpuControlWord;
        }
    }
    CycleCave_Logic();
}

bool InstallCycleCave(GameAddresses& addr, TasSharedState* state) {
    if (!addr.cycle_cave_site) {
        Log("Cycle cave: hook site not resolved");
        return false;
    }

    g_cycleCaveState = state;
    g_cycleCaveAddr = &addr;
    Log(std::format("Cycle cave: hooking Supreme::Cycle at {:p}", (void*)addr.cycle_cave_site));

    cycleCaveHook = CreateMidHook<CycleCave_Callback>(addr.cycle_cave_site);

    if (!cycleCaveHook) {
        Log("Cycle cave: SafetyHook create_mid FAILED");
        g_cycleCaveState = nullptr;
        g_cycleCaveAddr = nullptr;
        return false;
    }

    state->cycle_cave_hooked = 1;
    Log("Cycle cave: hook installed successfully");
    return true;
}

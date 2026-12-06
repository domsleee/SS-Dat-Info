#pragma once
#include "stdafx.h"
#include <psapi.h>
#include "shared_state.hpp"
#include "crash_record.hpp"

namespace crash {

inline TasSharedState* g_state = nullptr;
inline PVOID g_vectored = nullptr;
inline LPTOP_LEVEL_EXCEPTION_FILTER g_previousFilter = nullptr;
inline volatile LONG g_writing = 0;
inline volatile LONG g_fatalLatched = 0;

inline crashrecord::ModuleTable g_modules[2];
inline volatile LONG g_liveModules = 0;
inline ULONGLONG g_lastRefreshMs = 0;

inline thread_local uint32_t g_threadGameCall = TAS_GAME_CALL_NONE;
inline thread_local bool g_threadRecordedFault = false;
inline thread_local bool g_inUnhandled = false;

class ScopedGameCall {
public:
    explicit ScopedGameCall(uint32_t call)
        : prevThreadCall_(g_threadGameCall), prevRecorded_(g_threadRecordedFault) {
        g_threadGameCall = call;
        g_threadRecordedFault = false;
        if (auto* s = g_state) {
            previous_ = s->game_call;
            s->game_call = call;
        }
    }
    ~ScopedGameCall() {
        g_threadGameCall = prevThreadCall_;
        g_threadRecordedFault = prevRecorded_;
        if (auto* s = g_state) s->game_call = previous_;
    }
    ScopedGameCall(const ScopedGameCall&) = delete;
    ScopedGameCall& operator=(const ScopedGameCall&) = delete;

private:
    uint32_t previous_ = TAS_GAME_CALL_NONE;
    uint32_t prevThreadCall_ = TAS_GAME_CALL_NONE;
    bool prevRecorded_ = false;
};

struct UnhandledGuard {
    UnhandledGuard() { g_inUnhandled = true; }
    ~UnhandledGuard() { g_inUnhandled = false; }
    UnhandledGuard(const UnhandledGuard&) = delete;
    UnhandledGuard& operator=(const UnhandledGuard&) = delete;
};

static bool Record(const EXCEPTION_RECORD* er, uint32_t call, bool fatal) {
    auto* s = g_state;
    if (!s || !er) return false;
    if (InterlockedCompareExchange(&g_fatalLatched, 0, 0) != 0) return false;
    if (InterlockedCompareExchange(&g_writing, 1, 0) != 0) return false;
    if (InterlockedCompareExchange(&g_fatalLatched, 0, 0) != 0) {
        InterlockedExchange(&g_writing, 0);
        return false;
    }
    const uint32_t address = (uint32_t)(uintptr_t)er->ExceptionAddress;
    s->crash_pid = GetCurrentProcessId();
    s->crash_code = er->ExceptionCode;
    s->crash_address = address;
    s->crash_game_call = call;
    s->crash_thread_id = GetCurrentThreadId();
    const auto& table = g_modules[g_liveModules & 1];
    const int i = table.Find(address);
    s->crash_module_offset = i >= 0 ? address - table.entries[i].base : address;
    for (uint32_t k = 0; k < TAS_CRASH_MODULE_MAX; k++) {
        s->crash_module[k] = i >= 0 ? table.entries[i].name[k] : '\0';
    }
    MemoryBarrier();
    InterlockedIncrement((volatile LONG*)&s->crash_seq);
    if (fatal) InterlockedExchange(&g_fatalLatched, 1);
    InterlockedExchange(&g_writing, 0);
    return true;
}

static LONG CALLBACK OnVectoredException(EXCEPTION_POINTERS* ep) {
    auto* s = g_state;
    if (s && ep && ep->ExceptionRecord &&
        g_threadGameCall != TAS_GAME_CALL_NONE &&
        crashrecord::IsFault(ep->ExceptionRecord->ExceptionCode)) {
        if (Record(ep->ExceptionRecord, g_threadGameCall, false)) {
            g_threadRecordedFault = true;
        }
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

static LONG WINAPI OnUnhandledException(EXCEPTION_POINTERS* ep) {
    if (g_inUnhandled) return EXCEPTION_CONTINUE_SEARCH;
    UnhandledGuard guard;
    if (g_threadRecordedFault) {
        InterlockedExchange(&g_fatalLatched, 1);
    } else if (g_state && ep && ep->ExceptionRecord) {
        Record(ep->ExceptionRecord, g_threadGameCall, true);
    }
    return g_previousFilter ? g_previousFilter(ep) : EXCEPTION_CONTINUE_SEARCH;
}

static void RefreshModules() {
    HMODULE handles[crashrecord::kMaxModules];
    DWORD needed = 0;
    if (!K32EnumProcessModules(GetCurrentProcess(), handles, sizeof handles, &needed)) return;
    const LONG spare = (g_liveModules & 1) ^ 1;
    auto& table = g_modules[spare];
    table.count = 0;
    const DWORD n = needed / sizeof(HMODULE);
    for (DWORD i = 0; i < n && i < crashrecord::kMaxModules; i++) {
        MODULEINFO info{};
        if (!K32GetModuleInformation(GetCurrentProcess(), handles[i], &info, sizeof info)) continue;
        auto& e = table.entries[table.count];
        e.base = (uint32_t)(uintptr_t)info.lpBaseOfDll;
        e.size = info.SizeOfImage;
        if (!K32GetModuleBaseNameA(GetCurrentProcess(), handles[i], e.name, sizeof e.name)) {
            e.name[0] = '\0';
        }
        table.count++;
    }
    InterlockedExchange(&g_liveModules, spare);
}

inline void Install(TasSharedState* s) {
    InterlockedExchange(&g_writing, 0);
    InterlockedExchange(&g_fatalLatched, 0);
    g_state = s;
    RefreshModules();
    g_lastRefreshMs = GetTickCount64();
    g_vectored = AddVectoredExceptionHandler(1, &OnVectoredException);
    LPTOP_LEVEL_EXCEPTION_FILTER prev = SetUnhandledExceptionFilter(&OnUnhandledException);
    if (prev != &OnUnhandledException) g_previousFilter = prev;
}

inline void Maintain() {
    if (!g_state) return;
    const ULONGLONG now = GetTickCount64();
    if (now - g_lastRefreshMs >= 2000) {
        g_lastRefreshMs = now;
        RefreshModules();
    }
    LPTOP_LEVEL_EXCEPTION_FILTER current = SetUnhandledExceptionFilter(&OnUnhandledException);
    if (current != &OnUnhandledException) g_previousFilter = current;
}

inline void MarkCleanExit() {
    if (auto* s = g_state) s->game_exit_clean = 1;
}

inline void Uninstall() {
    if (g_vectored) RemoveVectoredExceptionHandler(g_vectored);
    g_vectored = nullptr;
    if (g_state) SetUnhandledExceptionFilter(g_previousFilter);
    g_state = nullptr;
}

}

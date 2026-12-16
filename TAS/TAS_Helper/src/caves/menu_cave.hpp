#pragma once
#include <atomic>
#include "../stdafx.h"
#include "../log.hpp"
#include "../shared_state.hpp"
#include "../game_addresses.hpp"
#include "../menu_model.hpp"
#include "../rider_identity_parse.hpp"
#include "../safe_read.hpp"
#include "../fpu_safe_hook.hpp"
#include "../crash_report.hpp"
#include <format>
#include "menu_page.hpp"

namespace menustate {

inline TasSharedState* g_state = nullptr;
inline uint32_t g_mainMenuBase = 0;
inline SafetyHookMid g_changePageHook{};
inline SafetyHookMid g_executeHook{};
inline bool g_cmdInstalled = false;
using GetModalFn = uint32_t(__fastcall*)(uint32_t);
inline GetModalFn g_getModal = nullptr;

struct ImageRange {
    uint32_t lo = 0, hi = 0;
    bool Has(uint32_t p) const { return lo && p >= lo && p < hi; }
};
inline ImageRange g_imgMainMenu, g_imgUit, g_imgSrUit;

static ImageRange ImageRangeOf(const char* mod) {
    ImageRange r{};
    HMODULE h = GetModuleHandleA(mod);
    if (!h) return r;
    auto dos = (IMAGE_DOS_HEADER*)h;
    auto nt = (IMAGE_NT_HEADERS32*)((uint8_t*)h + dos->e_lfanew);
    r.lo = (uint32_t)(uintptr_t)h;
    r.hi = r.lo + nt->OptionalHeader.SizeOfImage;
    return r;
}

using menumodel::MenuItem;
using menumodel::MenuSnapshot;
using menumodel::kMaxItems;

static bool ReadMenuString(uint32_t obj, char* out, uint32_t cap) {
    return riderparse::ReadStdString(SafeCopy, obj, out, cap);
}

static bool IsIdLike(const char* s) { return s[0] == 'I' && s[1] == 'D' && s[2] == '_'; }

inline SRWLOCK g_pubLock = SRWLOCK_INIT;
inline char g_lastDoc[TAS_MENU_DOC_MAX] = {};
inline uint32_t g_lastSelector = 0xFFFFFFFFu;
inline SRWLOCK g_installLock = SRWLOCK_INIT;
inline HANDLE g_installThread = nullptr;
inline HANDLE g_stopEvent = nullptr;
inline bool g_disabled = false;

static void Publish(const char* screen, uint32_t selector, const char* doc) {
    auto* s = g_state;
    if (!s) return;
    AcquireSRWLockExclusive(&g_pubLock);
    const bool changed = strcmp(doc, g_lastDoc) != 0 ||
                         strncmp(s->menu_screen, screen, TAS_MENU_SCREEN_MAX) != 0 ||
                         g_lastSelector != selector;
    if (changed) {
        InterlockedIncrement((volatile LONG*)&s->menu_seq);
        uint32_t i = 0;
        for (; screen[i] && i < TAS_MENU_SCREEN_MAX - 1; i++) s->menu_screen[i] = screen[i];
        s->menu_screen[i] = 0;
        g_lastSelector = selector;
        const size_t n = strlen(doc) + 1;
        memcpy(s->menu_doc, doc, n);
        InterlockedIncrement((volatile LONG*)&s->menu_seq);
        memcpy(g_lastDoc, doc, n);
    }
    ReleaseSRWLockExclusive(&g_pubLock);
}

inline void Clear() {
    g_screen[0] = 0;
    Publish("", 0xFFFFFFFFu, "");
}

using GetActiveComponent = uint32_t(__fastcall*)(uint32_t);
using WantFocusFn = uint8_t(__fastcall*)(uint32_t);

static uint32_t ReadItemFields(uint32_t child, MenuItem& it) {
    if (child < 0x10000) return 0;
    const uint32_t vt = SafeRead32(child);
    if (!g_imgMainMenu.Has(vt) && !g_imgUit.Has(vt)) return 0;
    const uint32_t tl = SafeRead32(child + 0x44);
    const uint32_t tlVt = tl >= 0x10000 ? SafeRead32(tl) : 0;
    const bool hasLabel = tlVt != 0 && g_imgSrUit.Has(tlVt) &&
                          ReadMenuString(tl + 4, it.label, sizeof it.label);
    if (!hasLabel) it.label[0] = 0;
    if (!ReadMenuString(child + 0x10, it.name, sizeof it.name)) it.name[0] = 0;
    if (!hasLabel && !IsIdLike(it.name)) return 0;
    const uint32_t wantFocus = SafeRead32(vt + 0x2C);
    if (!g_imgMainMenu.Has(wantFocus) && !g_imgUit.Has(wantFocus)) return 0;
    uint8_t flags[2] = {};
    if (!SafeCopy(child + 0x24, flags, sizeof flags)) return 0;
    it.enabled = flags[0];
    it.visible = flags[1];
    return wantFocus;
}

static bool ReadItem(uint32_t child, uint32_t focusedComp, MenuItem& it) {
    const uint32_t wantFocus = ReadItemFields(child, it);
    if (!wantFocus) return false;
    crash::ScopedGameCall call(TAS_GAME_CALL_MENU_FOCUS);
    if (!(((WantFocusFn)(uintptr_t)wantFocus)(child) & 1)) return false;
    it.comp = child;
    it.focused = (child == focusedComp);
    return true;
}

static uint32_t ActiveComponent(uint32_t uiMenu) {
    crash::ScopedGameCall call(TAS_GAME_CALL_MENU_ACTIVE);
    return ((GetActiveComponent)(uintptr_t)(g_mainMenuBase + 0x1A6B0))(uiMenu);
}

static bool ReadMenu(uint32_t uiMenu, MenuSnapshot& out) {
    out = MenuSnapshot{};
    if (!uiMenu || !g_mainMenuBase) return false;
    uint32_t parent = 0, page = 0, begin = 0, end = 0;
    const uint32_t comp = ActiveComponent(uiMenu);
    if (comp < 0x10000) return false;
    if (!SafeCopy(comp + 0xC, &parent, 4) || parent < 0x10000) return false;
    if (!SafeCopy(uiMenu + 0x10C, &page, 4)) return false;
    {
        crash::ScopedGameCall call(TAS_GAME_CALL_MENU_ACTIVE);
        if (!g_getModal || !menumodel::UnobscuredMenu(page, parent, g_getModal)) return false;
    }
    if (!SafeCopy(parent + 0x2C, &begin, 4) || !SafeCopy(parent + 0x30, &end, 4)) return false;
    if (begin < 0x10000 || end < begin || (end - begin) > 0x1000) return false;
    out.container = parent;
    const uint32_t n = (end - begin) / 4;
    for (uint32_t i = 0; i < n && out.count < kMaxItems; i++) {
        uint32_t child = 0;
        if (!SafeCopy(begin + i * 4, &child, 4)) break;
        MenuItem it;
        if (!ReadItem(child, comp, it)) continue;
        if (it.focused) out.selector = out.count;
        out.items[out.count++] = it;
    }
    return true;
}

inline std::atomic<uint64_t> g_lastExecuteMs{0};
inline uint64_t g_lastSnapMs = 0;

static void ChangePageCb(SafetyHookContext& ctx) {
    char name[TAS_MENU_SCREEN_MAX];
    if (ReadMenuString((uint32_t)ctx.edx, name, sizeof name)) {
        memcpy(g_changedName, name, sizeof name);
        g_pageGen++;
    }
}

static void Snapshot(uint32_t uiMenu, bool force) {
    const uint64_t now = GetTickCount64();
    if (!force && now - g_lastSnapMs < 50) return;
    g_lastSnapMs = now;
    const uint32_t page = SafeRead32(uiMenu + 0x10C);
    if (!AdoptPendingPage() && !g_screen[0] && page) {
        char own[TAS_MENU_SCREEN_MAX];
        if (ReadMenuString(page + 0x10, own, sizeof own) && IsIdLike(own)) {
            memcpy(g_screen, own, sizeof own);
        }
    }
    if (!page) {
        Clear();
        return;
    }
    MenuSnapshot snap;
    const bool haveItems = ReadMenu(uiMenu, snap);
    char cname[TAS_MENU_SCREEN_MAX];
    if (haveItems && ReadMenuString(snap.container + 0x10, cname, sizeof cname) && IsIdLike(cname)) memcpy(g_screen, cname, sizeof cname);
    if (!g_screen[0]) {
        Clear();
        return;
    }
    if (!haveItems) {
        Publish(g_screen, 0xFFFFFFFFu, "");
        return;
    }
    static char doc[TAS_MENU_DOC_MAX];
    const uint32_t n = menumodel::BuildDoc(snap, g_screen, doc, sizeof doc);
    Publish(g_screen, n ? snap.selector : 0xFFFFFFFFu, doc);
}

using MenuAction = void(__fastcall*)(uint32_t);
using RequestFocusFn = void(__fastcall*)(uint32_t, uint32_t);
inline MenuAction g_trigger = nullptr, g_up = nullptr, g_down = nullptr, g_left = nullptr, g_right = nullptr;
inline RequestFocusFn g_requestFocus = nullptr;
inline SRWLOCK g_cmdLock = SRWLOCK_INIT;
inline uint32_t g_pendingSeq = 0;
inline uint64_t g_pendingSinceMs = 0;
static constexpr uint64_t kExpireMs = 3000;
static constexpr uint64_t kExecuteIdleMs = 1500;

static constexpr uint8_t kExecuteSig[] = { 0x56, 0x57, 0x8B, 0x7C, 0x24, 0x0C, 0x57, 0x8B, 0xF1 };
static constexpr uint8_t kMenuActionSig[] = { 0x8B, 0x81, 0x0C, 0x01, 0x00, 0x00, 0x85, 0xC0, 0x74, 0x05,
                                              0x8D, 0x50, 0x04, 0xEB, 0x02, 0x33, 0xD2, 0x83, 0xC1, 0x18 };
static constexpr uint8_t kRequestFocusSig[] = { 0x53, 0x56, 0x8B, 0xF1, 0x8B, 0x4E, 0x0C, 0x85, 0xC9, 0x8B, 0xDA, 0x74, 0x24,
                                                0x84, 0xDB, 0x74, 0x18, 0x8B, 0x06, 0x8B, 0xCE, 0xFF, 0x50, 0x2C };
static uint32_t RunCommand(uint32_t uiMenu, uint32_t kind, const char* target, const char* screen) {
    const uint32_t screenCheck = ValidateScreen(screen);
    if (screenCheck != TAS_MENU_RESULT_OK) return screenCheck;
    MenuSnapshot snap;
    if (!ReadMenu(uiMenu, snap)) return TAS_MENU_RESULT_NO_MENU;
    MenuAction move = nullptr;
    switch (kind) {
    case TAS_MENU_CMD_UP: move = g_up; break;
    case TAS_MENU_CMD_DOWN: move = g_down; break;
    case TAS_MENU_CMD_LEFT: move = g_left; break;
    case TAS_MENU_CMD_RIGHT: move = g_right; break;
    }
    if (move) {
        crash::ScopedGameCall call(TAS_GAME_CALL_MENU_MOVE);
        move(uiMenu);
        return TAS_MENU_RESULT_OK;
    }
    switch (kind) {
    case TAS_MENU_CMD_TRIGGER: {
        crash::ScopedGameCall call(TAS_GAME_CALL_MENU_TRIGGER);
        g_trigger(uiMenu);
        return TAS_MENU_RESULT_OK;
    }
    case TAS_MENU_CMD_ACTIVATE:
    case TAS_MENU_CMD_FOCUS: {
        const int i = menumodel::FindTarget(snap, target);
        if (i < 0) return TAS_MENU_RESULT_NOT_FOUND;
        if (!snap.items[i].enabled) return TAS_MENU_RESULT_DISABLED;
        {
            crash::ScopedGameCall call(TAS_GAME_CALL_MENU_FOCUS);
            g_requestFocus(snap.items[i].comp, 1);
        }
        if (ActiveComponent(uiMenu) != snap.items[i].comp) return TAS_MENU_RESULT_NOT_FOCUSABLE;
        if (kind == TAS_MENU_CMD_ACTIVATE) {
            crash::ScopedGameCall call(TAS_GAME_CALL_MENU_TRIGGER);
            g_trigger(uiMenu);
        }
        return TAS_MENU_RESULT_OK;
    }
    default:
        return TAS_MENU_RESULT_BAD_KIND;
    }
}

static void Answer(TasSharedState* s, uint32_t seq, uint32_t result) {
    s->menu_cmd_result = result;
    InterlockedExchange((volatile LONG*)&s->menu_cmd_ack, (LONG)seq);
}

static bool ConsumeCommand(TasSharedState* s, uint32_t uiMenu) {
    if (s->menu_cmd_seq == s->menu_cmd_ack) return false;
    if (!TryAcquireSRWLockExclusive(&g_cmdLock)) return false;
    bool ran = false;
    const uint32_t seq = s->menu_cmd_seq;
    MemoryBarrier();
    if (seq != s->menu_cmd_ack) {
        char target[TAS_MENU_CMD_TARGET_MAX], screen[TAS_MENU_SCREEN_MAX];
        for (uint32_t i = 0; i < TAS_MENU_CMD_TARGET_MAX; i++) target[i] = s->menu_cmd_target[i];
        for (uint32_t i = 0; i < TAS_MENU_SCREEN_MAX; i++) screen[i] = s->menu_cmd_screen[i];
        target[TAS_MENU_CMD_TARGET_MAX - 1] = 0;
        screen[TAS_MENU_SCREEN_MAX - 1] = 0;
        const uint32_t kind = s->menu_cmd_kind;
        AdoptPendingPage();
        const uint32_t result = RunCommand(uiMenu, kind, target, screen);
        Answer(s, seq, result);
        char msg[TAS_LOG_ENTRY_SIZE];
        menumodel::TextWriter w{msg, sizeof msg};
        w.Put("Menu cmd #");
        w.PutU32(seq);
        w.Put(": kind=");
        w.PutU32(kind);
        w.Put(" target='");
        w.Put(target);
        w.Put("' page='");
        w.Put(screen);
        w.Put("' -> ");
        w.PutU32(result);
        LogRing(s, LOG_INFO, w.Finish());
        ran = true;
    }
    ReleaseSRWLockExclusive(&g_cmdLock);
    return ran;
}

static void ExecuteCb(SafetyHookContext& ctx) {
    auto* s = g_state;
    if (!s) return;
    const uint32_t uiMenu = (uint32_t)ctx.ecx;
    g_lastExecuteMs.store(GetTickCount64(), std::memory_order_relaxed);
    if (!g_screen[0]) Snapshot(uiMenu, s->menu_cmd_seq != s->menu_cmd_ack);
    const bool ran = ConsumeCommand(s, uiMenu);
    Snapshot(uiMenu, ran);
}

inline void Housekeeping() {
    auto* s = g_state;
    if (!s) return;
    const uint64_t last = g_lastExecuteMs.load(std::memory_order_relaxed);
    const uint64_t now = GetTickCount64();
    const uint64_t age = (last && now >= last) ? (now - last) : 0;
    const bool executing = last && age < kExecuteIdleMs;
    if (!executing && s->menu_screen[0]) Clear();
    const uint32_t seq = s->menu_cmd_seq;
    if (seq == s->menu_cmd_ack) {
        g_pendingSeq = 0;
        return;
    }
    if (g_pendingSeq != seq) {
        g_pendingSeq = seq;
        g_pendingSinceMs = now;
        return;
    }
    if (executing || now - g_pendingSinceMs < kExpireMs) return;
    if (!TryAcquireSRWLockExclusive(&g_cmdLock)) return;
    const uint32_t lockedSeq = s->menu_cmd_seq;
    MemoryBarrier();
    if (lockedSeq == seq && seq != s->menu_cmd_ack) {
        Answer(s, seq, TAS_MENU_RESULT_EXPIRED);
        Log(std::format("Menu cmd #{}: expired - no menu executing for {} ms", seq, now - last));
    }
    ReleaseSRWLockExclusive(&g_cmdLock);
}

inline void ClearForLevel() {
    auto* s = g_state;
    if (s && s->menu_screen[0]) Clear();
}

static void InstallCommands(uint8_t* base) {
    auto uit = (uint8_t*)GetModuleHandleA("UIT.dll");
    if (!uit) {
        Log("Menu cmd: UIT.dll not loaded - commands unavailable");
        return;
    }
    using GA = GameAddresses;
    const auto getModal = GetProcAddress((HMODULE)uit,
        "?Get_Modal@UI_Container@UIT@Housemarque@@QBIPAV123@XZ");
    if (!getModal) {
        Log("Menu cmd: Get_Modal unavailable - refusing to expose obscured menus");
        return;
    }
    const bool ok =
        GA::ValidateCode("Main_Menu.dll+0x1A680 (UI_Menu::Execute)", base + 0x1A680, kExecuteSig) &&
        GA::ValidateCode("Main_Menu.dll+0x19F50 (UI_Menu::Trigger)", base + 0x19F50, kMenuActionSig) &&
        GA::ValidateCode("Main_Menu.dll+0x19ED0 (UI_Menu::Up)", base + 0x19ED0, kMenuActionSig) &&
        GA::ValidateCode("Main_Menu.dll+0x19EF0 (UI_Menu::Down)", base + 0x19EF0, kMenuActionSig) &&
        GA::ValidateCode("Main_Menu.dll+0x19F10 (UI_Menu::Left)", base + 0x19F10, kMenuActionSig) &&
        GA::ValidateCode("Main_Menu.dll+0x19F30 (UI_Menu::Right)", base + 0x19F30, kMenuActionSig) &&
        GA::ValidateCode("UIT.dll+0x196D0 (UI_Component::Request_Focus)", uit + 0x196D0, kRequestFocusSig);
    if (!ok) {
        Log("Menu cmd: a site did not validate - the menu document and commands are unavailable");
        return;
    }
    g_trigger = (MenuAction)(uintptr_t)(base + 0x19F50);
    g_up = (MenuAction)(uintptr_t)(base + 0x19ED0);
    g_down = (MenuAction)(uintptr_t)(base + 0x19EF0);
    g_left = (MenuAction)(uintptr_t)(base + 0x19F10);
    g_right = (MenuAction)(uintptr_t)(base + 0x19F30);
    g_requestFocus = (RequestFocusFn)(uintptr_t)(uit + 0x196D0);
    g_getModal = (GetModalFn)getModal;
    g_executeHook = CreateMidHook<ExecuteCb>(base + 0x1A680);
    g_cmdInstalled = (bool)g_executeHook;
    Log(g_cmdInstalled
            ? std::format("Menu cmd: hooked UI_Menu::Execute at {:p} (Request_Focus {:p})",
                          (void*)(base + 0x1A680), (void*)(uit + 0x196D0))
            : "Menu cmd: create_mid on Execute FAILED");
}

static DWORD WINAPI InstallThread(LPVOID) {
    HMODULE mm = nullptr;
    for (int i = 0; i < 600 && !mm; i++) {
        if (g_stopEvent && WaitForSingleObject(g_stopEvent, 0) == WAIT_OBJECT_0) return 0;
        mm = GetModuleHandleA("Main_Menu.dll");
        if (!mm) {
            if (g_stopEvent && WaitForSingleObject(g_stopEvent, 100) == WAIT_OBJECT_0) return 0;
            if (!g_stopEvent) Sleep(100);
        }
    }
    if (!mm) {
        Log("Menu state: Main_Menu.dll never loaded - menu screen unavailable");
        return 0;
    }
    auto base = (uint8_t*)mm;
    static constexpr uint8_t kChangePage[] = { 0x6A, 0xFF, 0x68, 0, 0, 0, 0 };
    if (!GameAddresses::ValidateCodeAbs<3>("Main_Menu.dll+0x1A7C0 (UI_Menu::Change_Page)",
                                           base + 0x1A7C0, kChangePage, base, 0x41169)) {
        Log("Menu state: Change_Page site did not validate - menu screen unavailable");
        return 0;
    }
    AcquireSRWLockExclusive(&g_installLock);
    if (!g_disabled) {
        g_mainMenuBase = (uint32_t)(uintptr_t)base;
        g_imgMainMenu = ImageRangeOf("Main_Menu.dll");
        g_imgUit = ImageRangeOf("UIT.dll");
        g_imgSrUit = ImageRangeOf("SR_UIT.dll");
        Log(std::format("Menu state: images Main_Menu {:#x}-{:#x} UIT {:#x}-{:#x} SR_UIT {:#x}-{:#x}",
                        g_imgMainMenu.lo, g_imgMainMenu.hi, g_imgUit.lo, g_imgUit.hi, g_imgSrUit.lo, g_imgSrUit.hi));
        g_changePageHook = CreateMidHook<ChangePageCb>(base + 0x1A7C0);
        Log(g_changePageHook
                ? std::format("Menu state: hooked UI_Menu::Change_Page at {:p} (Main_Menu.dll {:p})",
                              (void*)(base + 0x1A7C0), (void*)base)
                : "Menu state: create_mid on Change_Page FAILED");
        if (g_changePageHook) InstallCommands(base);
    }
    ReleaseSRWLockExclusive(&g_installLock);
    return 0;
}

inline void Install(GameAddresses&, TasSharedState* state) {
    AcquireSRWLockExclusive(&g_installLock);
    g_disabled = false;
    g_state = state;
    g_stopEvent = CreateEventA(nullptr, TRUE, FALSE, nullptr);
    g_installThread = CreateThread(nullptr, 0, InstallThread, nullptr, 0, nullptr);
    if (!g_installThread) {
        Log("Menu state: failed to start install thread");
        if (g_stopEvent) {
            CloseHandle(g_stopEvent);
            g_stopEvent = nullptr;
        }
    }
    ReleaseSRWLockExclusive(&g_installLock);
}

inline void Disable() {
    AcquireSRWLockExclusive(&g_installLock);
    g_disabled = true;
    HANDLE stopEv = g_stopEvent;
    HANDLE thread = g_installThread;
    g_installThread = nullptr;
    if (stopEv) SetEvent(stopEv);
    ReleaseSRWLockExclusive(&g_installLock);
    if (thread) {
        WaitForSingleObject(thread, INFINITE);
        CloseHandle(thread);
    }
    AcquireSRWLockExclusive(&g_installLock);
    if (g_stopEvent) {
        CloseHandle(g_stopEvent);
        g_stopEvent = nullptr;
    }
    g_executeHook = {};
    g_changePageHook = {};
    g_cmdInstalled = false;
    g_state = nullptr;
    ReleaseSRWLockExclusive(&g_installLock);
}

}

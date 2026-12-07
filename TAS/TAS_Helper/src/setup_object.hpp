#pragma once
#include "stdafx.h"
#include "game_addresses.hpp"
#include "setup_config_parse.hpp"
#include "safe_read.hpp"
#include "log.hpp"
#include <format>

namespace gamesetup {

using Setup = setupconfig::Values;

inline bool Read(Setup* out) {
    const HMODULE exe = GetModuleHandleA(nullptr);
    auto reader = SafeCopy;
    uint32_t config = 0;
    const bool ok = exe && setupconfig::Read(
        (uint32_t)(uintptr_t)exe, reader, out, &config);
    static int lastOk = -1;
    if ((int)ok != lastOk) {
        lastOk = (int)ok;
        if (ok)
            Log(std::format("Setup: config {:#x} ([[EXE+{:#x}]+{:#x}]) - area '{}' difficulty '{}' character '{}' stance {}",
                            config, setupconfig::MAIN_STATE_PTR_RVA,
                            setupconfig::CONFIG_PTR_OFFSET, out->area, out->difficulty,
                            out->character, out->stance == 0xFFFFFFFFu ? -1 : (int)out->stance));
        else
            Log(std::format("Setup: UNRESOLVED - [[EXE+{:#x}]+{:#x}] gave {:#x}; "
                            "the level id and the rider stance stay unknown",
                            setupconfig::MAIN_STATE_PTR_RVA,
                            setupconfig::CONFIG_PTR_OFFSET, config));
    }
    return ok;
}

}

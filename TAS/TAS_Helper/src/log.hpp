#pragma once
#include "stdafx.h"

inline SRWLOCK g_tasLogLock = SRWLOCK_INIT;

static std::string GetTasLogPath() {
    char exePath[MAX_PATH];
    const DWORD len = GetModuleFileNameA(nullptr, exePath, MAX_PATH);
    if (len == 0 || len >= MAX_PATH) {
        return "TAS_Helper.log";
    }
    std::string full(exePath, len);
    const size_t sep = full.find_last_of("\\/");
    const std::string basePath = sep == std::string::npos ? std::string() : full.substr(0, sep + 1);
    return basePath + "TAS_Helper.log";
}

inline void Log(const std::string& message) {
    AcquireSRWLockExclusive(&g_tasLogLock);
    static const std::string logPath = GetTasLogPath();
    std::ofstream logFile(logPath, std::ios::app);
    if (logFile) {
        logFile << message << "\n";
        logFile.flush();
    }
    ReleaseSRWLockExclusive(&g_tasLogLock);
}

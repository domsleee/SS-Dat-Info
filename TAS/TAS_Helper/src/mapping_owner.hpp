#pragma once
#include <windows.h>

class MappingOwner {
    HANDLE handle_ = nullptr;
public:
    MappingOwner() = default;
    MappingOwner(const MappingOwner&) = delete;
    MappingOwner& operator=(const MappingOwner&) = delete;

    bool Acquire(const char* name) {
        if (handle_) return true;
        HANDLE handle = CreateMutexA(nullptr, FALSE, name);
        if (!handle) return false;
        if (GetLastError() == ERROR_ALREADY_EXISTS) {
            CloseHandle(handle);
            return false;
        }
        handle_ = handle;
        return true;
    }

    void Release() {
        if (handle_) {
            CloseHandle(handle_);
            handle_ = nullptr;
        }
    }

    ~MappingOwner() { Release(); }
};

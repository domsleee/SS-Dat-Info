#pragma once
#include "stdafx.h"
#include "mapping_owner.hpp"

constexpr const char* TAS_SHARED_MEMORY_NAME = "Local\\SupremeTAS";

constexpr uint32_t TAS_SHARED_VERSION = 56;
constexpr uint32_t TAS_MENU_DOC_MAX = 4096;
constexpr uint32_t TAS_MENU_CMD_TARGET_MAX = 64;
constexpr uint32_t TAS_MENU_CMD_NONE = 0;
constexpr uint32_t TAS_MENU_CMD_ACTIVATE = 1;
constexpr uint32_t TAS_MENU_CMD_FOCUS = 2;
constexpr uint32_t TAS_MENU_CMD_UP = 3;
constexpr uint32_t TAS_MENU_CMD_DOWN = 4;
constexpr uint32_t TAS_MENU_CMD_LEFT = 5;
constexpr uint32_t TAS_MENU_CMD_RIGHT = 6;
constexpr uint32_t TAS_MENU_CMD_TRIGGER = 7;
constexpr uint32_t TAS_MENU_RESULT_OK = 0;
constexpr uint32_t TAS_MENU_RESULT_NO_MENU = 1;
constexpr uint32_t TAS_MENU_RESULT_NOT_FOUND = 2;
constexpr uint32_t TAS_MENU_RESULT_DISABLED = 3;
constexpr uint32_t TAS_MENU_RESULT_BAD_KIND = 4;
constexpr uint32_t TAS_MENU_RESULT_FAULT = 5;
constexpr uint32_t TAS_MENU_RESULT_NOT_FOCUSABLE = 6;
constexpr uint32_t TAS_MENU_RESULT_STALE_PAGE = 7;
constexpr uint32_t TAS_MENU_RESULT_EXPIRED = 8;
constexpr uint32_t TAS_OWNER_ACQUIRE = 1;
constexpr uint32_t TAS_OWNER_RELEASE = 2;
constexpr uint32_t TAS_OWNER_RESULT_NONE = 0;
constexpr uint32_t TAS_OWNER_RESULT_OWNED = 1;
constexpr uint32_t TAS_OWNER_RESULT_RELEASED = 2;
constexpr uint32_t TAS_OWNER_RESULT_BUSY = 3;
constexpr uint32_t TAS_OWNER_RESULT_NO_PROCESS = 4;
constexpr uint32_t TAS_OWNER_RESULT_WRONG_PROCESS = 5;
constexpr uint32_t TAS_OWNER_RESULT_NOT_OWNER = 6;
constexpr uint32_t TAS_OWNER_RESULT_BAD_KIND = 7;
constexpr uint32_t TAS_GAME_CALL_NONE = 0;
constexpr uint32_t TAS_GAME_CALL_MENU_TRIGGER = 1;
constexpr uint32_t TAS_GAME_CALL_MENU_MOVE = 2;
constexpr uint32_t TAS_GAME_CALL_MENU_FOCUS = 3;
constexpr uint32_t TAS_GAME_CALL_MENU_ACTIVE = 4;
constexpr uint32_t TAS_GAME_CALL_TIME_CURRENT = 5;
constexpr uint32_t TAS_GAME_CALL_TEST_FAULT = 6;
constexpr uint32_t TAS_GAME_CALL_OBSERVER_FLUSH = 7;
constexpr uint32_t TAS_CRASH_MODULE_MAX = 32;
constexpr uint32_t TAS_INPUT_MODEL_INJECTED = 0;
constexpr uint32_t TAS_INPUT_MODEL_HELD = 1;
constexpr uint32_t TAS_RACE_CLOCK_STARTED = 1;
constexpr uint32_t TAS_RACE_CLOCK_FINISHED = 2;
constexpr uint32_t TAS_LEVEL_PATH_MAX = 128;
constexpr uint32_t TAS_MENU_SCREEN_MAX = 32;
constexpr uint32_t TAS_MAX_TICKS = 65536;
constexpr uint32_t TAS_MAX_SEGMENTS = 32;
constexpr uint32_t TAS_LOG_RING_SIZE = 64;
constexpr uint32_t TAS_LOG_ENTRY_SIZE = 120;

enum TasCommand : uint32_t {
    CMD_IDLE         = 0,
    CMD_ARM_REC      = 1,
    CMD_ARM_PLAY     = 2,
    CMD_STOP         = 3,
    CMD_ARM_CONTINUE = 4,
    CMD_RESTART      = 5,
    CMD_STOP_FOR_RESTART = 9,
    CMD_TEST_FAULT   = 0x7E57,
};

enum TasRendererId : uint32_t {
    TAS_RENDERER_UNKNOWN   = 0,
    TAS_RENDERER_DIRECTX6  = 1,
    TAS_RENDERER_DIRECTX7  = 2,
    TAS_RENDERER_OPENGL    = 3,
    TAS_RENDERER_GLIDE3X   = 4,
    TAS_RENDERER_SOFTWARE2 = 5,
};

enum TasCharacterId : uint32_t {
    TAS_CHARACTER_UNKNOWN = 0,
    TAS_CHARACTER_KEITH   = 1,
    TAS_CHARACTER_VINCENT = 2,
    TAS_CHARACTER_AKIKO   = 3,
    TAS_CHARACTER_KARL    = 4,
    TAS_CHARACTER_MIKE    = 5,
    TAS_CHARACTER_ULRIKA  = 6,
    TAS_CHARACTER_OTHER   = 7,
};

enum TasMode : uint32_t {
    MODE_OFF  = 0,
    MODE_REC  = 1,
    MODE_PLAY = 2,
};

enum TasInputBit : uint8_t {
    INPUT_LEFT  = 0x01,
    INPUT_RIGHT = 0x02,
    INPUT_UP    = 0x04,
    INPUT_DOWN  = 0x08,
    INPUT_JUMP  = 0x10,
    INPUT_SHIFT = 0x20,
};

enum TasArg4Source : uint32_t {
    ARG4_SOURCE_NONE         = 0,
    ARG4_SOURCE_TIME_CURRENT = 1,
    ARG4_SOURCE_CALIBRATED   = 2,
    ARG4_SOURCE_OVERRIDE     = 3,
};

enum TasLogSeverity : uint32_t {
    LOG_DEBUG = 0,
    LOG_INFO  = 1,
    LOG_WARN  = 2,
    LOG_ERROR = 3,
};

struct TasSegmentBoundary {
    uint32_t frame;
};

struct TasLogEntry {
    uint32_t  sequence;
    uint32_t  severity;
    char      text[TAS_LOG_ENTRY_SIZE];
};

struct TasSharedState {
    uint32_t version;

    volatile uint32_t command;
    uint32_t continue_from_frame;

    volatile uint32_t mode;
    uint32_t recorded_count;
    uint32_t playback_pos;
    float    player_x, player_y, player_z;

    uint32_t bb3b10_call_count;
    uint32_t handler_block_count;
    uint32_t frame_count;
    uint32_t bb3b10_block_count;

    uint32_t cycle_cave_hooked;
    uint32_t key_handler_cave_hooked;
    uint32_t observer_cave_hooked;
    uint32_t tick_cave_hooked;
    uint32_t replay_capture_hooked;

    uint32_t replay_ptr;
    uint32_t player_ptr;

    float    playback_speed;

    volatile uint32_t restart_state;

    float    velocity_x, velocity_y, velocity_z;
    uint32_t tick_count;

    uint32_t segment_start_frame;
    uint32_t segment_count;
    TasSegmentBoundary segment_boundaries[TAS_MAX_SEGMENTS];

    uint8_t  input_log[TAS_MAX_TICKS];

    float    rec_coords[TAS_MAX_TICKS][3];
    float    play_coords[TAS_MAX_TICKS][3];

    volatile uint32_t log_write_seq;
    TasLogEntry       log_ring[TAS_LOG_RING_SIZE];

    float    cont_resume_speed;

    uint32_t game_in_game;

    uint32_t level_id;

    uint32_t race_time_cs;
    uint32_t race_start_ts;

    uint32_t test_arg4_override;

    uint32_t arg4_source;

    uint32_t cont_suppress_input;

    uint32_t level_epoch;
    uint32_t level_scan_epoch;

    char     level_path[TAS_LEVEL_PATH_MAX];
    uint32_t level_path_gen;
    volatile uint32_t level_ctx_seq;

    volatile uint32_t arm_generation;
    volatile uint32_t gate_index;
    volatile uint32_t gate_align_rec;
    volatile uint32_t capture_ok;
    volatile uint32_t cont_splice_approved;

    volatile uint32_t fpu_control_word;
    volatile uint32_t renderer_id;

    volatile uint32_t rider_character;
    volatile uint32_t rider_stance;

    volatile uint32_t rider_seq;
    volatile uint32_t race_seq;

    char menu_screen[TAS_MENU_SCREEN_MAX];

    volatile uint32_t menu_seq;
    char menu_doc[TAS_MENU_DOC_MAX];

    volatile uint32_t menu_cmd_seq;
    volatile uint32_t menu_cmd_kind;
    char menu_cmd_target[TAS_MENU_CMD_TARGET_MAX];
    char menu_cmd_screen[TAS_MENU_SCREEN_MAX];
    volatile uint32_t menu_cmd_ack;
    volatile uint32_t menu_cmd_result;

    volatile uint32_t owner_request_seq;
    volatile uint32_t owner_request_kind;
    volatile uint32_t owner_request_pid;
    volatile uint32_t owner_request_created_lo;
    volatile uint32_t owner_request_created_hi;
    volatile uint32_t owner_ack_seq;
    volatile uint32_t owner_result;
    volatile uint32_t owner_pid;
    volatile uint32_t owner_generation;

    volatile uint32_t game_call;
    volatile uint32_t crash_seq;
    volatile uint32_t crash_pid;
    volatile uint32_t crash_code;
    volatile uint32_t crash_address;
    volatile uint32_t crash_game_call;
    volatile uint32_t crash_thread_id;
    volatile uint32_t crash_module_offset;
    char crash_module[TAS_CRASH_MODULE_MAX];
    volatile uint32_t game_exit_clean;

    volatile uint32_t race_clock_bits;
    volatile uint32_t race_clock_flags;
    volatile uint32_t race_ab_cs;
    volatile uint32_t race_ab_bits;

    volatile uint32_t input_model;

    volatile uint32_t race_finish_seq;
    volatile uint32_t race_finish_tick;
    volatile uint32_t race_finish_mode;
    volatile uint32_t race_finish_valid;
    volatile uint32_t race_finish_time_bits;
};

#include "shared_layout.hpp"

inline void LogRing(TasSharedState* s, TasLogSeverity severity, const char* text) {
    if (!s) return;
    uint32_t seq = (uint32_t)InterlockedIncrement((volatile LONG*)&s->log_write_seq) - 1u;
    uint32_t idx = seq % TAS_LOG_RING_SIZE;
    TasLogEntry* entry = &s->log_ring[idx];
    InterlockedExchange((volatile LONG*)&entry->sequence, 0);
    entry->severity = severity;
    size_t i = 0;
    while (i < TAS_LOG_ENTRY_SIZE - 1 && text[i] != '\0') {
        entry->text[i] = text[i];
        i++;
    }
    entry->text[i] = '\0';
    InterlockedExchange((volatile LONG*)&entry->sequence, (LONG)(seq + 1));
}

class TasSharedMemory {
    MappingOwner owner;
public:
    HANDLE hMapFile = nullptr;
    TasSharedState* state = nullptr;

    bool Create() {
        if (state) return true;
        if (!owner.Acquire("Local\\SupremeTAS.Owner")) return false;
        hMapFile = CreateFileMappingA(
            INVALID_HANDLE_VALUE,
            nullptr,
            PAGE_READWRITE,
            0,
            sizeof(TasSharedState),
            TAS_SHARED_MEMORY_NAME
        );
        if (!hMapFile) {
            owner.Release();
            return false;
        }

        state = (TasSharedState*)MapViewOfFile(
            hMapFile,
            FILE_MAP_ALL_ACCESS,
            0, 0,
            sizeof(TasSharedState)
        );
        if (!state) {
            CloseHandle(hMapFile);
            hMapFile = nullptr;
            owner.Release();
            return false;
        }

        memset(state, 0, sizeof(TasSharedState));
        state->playback_speed = 1.0f;
        state->level_id = 0xFFFFFFFFu;
        state->race_time_cs = 0xFFFFFFFFu;
        state->race_start_ts = 0xFFFFFFFFu;
        state->rider_stance = 0xFFFFFFFFu;
        state->race_clock_bits = 0xFFFFFFFFu;
        state->arg4_source = ARG4_SOURCE_NONE;
        MemoryBarrier();
        state->version = TAS_SHARED_VERSION;
        return true;
    }

    void Destroy() {
        if (state) {
            UnmapViewOfFile(state);
            state = nullptr;
        }
        if (hMapFile) {
            CloseHandle(hMapFile);
            hMapFile = nullptr;
        }
        owner.Release();
    }

    ~TasSharedMemory() { Destroy(); }
};

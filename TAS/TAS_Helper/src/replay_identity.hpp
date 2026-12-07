#pragma once
#include <cstdint>

struct ReplayIdentityTrace {
    uint32_t owner = 0;
    uint32_t owner_vtable = 0;
    uint32_t owner_recorder = 0;
};

enum ReplayOwnerKind : uint32_t {
    OWNER_UNREADABLE = 0,
    OWNER_UNLINKED = 1,
    OWNER_OTHER = 3,
    OWNER_HUMAN = 4,
};

static constexpr uint32_t REPLAY_IDENTITY_RECORDER_OWNER = 0x84;
static constexpr uint32_t REPLAY_IDENTITY_PLAYER_RECORDER = 0x14C;
static constexpr uint32_t REPLAY_IDENTITY_MIN_PTR = 0x10000;

template <class ReadU32>
inline ReplayOwnerKind ClassifyRecorderOwner(uint32_t recorder, uint32_t player_vtable,
                                             ReadU32 read, ReplayIdentityTrace* trace) {
    ReplayIdentityTrace t{};
    if (trace) *trace = t;
    if (recorder < REPLAY_IDENTITY_MIN_PTR) return OWNER_UNREADABLE;
    t.owner = read(recorder + REPLAY_IDENTITY_RECORDER_OWNER);
    if (trace) *trace = t;
    if (t.owner < REPLAY_IDENTITY_MIN_PTR) return OWNER_UNREADABLE;
    t.owner_vtable = read(t.owner);
    t.owner_recorder = read(t.owner + REPLAY_IDENTITY_PLAYER_RECORDER);
    if (trace) *trace = t;
    if (t.owner_recorder != recorder) return OWNER_UNLINKED;
    if (player_vtable && t.owner_vtable == player_vtable) return OWNER_HUMAN;
    return OWNER_OTHER;
}

inline const char* ReplayOwnerKindName(ReplayOwnerKind k) {
    switch (k) {
        case OWNER_UNREADABLE: return "unreadable";
        case OWNER_UNLINKED: return "unlinked";
        case OWNER_OTHER: return "other";
        case OWNER_HUMAN: return "human";
    }
    return "?";
}

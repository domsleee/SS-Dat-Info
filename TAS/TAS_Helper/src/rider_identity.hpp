#pragma once
#include "stdafx.h"
#include "log.hpp"
#include "shared_state.hpp"
#include "game_addresses.hpp"
#include "rider_identity_parse.hpp"
#include "safe_read.hpp"
#include "setup_object.hpp"
#include <format>

namespace rider {

inline bool Refresh(TasSharedState* s) {
    static uint32_t lastCharacter = 0xFFFFFFFFu;
    static uint32_t lastStance = 0xFFFFFFFFu;

    const uint32_t player = s->player_ptr;
    if (!player) return false;
    const uint32_t loadout = SafeRead32(player + GameAddresses::PLAYER_LOADOUT_OFFSET);
    if (!loadout) return false;

    char name[32];
    const uint32_t config = SafeRead32(player + GameAddresses::PLAYER_CONFIG_OFFSET);
    if (!(config && riderparse::ReadStdString(SafeCopy, config + GameAddresses::PLAYER_CONFIG_NAME_STRING,
                                              name, sizeof name)) &&
        !riderparse::ReadStdString(SafeCopy, loadout + GameAddresses::LOADOUT_FOLDER_STRING, name,
                                   sizeof name)) {
        return false;
    }
    const uint32_t character = riderparse::CharacterFromName(name);

    uint32_t stance = riderparse::STANCE_UNKNOWN;
    gamesetup::Setup setup;
    if (gamesetup::Read(&setup)) {
        stance = riderparse::StanceForRider(setup.stance, setup.character, name);
    }

    static bool s_seqChecked = false;
    if (!s_seqChecked) {
        s_seqChecked = true;
        if (s->rider_seq & 1) InterlockedIncrement((volatile LONG*)&s->rider_seq);
    }
    if (s->rider_character != character || s->rider_stance != stance) {
        InterlockedIncrement((volatile LONG*)&s->rider_seq);
        s->rider_character = character;
        s->rider_stance = stance;
        InterlockedIncrement((volatile LONG*)&s->rider_seq);
    }

    if (character != lastCharacter || stance != lastStance) {
        lastCharacter = character;
        lastStance = stance;
        Log(std::format("Rider: {} (id {}), stance {} ({})", name, character, stance,
                        stance == 0 ? "regular" : stance == 1 ? "goofy" : "unknown"));
    }
    return true;
}

}

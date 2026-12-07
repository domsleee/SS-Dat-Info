#include "../input_gate.hpp"
#include "check.hpp"
#include <cstdio>

int main() {
    using G = InputGateInputs;
    constexpr uint32_t OFF = 0, REC = 1, PLAY = 2;

    std::printf("input_gate tests:\n");

    check(ShouldBlockRealInput(G{OFF,  true,  false,
                                  true,  false}) == true,
          "cont_block_beats_pause (the held-key-during-CONT regression)");

    check(ShouldBlockRealInput(G{OFF, true, false, false, false}) == true,
          "cont_block_when_running");

    check(ShouldBlockRealInput(G{OFF, true,  true, false, false}) == false,
          "cont_lets_injection_through");

    check(ShouldBlockRealInput(G{OFF, true, false, true,  true}) == false,
          "cont_lets_esc_through_even_paused");

    check(ShouldBlockRealInput(G{REC, false, false, false, false,  true}) == false,
          "rec_passes_a_recorded_key");
    check(ShouldBlockRealInput(G{REC, false, false, false, false,  false}) == true,
          "rec_blocks_a_key_the_take_cannot_hold");
    check(ShouldBlockRealInput(G{REC, false, false,  true, false, false}) == false,
          "rec_paused_passes_menu_keys");
    check(ShouldBlockRealInput(G{REC, false, false, false,  true, false}) == false,
          "rec_lets_esc_through");
    check(ShouldBlockRealInput(G{REC, false, false, false, false, false,  true}) == false,
          "rec_passes_the_release_of_a_key_let_through_in_a_menu");
    check(ShouldBlockRealInput(G{PLAY, false, false, false, false, false,  true}) == false,
          "play_passes_the_release_of_a_non_tas_key");
    check(ShouldBlockRealInput(G{PLAY, false, false, false, false, true,  true}) == true,
          "play_still_blocks_a_tas_key_release");
    check(IsTasVirtualKey(0x25) && IsTasVirtualKey(0x28) && IsTasVirtualKey(0x10) &&
              IsTasVirtualKey(0x11),
          "arrows_ctrl_shift_are_recorded_keys");
    check(!IsTasVirtualKey(0x74) && !IsTasVirtualKey(0x20) && !IsTasVirtualKey(0x1B),
          "f5_space_escape_are_not");
    check(ShouldBlockRealInput(G{PLAY, false, false, false, false}) == true,
          "play_blocks_when_running");
    check(ShouldBlockRealInput(G{PLAY, false, false,  true, false}) == false,
          "play_paused_passes_for_menu_nav");
    check(ShouldBlockRealInput(G{PLAY, false, false, false,  true}) == false,
          "play_lets_esc_through");
    check(ShouldBlockRealInput(G{REC, true, false, false, false,  true}) == true,
          "cont_blocks_even_a_recorded_key");

    check(ShouldBlockRealInput(G{OFF, false, false, false, false}) == false,
          "off_idle_passes");
    check(ShouldBlockRealInput(G{OFF, false, false, true, false}) == false,
          "off_paused_passes");

    check(IsMenuPause(400, true, 16) == true, "pause_menu_over_stalled_race");
    check(IsMenuPause(400, true, 5000) == false, "hitch_without_menu_is_not_a_pause");
    check(IsMenuPause(400, false, 0) == false, "hitch_before_any_menu_is_not_a_pause");
    check(IsMenuPause(10, true, 5) == false, "menu_over_running_race_is_not_a_pause");
    check(IsMenuPause(INPUT_GATE_PAUSE_MS, true, 0) == false, "boundary_cycle_age_is_not_stalled");
    check(IsMenuPause(INPUT_GATE_PAUSE_MS + 1, true, INPUT_GATE_PAUSE_MS) == true, "boundary_menu_age_is_fresh");

    return FinishTests();
}

#include <cmath>
#include <limits>
#include "../gate_alignment.hpp"
#include "check.hpp"

static double SimulateCatchupSeconds(uint32_t target_ticks, float speed, double frame_dt, int32_t cap,
                                     bool& clock_never_overran) {
    double now = 0.0;
    double c1 = 0.0;
    uint32_t ticks = 0;
    clock_never_overran = true;
    const double tick_advance = 0.01 / static_cast<double>(speed);
    for (int frame = 0; frame < 100000 && ticks < target_ticks; ++frame) {
        now += frame_dt;
        int32_t realTick = static_cast<int32_t>(std::floor((now - c1) * 100.0));
        int32_t scaled = ScaleFastForwardTicks(realTick, speed, cap);
        if (scaled > 0) {
            uint32_t remaining = target_ticks - ticks;
            if (static_cast<uint32_t>(scaled) > remaining) {
                scaled = static_cast<int32_t>(remaining);
            }
            ticks += static_cast<uint32_t>(scaled);
            c1 += static_cast<double>(scaled) * tick_advance;
            if (c1 > now + 1e-9) {
                clock_never_overran = false;
            }
        }
    }
    return now;
}

int main() {
    std::printf("gate_alignment tests:\n");

    check(GateAlignedInputSource(5, 0, 299, 500) == 5,
          "alignment_preserves_early_input_timing");
    check(GateAlignedInputSource(290, 0, 299, 500) == 290,
          "alignment_preserves_input_before_safety_window");
    check(GateAlignedInputSource(291, 0, 299, 500) == 299,
          "alignment_holds_gate_mask_in_safety_window");
    check(GateAlignedInputSource(297, 297, 299, 500) == 299,
          "alignment_maps_early_live_gate_to_recorded_gate");
    check(GateAlignedInputSource(302, 301, 299, 500) == 300,
          "alignment_maps_positive_gate_offset");
    check(GateAlignedInputSource(502, 301, 299, 500) == GATE_ALIGN_INVALID_SOURCE,
          "alignment_rejects_source_after_recording");
    check(GateAlignedInputSource(31, 0, 40, 500) == 31,
          "short_countdown_preserves_input_before_hold");
    check(GateAlignedInputSource(32, 0, 40, 500) == 40,
          "short_countdown_holds_gate_mask_in_hold");

    check(GateAlignedSplicePos(500, 301, 299) == 502, "splice_follows_a_late_live_gate");
    check(GateAlignedSplicePos(500, 297, 299) == 498, "splice_follows_an_early_live_gate");
    check(GateAlignedSplicePos(500, 299, 299) == 500, "splice_unchanged_when_the_gates_coincide");
    check(GateAlignedSplicePos(300, 301, 299) == 302, "one_tick_past_the_gate_is_aligned");
    check(GateAlignedSplicePos(500, 0, 299) == GATE_ALIGN_SPLICE_PENDING,
          "splice_past_the_gate_waits_for_the_live_gate");
    check(GateAlignedSplicePos(300, 0, 299) == GATE_ALIGN_SPLICE_PENDING,
          "near_gate_splice_waits_for_the_live_gate");
    check(GateAlignedSplicePos(500, 301, 0) == 500, "no_recorded_gate_falls_back_to_arm_relative");
    check(GateAlignedSplicePos(299, 301, 299) == 299, "splice_at_the_gate_is_not_aligned");
    check(GateAlignedSplicePos(100, 301, 299) == 100, "splice_inside_the_countdown_is_not_aligned");

    check(ContinueSpliceTickLimit(497, 498, false, 299) == 1, "last_prefix_tick_can_run_before_approval");
    check(ContinueSpliceTickLimit(498, 498, false, 299) == 0, "unapproved_splice_stays_parked");
    check(ContinueSpliceTickLimit(498, 498, true, 299) == 1, "late_approval_allows_only_one_resume_tick");
    check(ContinueSpliceTickLimit(497, 498, true, 299) == 1, "early_approval_still_lands_on_splice");
    check(ContinueSpliceTickLimit(495, 498, true, 299) == 3, "catchup_batch_cannot_cross_splice");
    check(ContinueSpliceTickLimit(100, GATE_ALIGN_SPLICE_PENDING, false, 299) == 191,
          "pending_splice_batch_stops_at_the_stepping_window");
    check(ContinueSpliceTickLimit(290, GATE_ALIGN_SPLICE_PENDING, false, 299) == 1,
          "pending_splice_last_tick_before_the_window");
    check(ContinueSpliceTickLimit(0, GATE_ALIGN_SPLICE_PENDING, false, 5) == 1,
          "pending_splice_with_a_gate_inside_the_lead_steps_from_zero");
    check(ContinueSpliceTickLimit(291, GATE_ALIGN_SPLICE_PENDING, false, 299) == 1,
          "pending_splice_steps_one_tick_near_the_gate");
    check(ContinueSpliceTickLimit(305, GATE_ALIGN_SPLICE_PENDING, false, 299) == 1,
          "pending_splice_keeps_stepping_past_a_late_gate");

    check(PredictedGate(0, 4) == 298, "countdown_gate_without_ghosts");
    check(PredictedGate(0, 15) == 287, "countdown_gate_with_ghosts");
    check(PredictedGate(10, 4) == 308, "countdown_gate_counts_from_the_read_tick");
    check(PredictedGate(0, 301) == 1, "countdown_gate_on_the_next_tick");
    check(PredictedGate(0, 302) == 0, "released_rider_has_no_prediction");
    check(PredictedGate(0, 5000) == 0, "late_arm_has_no_prediction");
    check(GateAlignedInputSource(0, 298, 299, 500) == 1, "predicted_gate_maps_countdown_ticks");
    check(GateAlignedInputSource(0, 300, 299, 500) == GATE_ALIGN_INVALID_SOURCE,
          "predicted_gate_before_recording_start_is_no_input");
    check(GateAlignedInputSource(295, 298, 299, 500) == 296, "no_hold_window_before_the_gate");
    check(GateAlignedSplicePos(500, 287, 299) == 488, "splice_follows_the_predicted_gate");

    check(ScaleFastForwardTicks(0, 256.0f, 512) == 0, "scale_zero_ticks_stays_zero");
    check(ScaleFastForwardTicks(-1, 256.0f, 512) == -1, "scale_negative_ticks_unchanged");
    check(ScaleFastForwardTicks(1, 1.0f, 512) == 1, "scale_1x_unchanged");
    check(ScaleFastForwardTicks(1, 0.5f, 512) == 1, "scale_slowmo_unchanged");
    check(ScaleFastForwardTicks(1, 0.0f, 512) == 1, "scale_zero_speed_unchanged");
    check(ScaleFastForwardTicks(1, -4.0f, 512) == 1, "scale_negative_speed_unchanged");
    check(ScaleFastForwardTicks(1, std::numeric_limits<float>::quiet_NaN(), 512) == 1,
          "scale_nan_speed_unchanged");
    check(ScaleFastForwardTicks(1, std::numeric_limits<float>::infinity(), 512) == 1,
          "scale_inf_speed_unchanged");
    check(ScaleFastForwardTicks(1, 20000.0f, 512) == 1, "scale_absurd_speed_unchanged");
    check(ScaleFastForwardTicks(1, 256.0f, 0) == 1, "scale_nonpositive_cap_unchanged");
    check(ScaleFastForwardTicks(1, 2.0f, 512) == 2, "scale_2x_single_tick");
    check(ScaleFastForwardTicks(2, 2.0f, 512) == 4, "scale_2x_double_tick");
    check(ScaleFastForwardTicks(1, 64.0f, 256) == 64, "scale_64x_first_frame_full_speed");
    check(ScaleFastForwardTicks(1, 256.0f, 256) == 256, "scale_256x_first_frame_full_speed");
    check(ScaleFastForwardTicks(2, 256.0f, 256) == 256, "scale_256x_caps_at_256");
    check(ScaleFastForwardTicks(1, 512.0f, 256) == 256, "scale_512x_caps_at_256");
    check(ScaleFastForwardTicks(1, 1024.0f, 256) == 256, "scale_1024x_caps_at_256");
    check(ScaleFastForwardTicks(600, 2.0f, 256) == 256, "scale_input_above_cap_clamps");

    bool ok_60hz = false;
    double t_256_60hz = SimulateCatchupSeconds(2619, 256.0f, 1.0 / 60.0, 256, ok_60hz);
    check(ok_60hz && t_256_60hz < 0.25, "catchup_256x_60hz_eliminates_quadratic_ramp");

    bool ok_165hz = false;
    double t_256_165hz = SimulateCatchupSeconds(2619, 256.0f, 1.0 / 165.0, 256, ok_165hz);
    check(ok_165hz && t_256_165hz < 0.15, "catchup_256x_165hz_eliminates_quadratic_ramp");

    bool ok_2x = false;
    double t_2x = SimulateCatchupSeconds(600, 2.0f, 1.0 / 60.0, 256, ok_2x);
    check(ok_2x && t_2x > 2.95 && t_2x < 3.05, "play_2x_keeps_exact_pacing_without_overrun");

    auto baseInput = []() {
        TickCaveInput in{};
        in.raw_ticks = 1;
        in.mode_off = false;
        in.mode_play = true;
        in.playback_speed = 256.0f;
        in.native_tick_advance = 0.01f;
        in.per_frame_cap = 256;
        in.native_clamp_1x = 20;
        in.resumed_from_freeze = false;
        in.splice_drain_pending = false;
        in.continue_from_frame = 2200;
        in.playback_pos = 400;
        in.live_gate = 298;
        in.gate_align_rec = 299;
        in.splice_approved = false;
        return in;
    };

    {
        auto in = baseInput();
        auto d = ComputeTickDecision(in);
        check(!d.catchup_drain && !d.splice_parked && d.ticks_to_run == 256
                  && std::fabs(d.tick_advance - (0.01f / 256.0f)) < 1e-7f,
              "decision_fast_forward_scales_on_frame_1");
    }
    {
        auto in = baseInput();
        in.raw_ticks = 80;
        in.resumed_from_freeze = true;
        auto d = ComputeTickDecision(in);
        check(d.catchup_drain && d.ticks_to_run == 1
                  && std::fabs(d.tick_advance - 0.80f) < 1e-5f,
              "decision_freeze_during_fast_forward_drains_unscaled_owed");
    }
    {
        auto in = baseInput();
        in.mode_play = false;
        in.playback_speed = 1.0f;
        in.splice_drain_pending = true;
        in.raw_ticks = 9;
        auto d = ComputeTickDecision(in);
        check(d.catchup_drain && d.ticks_to_run == 1
                  && std::fabs(d.tick_advance - 0.09f) < 1e-5f,
              "decision_splice_drain_pending_drains_multi_tick_backlog");
    }
    {
        auto in = baseInput();
        in.mode_play = false;
        in.playback_speed = 1.0f;
        in.splice_drain_pending = true;
        in.raw_ticks = 1;
        auto d = ComputeTickDecision(in);
        check(!d.catchup_drain && d.ticks_to_run == 1
                  && std::fabs(d.tick_advance - 0.01f) < 1e-6f,
              "decision_splice_drain_pending_ignored_for_single_tick");
    }
    {
        auto in = baseInput();
        in.playback_pos = 2199;
        in.splice_approved = false;
        in.raw_ticks = 200;
        in.splice_drain_pending = true;
        auto d = ComputeTickDecision(in);
        check(d.splice_parked && !d.catchup_drain && d.ticks_to_run == 0,
              "decision_unapproved_parked_splice_emits_zero_ticks");
        in.splice_approved = true;
        in.splice_drain_pending = false;
        in.raw_ticks = 1;
        auto d2 = ComputeTickDecision(in);
        check(!d2.splice_parked && d2.ticks_to_run == 1,
              "decision_approved_splice_emits_single_resume_tick");
    }
    {
        auto in = baseInput();
        in.playback_pos = 2150;
        in.raw_ticks = 2;
        auto d = ComputeTickDecision(in);
        check(d.ticks_to_run == 49, "decision_fast_forward_clamps_to_remaining_before_splice");
    }
    {
        auto in = baseInput();
        in.mode_off = true;
        in.mode_play = false;
        in.playback_speed = 256.0f;
        in.splice_drain_pending = true;
        in.raw_ticks = 12;
        auto d = ComputeTickDecision(in);
        check(d.catchup_drain && d.ticks_to_run == 1
                  && std::fabs(d.tick_advance - 0.12f) < 1e-5f,
              "decision_stop_pays_back_cap_shortfall_in_one_tick");
    }
    {
        auto in = baseInput();
        in.mode_off = true;
        in.mode_play = false;
        in.playback_speed = 256.0f;
        in.raw_ticks = 35;
        auto d = ComputeTickDecision(in);
        check(!d.catchup_drain && d.ticks_to_run == 20
                  && std::fabs(d.tick_advance - 0.01f) < 1e-6f,
              "decision_off_mode_clamps_at_native_20_and_1x_advance");
    }
    {
        auto in = baseInput();
        in.mode_off = false;
        in.mode_play = false;
        in.playback_speed = 1.0f;
        in.raw_ticks = 35;
        auto d = ComputeTickDecision(in);
        check(!d.catchup_drain && d.ticks_to_run == 20,
              "decision_rec_mode_1x_clamps_at_native_20");
    }
    {
        auto in = baseInput();
        in.mode_off = false;
        in.mode_play = false;
        in.playback_speed = 2.0f;
        in.raw_ticks = 3;
        auto d = ComputeTickDecision(in);
        check(!d.catchup_drain && d.ticks_to_run == 3
                  && std::fabs(d.tick_advance - 0.005f) < 1e-6f,
              "decision_rec_mode_2x_does_not_fast_forward_scale");
    }
    {
        auto in = baseInput();
        in.playback_speed = std::numeric_limits<float>::quiet_NaN();
        in.raw_ticks = 35;
        auto d = ComputeTickDecision(in);
        check(!d.catchup_drain && d.ticks_to_run == 20
                  && std::fabs(d.tick_advance - 0.01f) < 1e-6f,
              "decision_nan_playback_speed_clamps_to_native_1x");
    }
    {
        auto in = baseInput();
        in.playback_speed = std::numeric_limits<float>::infinity();
        in.raw_ticks = 35;
        auto d = ComputeTickDecision(in);
        check(!d.catchup_drain && d.ticks_to_run == 20
                  && std::fabs(d.tick_advance - 0.01f) < 1e-6f,
              "decision_infinite_playback_speed_clamps_to_native_1x");
        in.playback_speed = 20000.0f;
        auto d2 = ComputeTickDecision(in);
        check(!d2.catchup_drain && d2.ticks_to_run == 20
                  && std::fabs(d2.tick_advance - 0.01f) < 1e-6f,
              "decision_overrange_playback_speed_clamps_to_native_1x");
        in.playback_speed = 1e-38f;
        auto d3 = ComputeTickDecision(in);
        check(!d3.catchup_drain && d3.ticks_to_run == 20
                  && std::fabs(d3.tick_advance - 0.01f) < 1e-6f,
              "decision_subnormal_playback_speed_uses_native_advance");
    }

    return FinishTests();
}

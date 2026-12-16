#pragma once
#include <cstdint>

inline constexpr uint32_t GATE_ALIGN_INVALID_SOURCE = 0xFFFFFFFFu;

inline constexpr uint32_t GATE_ALIGN_SPLICE_PENDING = 0xFFFFFFFFu;

inline constexpr uint32_t GATE_ALIGN_PRE_GATE_LEAD = 8u;

inline constexpr uint32_t COUNTDOWN_RELEASE_TICKS = 302;

inline uint32_t PredictedGate(uint32_t pos, uint32_t countdown_ticks) {
    return countdown_ticks < COUNTDOWN_RELEASE_TICKS
               ? pos + (COUNTDOWN_RELEASE_TICKS - countdown_ticks)
               : 0u;
}

inline uint32_t GateAlignedSplicePos(uint32_t continue_from_frame,
                                     uint32_t live_gate, uint32_t rec_gate) {
    if (rec_gate == 0 || continue_from_frame <= rec_gate) {
        return continue_from_frame;
    }
    if (live_gate == 0) {
        return GATE_ALIGN_SPLICE_PENDING;
    }
    return live_gate + (continue_from_frame - rec_gate);
}

inline uint32_t ContinueSpliceTickLimit(uint32_t pos, uint32_t splice, bool approved,
                                        uint32_t rec_gate) {
    if (splice == GATE_ALIGN_SPLICE_PENDING) {
        const uint32_t window =
            rec_gate > GATE_ALIGN_PRE_GATE_LEAD ? rec_gate - GATE_ALIGN_PRE_GATE_LEAD : 0u;
        return pos < window ? window - pos : 1u;
    }
    return pos < splice ? splice - pos : (approved ? 1u : 0u);
}

inline uint32_t GateAlignedInputSource(uint32_t pos, uint32_t live_gate,
                                       uint32_t rec_gate, uint32_t recorded_count) {
    if (rec_gate == 0 || rec_gate >= recorded_count) {
        return pos < recorded_count ? pos : GATE_ALIGN_INVALID_SOURCE;
    }

    if (live_gate == 0) {
        const uint32_t hold_from =
            rec_gate > GATE_ALIGN_PRE_GATE_LEAD ? rec_gate - GATE_ALIGN_PRE_GATE_LEAD : 0u;
        const uint32_t src = pos < hold_from ? pos : rec_gate;
        return src < recorded_count ? src : GATE_ALIGN_INVALID_SOURCE;
    }

    const int64_t offset = static_cast<int64_t>(pos) - static_cast<int64_t>(live_gate);
    const int64_t src = static_cast<int64_t>(rec_gate) + offset;
    return src < 0 || src >= static_cast<int64_t>(recorded_count)
               ? GATE_ALIGN_INVALID_SOURCE
               : static_cast<uint32_t>(src);
}

inline int32_t ScaleFastForwardTicks(int32_t realTick, float playback_speed, int32_t cap) {
    if (realTick <= 0 || cap <= 0 || !(playback_speed > 1.0f && playback_speed <= 10000.0f)) {
        return realTick;
    }
    if (realTick >= cap) {
        return cap;
    }
    const double scaled = static_cast<double>(realTick) * static_cast<double>(playback_speed);
    if (scaled >= static_cast<double>(cap)) {
        return cap;
    }
    return static_cast<int32_t>(scaled);
}

inline constexpr int32_t TICK_CAVE_CATCHUP_THRESHOLD = 50;

struct TickCaveInput {
    int32_t raw_ticks;
    bool mode_off;
    bool mode_play;
    float playback_speed;
    float native_tick_advance;
    int32_t per_frame_cap;
    int32_t native_clamp_1x;
    bool resumed_from_freeze;
    bool splice_drain_pending;
    uint32_t continue_from_frame;
    uint32_t playback_pos;
    uint32_t live_gate;
    uint32_t gate_align_rec;
    bool splice_approved;
};

struct TickCaveDecision {
    int32_t ticks_to_run;
    float tick_advance;
    bool catchup_drain;
    bool splice_parked;
};

inline TickCaveDecision ComputeTickDecision(const TickCaveInput& in) {
    const bool speed_valid = in.playback_speed >= 0.01f && in.playback_speed <= 10000.0f;
    const float speed = speed_valid ? in.playback_speed : 1.0f;
    const bool fast_forward = in.mode_play && speed > 1.0f;
    const uint32_t aligned_splice =
        GateAlignedSplicePos(in.continue_from_frame, in.live_gate, in.gate_align_rec);
    const bool splice_parked = in.continue_from_frame > 0 && in.mode_play
                               && in.gate_align_rec != 0 && !in.splice_approved
                               && in.playback_pos >= aligned_splice;
    const bool catchup_drain =
        !splice_parked
        && ((in.raw_ticks > TICK_CAVE_CATCHUP_THRESHOLD
             && (in.mode_off || speed == 1.0f || in.resumed_from_freeze))
            || (in.splice_drain_pending && in.raw_ticks > 1));

    if (catchup_drain) {
        return TickCaveDecision{
            1,
            static_cast<float>(in.raw_ticks) * in.native_tick_advance,
            true,
            false,
        };
    }

    int32_t realTick = in.raw_ticks;
    if (fast_forward && !splice_parked) {
        realTick = ScaleFastForwardTicks(realTick, speed, in.per_frame_cap);
    }
    if (in.continue_from_frame > 0 && in.mode_play) {
        const int32_t remaining = static_cast<int32_t>(ContinueSpliceTickLimit(
            in.playback_pos, aligned_splice,
            in.gate_align_rec == 0 || in.splice_approved, in.gate_align_rec));
        if (realTick > remaining) {
            realTick = remaining;
        }
    }
    if (realTick < 0) {
        realTick = 0;
    }
    if (realTick > in.per_frame_cap) {
        realTick = in.per_frame_cap;
    }
    if ((in.mode_off || speed <= 1.0f) && realTick > in.native_clamp_1x) {
        realTick = in.native_clamp_1x;
    }
    if (splice_parked) {
        realTick = 0;
    }

    const float tick_advance =
        (!in.mode_off && speed != 1.0f)
            ? (in.native_tick_advance / speed)
            : in.native_tick_advance;

    return TickCaveDecision{
        realTick,
        tick_advance,
        false,
        splice_parked,
    };
}

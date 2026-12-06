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

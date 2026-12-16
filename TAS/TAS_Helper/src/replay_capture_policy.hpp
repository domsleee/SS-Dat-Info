#pragma once
#include <cstdint>

struct ReplayCaptureState {
    uint32_t cached = 0;
    uint32_t rejected = 0;
};

inline bool ReplayCaptureRevalidate(bool still_human, ReplayCaptureState& st) {
    if (st.cached == 0 || still_human) return false;
    st.cached = 0;
    return true;
}

inline bool ReplayCaptureAdopt(uint32_t incoming, bool incoming_is_human, ReplayCaptureState& st) {
    if (incoming == 0 || incoming == st.cached) return false;
    if (!incoming_is_human) {
        st.rejected++;
        return false;
    }
    st.cached = incoming;
    return true;
}

#pragma once
#include <cstddef>
#include <string.h>

namespace levelpath {

inline bool IsSep(char c) { return c == '/' || c == (char)0x5C; }

inline char Lower(char c) { return (c >= 'A' && c <= 'Z') ? (char)(c + 32) : c; }

inline int MatchOne(const char* p, size_t n, const char* const* table, int count) {
    for (int t = 0; t < count; t++) {
        if (strlen(table[t]) == n && _strnicmp(p, table[t], n) == 0) return t;
    }
    return -1;
}

inline const char* const AREAS[4] = { "forest", "alpine", "village", "practice" };
inline const char* const DIFFS[3] = { "easy", "medium", "hard" };

inline bool HasSegmentNoCase(const char* path, const char* seg) {
    if (!path || !seg) return false;
    size_t sl = 0;
    while (seg[sl]) sl++;
    for (size_t i = 0; path[i]; i++) {
        if (i != 0 && !IsSep(path[i - 1])) continue;
        size_t j = 0;
        while (j < sl && path[i + j] && Lower(path[i + j]) == seg[j]) j++;
        if (j != sl) continue;
        char after = path[i + sl];
        if (after == '\0' || IsSep(after)) return true;
    }
    return false;
}

inline bool IsPlausible(const char* s) {
    if (!s || !s[0]) return false;
    return HasSegmentNoCase(s, "levels") && HasSegmentNoCase(s, "tracks");
}

inline int AreaFrom(const char* path) {
    if (!path) return -1;
    for (size_t i = 0; path[i]; i++) {
        if (Lower(path[i]) != 'l') continue;
        if (i != 0 && !IsSep(path[i - 1])) continue;
        size_t j = 0;
        const char* w = "levels";
        while (w[j] && path[i + j] && Lower(path[i + j]) == w[j]) j++;
        if (w[j]) continue;
        size_t k = i + j;
        if (!IsSep(path[k])) continue;
        const char* seg = path + k + 1;
        size_t len = 0;
        while (seg[len] && !IsSep(seg[len])) len++;
        int a = MatchOne(seg, len, AREAS, 4);
        if (a >= 0) return a;
    }
    return -1;
}

inline int LevelIdFrom(int pathArea, const char* setupArea, const char* setupDifficulty) {
    if (pathArea < 0 || pathArea > 3) return -1;
    if (pathArea == 3) return 9;
    if (!setupArea || !setupDifficulty) return -1;
    size_t an = 0; while (setupArea[an]) an++;
    size_t dn = 0; while (setupDifficulty[dn]) dn++;
    const int sa = MatchOne(setupArea, an, AREAS, 4);
    const int sd = MatchOne(setupDifficulty, dn, DIFFS, 3);
    if (sa != pathArea || sd < 0) return -1;
    return pathArea * 3 + sd;
}

}

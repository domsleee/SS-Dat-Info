#pragma once
#include <cstdint>
#include <string.h>

namespace menumodel {

constexpr uint32_t kMaxItems = 24;
constexpr uint32_t kNameMax = 32;
constexpr uint32_t kLabelMax = 40;

template <typename GetModal>
bool UnobscuredMenu(uint32_t page, uint32_t container, GetModal get_modal) {
    return page >= 0x10000 && container >= 0x10000 &&
           !get_modal(page) && (page == container || !get_modal(container));
}

struct MenuItem {
    uint32_t comp = 0;
    char name[kNameMax] = {};
    char label[kLabelMax] = {};
    uint8_t enabled = 0, visible = 0, focused = 0;
};

struct MenuSnapshot {
    uint32_t selector = 0xFFFFFFFFu;
    uint32_t count = 0;
    uint32_t container = 0;
    MenuItem items[kMaxItems];
};

struct TextWriter {
    char* out;
    uint32_t cap;
    uint32_t len = 0;
    bool overflow = false;

    void Put(char c) {
        if (len + 1 < cap) out[len++] = c;
        else overflow = true;
    }
    void Put(const char* s) {
        for (; *s; s++) Put(*s);
    }
    void PutU32(uint32_t v) {
        char digits[10];
        int n = 0;
        do {
            digits[n++] = (char)('0' + v % 10);
            v /= 10;
        } while (v);
        while (n) Put(digits[--n]);
    }
    void PutHex(uint32_t v) {
        for (int shift = 28; shift >= 0; shift -= 4) Put("0123456789ABCDEF"[(v >> shift) & 0xF]);
    }
    void PutJson(const char* s) {
        Put('"');
        for (; *s; s++) {
            if (*s == '"' || *s == '\\') Put('\\');
            Put(*s);
        }
        Put('"');
    }
    const char* Finish() {
        if (cap) out[len] = 0;
        return out;
    }
};

inline uint32_t BuildDoc(const MenuSnapshot& s, const char* screen, char* out, uint32_t cap) {
    if (cap == 0) return 0;
    out[0] = 0;
    if (!screen || !screen[0]) return 0;
    TextWriter w{out, cap};
    w.Put("{\"screen\":");
    w.PutJson(screen);
    w.Put(",\"sel\":");
    if (s.selector == 0xFFFFFFFFu) w.Put("null");
    else w.PutU32(s.selector);
    w.Put(",\"items\":[");
    for (uint32_t i = 0; i < s.count; i++) {
        const auto& it = s.items[i];
        if (i) w.Put(',');
        w.Put("{\"label\":");
        w.PutJson(it.label);
        w.Put(",\"id\":");
        w.PutJson(it.name);
        w.Put(",\"en\":");
        w.Put(it.enabled ? "true" : "false");
        w.Put(",\"vis\":");
        w.Put(it.visible ? "true" : "false");
        w.Put('}');
    }
    w.Put("]}");
    if (w.overflow) {
        out[0] = 0;
        return 0;
    }
    w.Finish();
    return w.len;
}

inline int FindTarget(const MenuSnapshot& s, const char* target) {
    if (!target || !target[0]) return -1;
    for (uint32_t i = 0; i < s.count; i++)
        if (s.items[i].name[0] && _stricmp(s.items[i].name, target) == 0) return (int)i;
    if ((target[0] == 'I' || target[0] == 'i') && (target[1] == 'D' || target[1] == 'd') && target[2] == '_') return -1;
    for (uint32_t i = 0; i < s.count; i++)
        if (s.items[i].label[0] && _stricmp(s.items[i].label, target) == 0) return (int)i;
    return -1;
}

}

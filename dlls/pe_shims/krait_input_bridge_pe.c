// SPDX-License-Identifier: GPL-3.0-only
//
// In-prefix Win32 keyboard, mouse, and window-focus bridge for krait-play.
// Polls newline-delimited ASCII commands from KRAIT_BRIDGE_CMD_FILE and writes
// acks to KRAIT_BRIDGE_ACK_FILE without opening any host input device nodes.

#include <stdint.h>

extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void* CreateFileA(const char* path, uint32_t access, uint32_t share, void* sa, uint32_t disposition,
                         uint32_t flags, void* tmpl);
extern int32_t ReadFile(void* file, void* buf, uint32_t to_read, uint32_t* read_out, void* ov);
extern int32_t WriteFile(void* file, const void* buf, uint32_t to_write, uint32_t* written_out, void* ov);
extern int32_t GetFileSizeEx(void* file, int64_t* size_out);
extern int32_t SetFilePointerEx(void* file, int64_t dist, int64_t* new_pos, uint32_t method);
extern int32_t CloseHandle(void* handle);
extern void Sleep(uint32_t ms);
extern void ExitProcess(uint32_t code);
extern void OutputDebugStringA(const char* msg);

typedef struct WinRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
} WinRect;

typedef struct WinPoint {
    int32_t x;
    int32_t y;
} WinPoint;

typedef struct WinMouseInput {
    int32_t dx;
    int32_t dy;
    uint32_t mouseData;
    uint32_t dwFlags;
    uint32_t time;
    uint32_t pad;
    uint64_t dwExtraInfo;
} WinMouseInput;

typedef struct WinKeybdInput {
    uint16_t wVk;
    uint16_t wScan;
    uint32_t dwFlags;
    uint32_t time;
    uint32_t pad;
    uint64_t dwExtraInfo;
    uint64_t tail_pad;
} WinKeybdInput;

typedef struct WinInput {
    uint32_t type;
    uint32_t pad;
    union {
        WinMouseInput mi;
        WinKeybdInput ki;
    } u;
} WinInput;

typedef int32_t (*EnumWindowsProc)(void* hwnd, intptr_t lparam);

extern int32_t EnumWindows(EnumWindowsProc proc, intptr_t lparam);
extern int32_t IsWindowVisible(void* hwnd);
extern int32_t GetWindowRect(void* hwnd, WinRect* rect);
extern int32_t GetClientRect(void* hwnd, WinRect* rect);
extern int32_t ClientToScreen(void* hwnd, WinPoint* pt);
extern int32_t GetWindowTextA(void* hwnd, char* buf, int32_t max_count);
extern int32_t SetForegroundWindow(void* hwnd);
extern int32_t ShowWindow(void* hwnd, int32_t cmd);
extern int32_t SetCursorPos(int32_t x, int32_t y);
extern uint32_t SendInput(uint32_t count, WinInput* inputs, int32_t size);
extern int32_t PostMessageA(void* hwnd, uint32_t msg, uintptr_t wparam, intptr_t lparam);
extern uint32_t MapVirtualKeyA(uint32_t code, uint32_t map_type);
extern int32_t GetSystemMetrics(int32_t index);

#define GENERIC_READ 0x80000000u
#define GENERIC_WRITE 0x40000000u
#define FILE_SHARE_ALL 0x00000007u
#define OPEN_EXISTING 3u
#define OPEN_ALWAYS 4u
#define FILE_ATTRIBUTE_NORMAL 0x00000080u
#define FILE_BEGIN 0u
#define FILE_END 2u
#define INVALID_HANDLE ((void*)(intptr_t)(-1))

#define INPUT_MOUSE 0u
#define INPUT_KEYBOARD 1u

#define KEYEVENTF_EXTENDEDKEY 0x0001u
#define KEYEVENTF_KEYUP 0x0002u

#define MOUSEEVENTF_MOVE 0x0001u
#define MOUSEEVENTF_LEFTDOWN 0x0002u
#define MOUSEEVENTF_LEFTUP 0x0004u
#define MOUSEEVENTF_RIGHTDOWN 0x0008u
#define MOUSEEVENTF_RIGHTUP 0x0010u
#define MOUSEEVENTF_MIDDLEDOWN 0x0020u
#define MOUSEEVENTF_MIDDLEUP 0x0040u
#define MOUSEEVENTF_ABSOLUTE 0x8000u

#define WM_KEYDOWN 0x0100u
#define WM_KEYUP 0x0101u
#define WM_MOUSEMOVE 0x0200u
#define WM_LBUTTONDOWN 0x0201u
#define WM_LBUTTONUP 0x0202u
#define WM_RBUTTONDOWN 0x0204u
#define WM_RBUTTONUP 0x0205u
#define WM_MBUTTONDOWN 0x0207u
#define WM_MBUTTONUP 0x0208u

#define SW_RESTORE 9

static char g_cmd_path[512];
static char g_ack_path[512];
static uint32_t g_ack_seq = 0u;

typedef struct FindWinCtx {
    void* best_hwnd;
    int64_t best_area;
    WinRect best_rect;
} FindWinCtx;

static void br_zero(void* dst, uint64_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    uint64_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static uint32_t br_strlen(const char* s) {
    uint32_t n = 0u;
    while (s[n] != '\0') {
        n++;
    }
    return n;
}

static char br_lower(char c) {
    if (c >= 'A' && c <= 'Z') {
        return (char)(c + ('a' - 'A'));
    }
    return c;
}

static int32_t br_contains_ci(const char* haystack, const char* needle) {
    uint32_t i;
    uint32_t j;
    if (!haystack || !needle) {
        return 0;
    }
    for (i = 0u; haystack[i] != '\0'; ++i) {
        for (j = 0u; needle[j] != '\0'; ++j) {
            if (haystack[i + j] == '\0' || br_lower(haystack[i + j]) != br_lower(needle[j])) {
                break;
            }
        }
        if (needle[j] == '\0') {
            return 1;
        }
    }
    return 0;
}

static int32_t br_streq(const char* a, const char* b) {
    uint32_t i = 0u;
    while (a[i] != '\0' && b[i] != '\0') {
        if (a[i] != b[i]) {
            return 0;
        }
        i++;
    }
    return a[i] == b[i];
}

static char* br_append_str(char* dst, const char* end, const char* s) {
    while (*s != '\0' && dst < end) {
        *dst++ = *s++;
    }
    return dst;
}

static char* br_append_i64(char* dst, const char* end, int64_t val) {
    char tmp[32];
    int32_t idx = 0;
    uint64_t uval;
    if (val < 0 && dst < end) {
        *dst++ = '-';
        uval = (uint64_t)(-(val + 1)) + 1u;
    } else {
        uval = (uint64_t)val;
    }
    if (uval == 0u) {
        if (dst < end) {
            *dst++ = '0';
        }
        return dst;
    }
    while (uval > 0u && idx < 31) {
        tmp[idx++] = (char)('0' + (uval % 10u));
        uval /= 10u;
    }
    while (idx > 0 && dst < end) {
        *dst++ = tmp[--idx];
    }
    return dst;
}

static void br_write_ack(const char* status, int32_t x, int32_t y, int32_t w, int32_t h) {
    char buf[160];
    char* p = buf;
    char* end = buf + sizeof(buf) - 1u;
    void* fh;
    int64_t new_pos = 0;
    uint32_t written = 0u;

    if (g_ack_path[0] == '\0') {
        return;
    }
    g_ack_seq++;
    p = br_append_str(p, end, status);
    p = br_append_str(p, end, " ");
    p = br_append_i64(p, end, (int64_t)g_ack_seq);
    p = br_append_str(p, end, " ");
    p = br_append_i64(p, end, (int64_t)x);
    p = br_append_str(p, end, " ");
    p = br_append_i64(p, end, (int64_t)y);
    p = br_append_str(p, end, " ");
    p = br_append_i64(p, end, (int64_t)w);
    p = br_append_str(p, end, " ");
    p = br_append_i64(p, end, (int64_t)h);
    p = br_append_str(p, end, "\n");

    fh = CreateFileA(g_ack_path, GENERIC_WRITE, FILE_SHARE_ALL, (void*)0, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, (void*)0);
    if (fh == INVALID_HANDLE) {
        return;
    }
    SetFilePointerEx(fh, 0, &new_pos, FILE_END);
    WriteFile(fh, buf, (uint32_t)(p - buf), &written, (void*)0);
    CloseHandle(fh);
}

static int32_t enum_win_cb(void* hwnd, intptr_t lparam) {
    FindWinCtx* ctx = (FindWinCtx*)lparam;
    WinRect r;
    int32_t w;
    int32_t h;
    int64_t area;
    char title[256];

    if (!IsWindowVisible(hwnd)) {
        return 1;
    }
    br_zero(&r, (uint64_t)sizeof(r));
    if (!GetWindowRect(hwnd, &r)) {
        return 1;
    }
    w = r.right - r.left;
    h = r.bottom - r.top;
    if (w < 320 || h < 200) {
        return 1;
    }
    title[0] = '\0';
    GetWindowTextA(hwnd, title, (int32_t)sizeof(title));
    if (br_contains_ci(title, "xalia") || br_contains_ci(title, "default ime") || br_contains_ci(title, "msctfime") ||
        br_contains_ci(title, "wine system tray")) {
        return 1;
    }
    area = (int64_t)w * (int64_t)h;
    if (area > ctx->best_area) {
        ctx->best_area = area;
        ctx->best_hwnd = hwnd;
        ctx->best_rect = r;
    }
    return 1;
}

static void* find_game_window(WinRect* out_rect) {
    FindWinCtx ctx;
    br_zero(&ctx, (uint64_t)sizeof(ctx));
    EnumWindows(enum_win_cb, (intptr_t)&ctx);
    if (ctx.best_hwnd && out_rect) {
        *out_rect = ctx.best_rect;
    }
    return ctx.best_hwnd;
}

static int32_t is_extended_vk(uint32_t vk) {
    return (vk >= 0x21u && vk <= 0x2Eu) || vk == 0x5Bu || vk == 0x5Cu || vk == 0xA3u || vk == 0xA5u;
}

static void send_key_event(void* hwnd, uint32_t vk, int32_t is_up) {
    WinInput inp;
    uint32_t scan = MapVirtualKeyA(vk, 0u);
    uint32_t flags = is_up ? KEYEVENTF_KEYUP : 0u;
    uint32_t lp_bits = 1u | ((scan & 0xFFu) << 16);

    if (is_extended_vk(vk)) {
        flags |= KEYEVENTF_EXTENDEDKEY;
        lp_bits |= (1u << 24);
    }
    if (is_up) {
        lp_bits |= (3u << 30);
    }

    br_zero(&inp, (uint64_t)sizeof(inp));
    inp.type = INPUT_KEYBOARD;
    inp.u.ki.wVk = (uint16_t)vk;
    inp.u.ki.wScan = (uint16_t)scan;
    inp.u.ki.dwFlags = flags;
    if (SendInput(1u, &inp, (int32_t)sizeof(WinInput)) == 0u && hwnd) {
        PostMessageA(hwnd, is_up ? WM_KEYUP : WM_KEYDOWN, (uintptr_t)vk, (intptr_t)(uintptr_t)lp_bits);
    }
}

static void map_client_point(void* hwnd, int32_t nx_10000, int32_t ny_10000, int32_t* out_cx, int32_t* out_cy,
                             int32_t* out_sx, int32_t* out_sy) {
    WinRect cr;
    WinPoint origin;
    int32_t cw = 1280;
    int32_t ch = 720;
    int32_t cx;
    int32_t cy;

    if (nx_10000 < 0) {
        nx_10000 = 0;
    }
    if (nx_10000 > 10000) {
        nx_10000 = 10000;
    }
    if (ny_10000 < 0) {
        ny_10000 = 0;
    }
    if (ny_10000 > 10000) {
        ny_10000 = 10000;
    }

    origin.x = 0;
    origin.y = 0;
    br_zero(&cr, (uint64_t)sizeof(cr));
    if (hwnd && GetClientRect(hwnd, &cr)) {
        if (cr.right - cr.left > 0) {
            cw = cr.right - cr.left;
        }
        if (cr.bottom - cr.top > 0) {
            ch = cr.bottom - cr.top;
        }
        ClientToScreen(hwnd, &origin);
    }
    cx = (int32_t)(((int64_t)cw * (int64_t)nx_10000) / 10000);
    cy = (int32_t)(((int64_t)ch * (int64_t)ny_10000) / 10000);
    if (cx >= cw) {
        cx = cw - 1;
    }
    if (cy >= ch) {
        cy = ch - 1;
    }
    *out_cx = cx;
    *out_cy = cy;
    *out_sx = origin.x + cx;
    *out_sy = origin.y + cy;
}

static void send_mouse_move(void* hwnd, int32_t nx_10000, int32_t ny_10000, int32_t* out_cx, int32_t* out_cy,
                            int32_t* out_sx, int32_t* out_sy) {
    WinInput inp;
    int32_t sm_w = GetSystemMetrics(0);
    int32_t sm_h = GetSystemMetrics(1);
    int32_t cx = 0;
    int32_t cy = 0;
    int32_t sx = 0;
    int32_t sy = 0;
    int32_t abs_x;
    int32_t abs_y;

    map_client_point(hwnd, nx_10000, ny_10000, &cx, &cy, &sx, &sy);
    SetCursorPos(sx, sy);

    if (sm_w <= 1) {
        sm_w = 2;
    }
    if (sm_h <= 1) {
        sm_h = 2;
    }
    abs_x = (int32_t)(((int64_t)sx * 65535) / (int64_t)(sm_w - 1));
    abs_y = (int32_t)(((int64_t)sy * 65535) / (int64_t)(sm_h - 1));

    br_zero(&inp, (uint64_t)sizeof(inp));
    inp.type = INPUT_MOUSE;
    inp.u.mi.dx = abs_x;
    inp.u.mi.dy = abs_y;
    inp.u.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE;
    if (SendInput(1u, &inp, (int32_t)sizeof(WinInput)) == 0u && hwnd) {
        uint32_t lp_bits = ((uint32_t)cx & 0xFFFFu) | (((uint32_t)cy & 0xFFFFu) << 16);
        PostMessageA(hwnd, WM_MOUSEMOVE, 0u, (intptr_t)(uintptr_t)lp_bits);
    }
    if (out_cx) {
        *out_cx = cx;
    }
    if (out_cy) {
        *out_cy = cy;
    }
    if (out_sx) {
        *out_sx = sx;
    }
    if (out_sy) {
        *out_sy = sy;
    }
}

static void send_mouse_btn(void* hwnd, int32_t btn, int32_t is_up, int32_t cx, int32_t cy) {
    WinInput inp;
    uint32_t mi_flag;
    uint32_t wm;
    uintptr_t wparam = 0u;
    uint32_t lp_bits = ((uint32_t)cx & 0xFFFFu) | (((uint32_t)cy & 0xFFFFu) << 16);

    if (btn == 1) {
        mi_flag = is_up ? MOUSEEVENTF_RIGHTUP : MOUSEEVENTF_RIGHTDOWN;
        wm = is_up ? WM_RBUTTONUP : WM_RBUTTONDOWN;
        wparam = is_up ? 0u : 2u;
    } else if (btn == 2) {
        mi_flag = is_up ? MOUSEEVENTF_MIDDLEUP : MOUSEEVENTF_MIDDLEDOWN;
        wm = is_up ? WM_MBUTTONUP : WM_MBUTTONDOWN;
        wparam = is_up ? 0u : 16u;
    } else {
        mi_flag = is_up ? MOUSEEVENTF_LEFTUP : MOUSEEVENTF_LEFTDOWN;
        wm = is_up ? WM_LBUTTONUP : WM_LBUTTONDOWN;
        wparam = is_up ? 0u : 1u;
    }

    br_zero(&inp, (uint64_t)sizeof(inp));
    inp.type = INPUT_MOUSE;
    inp.u.mi.dwFlags = mi_flag;
    if (SendInput(1u, &inp, (int32_t)sizeof(WinInput)) == 0u && hwnd) {
        PostMessageA(hwnd, wm, wparam, (intptr_t)(uintptr_t)lp_bits);
    }
}

static int32_t parse_next_int(const char** cursor, int32_t* out) {
    const char* p = *cursor;
    int32_t neg = 0;
    int64_t val = 0;
    int32_t digits = 0;
    while (*p == ' ' || *p == '\t') {
        p++;
    }
    if (*p == '-') {
        neg = 1;
        p++;
    }
    while (*p >= '0' && *p <= '9') {
        if (val > 214748364LL) {
            return 0;
        }
        val = val * 10 + (int64_t)(*p - '0');
        p++;
        digits++;
    }
    *cursor = p;
    if (digits == 0) {
        return 0;
    }
    if (neg) {
        val = -val;
    }
    if (val < (-2147483647LL - 1LL) || val > 2147483647LL) {
        return 0;
    }
    *out = (int32_t)val;
    return 1;
}

static void handle_command_line(const char* line) {
    char cmd[32];
    uint32_t ci = 0u;
    const char* p = line;
    WinRect r;
    void* hwnd;

    while (*p == ' ' || *p == '\t' || *p == '\r') {
        p++;
    }
    while (*p != '\0' && *p != ' ' && *p != '\t' && *p != '\r' && ci < (uint32_t)(sizeof(cmd) - 1u)) {
        cmd[ci++] = *p++;
    }
    cmd[ci] = '\0';
    if (ci == 0u) {
        return;
    }

    br_zero(&r, (uint64_t)sizeof(r));
    if (br_streq(cmd, "QUIT")) {
        br_write_ack("OK", 0, 0, 0, 0);
        ExitProcess(0u);
    }

    hwnd = find_game_window(&r);
    if (br_streq(cmd, "FOCUS")) {
        if (hwnd) {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
            br_write_ack("OK", r.left, r.top, r.right - r.left, r.bottom - r.top);
        } else {
            br_write_ack("NOWIN", 0, 0, 0, 0);
        }
        return;
    }

    if (br_streq(cmd, "KEY_DOWN")) {
        int32_t vk = 0;
        if (!parse_next_int(&p, &vk)) {
            br_write_ack("ERR", 0, 0, 0, 0);
            return;
        }
        if (hwnd) {
            SetForegroundWindow(hwnd);
        }
        send_key_event(hwnd, (uint32_t)vk, 0);
        br_write_ack("OK", r.left, r.top, r.right - r.left, r.bottom - r.top);
        return;
    }

    if (br_streq(cmd, "KEY_UP")) {
        int32_t vk = 0;
        if (!parse_next_int(&p, &vk)) {
            br_write_ack("ERR", 0, 0, 0, 0);
            return;
        }
        send_key_event(hwnd, (uint32_t)vk, 1);
        br_write_ack("OK", r.left, r.top, r.right - r.left, r.bottom - r.top);
        return;
    }

    if (br_streq(cmd, "KEY_TAP")) {
        int32_t vk = 0;
        int32_t hold_ms = 80;
        if (!parse_next_int(&p, &vk)) {
            br_write_ack("ERR", 0, 0, 0, 0);
            return;
        }
        (void)parse_next_int(&p, &hold_ms);
        if (hold_ms < 10) {
            hold_ms = 10;
        } else if (hold_ms > 30000) {
            hold_ms = 30000;
        }
        if (hwnd) {
            SetForegroundWindow(hwnd);
        }
        send_key_event(hwnd, (uint32_t)vk, 0);
        Sleep((uint32_t)hold_ms);
        send_key_event(hwnd, (uint32_t)vk, 1);
        br_write_ack("OK", r.left, r.top, r.right - r.left, r.bottom - r.top);
        return;
    }

    if (br_streq(cmd, "MOUSE_MOVE")) {
        int32_t nx = 5000;
        int32_t ny = 5000;
        int32_t sx = 0;
        int32_t sy = 0;
        if (!parse_next_int(&p, &nx) || !parse_next_int(&p, &ny)) {
            br_write_ack("ERR", 0, 0, 0, 0);
            return;
        }
        send_mouse_move(hwnd, nx, ny, (int32_t*)0, (int32_t*)0, &sx, &sy);
        br_write_ack("OK", sx, sy, r.right - r.left, r.bottom - r.top);
        return;
    }

    if (br_streq(cmd, "MOUSE_CLICK")) {
        int32_t nx = 5000;
        int32_t ny = 5000;
        int32_t btn = 0;
        int32_t hold_ms = 80;
        int32_t cx = 0;
        int32_t cy = 0;
        int32_t sx = 0;
        int32_t sy = 0;
        if (!parse_next_int(&p, &nx) || !parse_next_int(&p, &ny)) {
            br_write_ack("ERR", 0, 0, 0, 0);
            return;
        }
        (void)parse_next_int(&p, &btn);
        (void)parse_next_int(&p, &hold_ms);
        if (hold_ms < 10) {
            hold_ms = 10;
        } else if (hold_ms > 30000) {
            hold_ms = 30000;
        }
        if (hwnd) {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
        send_mouse_move(hwnd, nx, ny, &cx, &cy, &sx, &sy);
        Sleep(20u);
        send_mouse_btn(hwnd, btn, 0, cx, cy);
        Sleep((uint32_t)hold_ms);
        send_mouse_btn(hwnd, btn, 1, cx, cy);
        br_write_ack("OK", sx, sy, r.right - r.left, r.bottom - r.top);
        return;
    }

    br_write_ack("ERR", 0, 0, 0, 0);
}

void KraitBridgeEntry(void) {
    uint32_t cmd_len = GetEnvironmentVariableA("KRAIT_BRIDGE_CMD_FILE", g_cmd_path, (uint32_t)sizeof(g_cmd_path));
    uint32_t ack_len = GetEnvironmentVariableA("KRAIT_BRIDGE_ACK_FILE", g_ack_path, (uint32_t)sizeof(g_ack_path));
    int64_t offset = 0;
    char pending[1024];
    uint32_t pending_len = 0u;

    (void)br_strlen;
    if (ack_len == 0u || ack_len >= (uint32_t)sizeof(g_ack_path)) {
        g_ack_path[0] = '\0';
    }
    if (cmd_len == 0u || cmd_len >= (uint32_t)sizeof(g_cmd_path)) {
        OutputDebugStringA("[krait:input-bridge] KRAIT_BRIDGE_CMD_FILE not set\n");
        ExitProcess(1u);
    }

    OutputDebugStringA("[krait:input-bridge] started\n");
    br_write_ack("READY", 0, 0, 0, 0);

    for (;;) {
        void* fh = CreateFileA(g_cmd_path, GENERIC_READ, FILE_SHARE_ALL, (void*)0, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL,
                               (void*)0);
        if (fh != INVALID_HANDLE) {
            int64_t fsz = 0;
            int64_t new_pos = 0;
            if (GetFileSizeEx(fh, &fsz) && fsz < offset) {
                offset = 0;
                pending_len = 0u;
            }
            if (SetFilePointerEx(fh, offset, &new_pos, FILE_BEGIN)) {
                char chunk[512];
                uint32_t got = 0u;
                while (ReadFile(fh, chunk, (uint32_t)sizeof(chunk), &got, (void*)0) && got > 0u) {
                    uint32_t i;
                    offset += (int64_t)got;
                    for (i = 0u; i < got; ++i) {
                        char c = chunk[i];
                        if (c == '\n') {
                            pending[pending_len] = '\0';
                            handle_command_line(pending);
                            pending_len = 0u;
                        } else if (c != '\r' && pending_len < (uint32_t)(sizeof(pending) - 1u)) {
                            pending[pending_len++] = c;
                        }
                    }
                }
            }
            CloseHandle(fh);
        }
        Sleep(10u);
    }
}

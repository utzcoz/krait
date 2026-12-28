// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern void OutputDebugStringA(const char* msg);

static int32_t g_last_err = 0;
static uint64_t g_next_ev = 1u;

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:ws2_32_x] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

int32_t WSAStartup(uint16_t ver, uint8_t* data) {
    if (data) {
        data[0] = (uint8_t)(ver & 0xFFu);
        data[1] = (uint8_t)((ver >> 8) & 0xFFu);
        data[2] = 2u;
        data[3] = 2u;
    }
    g_last_err = 0;
    return 0;
}
int32_t WSACleanup(void) {
    return 0;
}
int32_t WSAGetLastError(void) {
    return g_last_err;
}
void WSASetLastError(int32_t e) {
    g_last_err = e;
}
int64_t socket(int32_t af, int32_t t, int32_t p) {
    (void)af;
    (void)t;
    (void)p;
    g_last_err = 10047;
    return -1;
}
int32_t closesocket(int64_t s) {
    (void)s;
    return 0;
}
int32_t ioctlsocket(int64_t s, uint64_t c, uint32_t* a) {
    (void)s;
    (void)c;
    (void)a;
    return -1;
}
int32_t bind(int64_t s, const void* a, int32_t l) {
    (void)s;
    (void)a;
    (void)l;
    return -1;
}
int32_t listen(int64_t s, int32_t b) {
    (void)s;
    (void)b;
    return -1;
}
int64_t accept(int64_t s, void* a, int32_t* l) {
    (void)s;
    (void)a;
    (void)l;
    return -1;
}
int32_t connect(int64_t s, const void* a, int32_t l) {
    (void)s;
    (void)a;
    (void)l;
    return -1;
}
int32_t send(int64_t s, const void* b, int32_t l, int32_t f) {
    (void)s;
    (void)b;
    (void)l;
    (void)f;
    return -1;
}
int32_t recv(int64_t s, void* b, int32_t l, int32_t f) {
    (void)s;
    (void)b;
    (void)l;
    (void)f;
    return -1;
}
int32_t sendto(int64_t s, const void* b, int32_t l, int32_t f, const void* a, int32_t al) {
    (void)s;
    (void)b;
    (void)l;
    (void)f;
    (void)a;
    (void)al;
    return -1;
}
int32_t recvfrom(int64_t s, void* b, int32_t l, int32_t f, void* a, int32_t* al) {
    (void)s;
    (void)b;
    (void)l;
    (void)f;
    (void)a;
    (void)al;
    return -1;
}
int32_t shutdown(int64_t s, int32_t h) {
    (void)s;
    (void)h;
    return 0;
}
int32_t setsockopt(int64_t s, int32_t lv, int32_t o, const void* v, int32_t ol) {
    (void)s;
    (void)lv;
    (void)o;
    (void)v;
    (void)ol;
    return 0;
}
int32_t getsockopt(int64_t s, int32_t lv, int32_t o, void* v, int32_t* ol) {
    (void)s;
    (void)lv;
    (void)o;
    (void)v;
    (void)ol;
    return -1;
}
int32_t getsockname(int64_t s, void* a, int32_t* l) {
    (void)s;
    (void)a;
    (void)l;
    return -1;
}
int32_t getpeername(int64_t s, void* a, int32_t* l) {
    (void)s;
    (void)a;
    (void)l;
    return -1;
}
int32_t select(int32_t n, void* r, void* w, void* e, void* t) {
    (void)n;
    (void)r;
    (void)w;
    (void)e;
    (void)t;
    return 0;
}
int32_t WSAPoll(void* f, uint64_t n, int32_t t) {
    (void)f;
    (void)n;
    (void)t;
    return 0;
}
int32_t getaddrinfo(const char* n, const char* s, const void* h, void** r) {
    (void)n;
    (void)s;
    (void)h;
    if (r) {
        *r = (void*)0;
    }
    return 11001;
}
void freeaddrinfo(void* r) {
    (void)r;
}
int32_t getnameinfo(const void* a, int32_t al, char* h, uint32_t hl, char* s, uint32_t sl, int32_t f) {
    (void)a;
    (void)al;
    (void)h;
    (void)hl;
    (void)s;
    (void)sl;
    (void)f;
    return 11001;
}
int32_t gethostname(char* n, int32_t l) {
    if (n && l > 0) {
        n[0] = '\0';
    }
    return 0;
}
int32_t inet_pton(int32_t af, const char* s, void* d) {
    (void)af;
    (void)s;
    (void)d;
    return 0;
}
const char* inet_ntop(int32_t af, const void* s, char* d, uint32_t l) {
    (void)af;
    (void)s;
    (void)d;
    (void)l;
    return (const char*)0;
}
uint16_t htons(uint16_t v) {
    return (uint16_t)((v >> 8) | (v << 8));
}
uint32_t htonl(uint32_t v) {
    return ((v >> 24) & 0xFFu) | ((v >> 8) & 0xFF00u) | ((v << 8) & 0xFF0000u) | ((v << 24) & 0xFF000000u);
}
uint16_t ntohs(uint16_t v) {
    return htons(v);
}
uint32_t ntohl(uint32_t v) {
    return htonl(v);
}
void* WSACreateEvent(void) {
    return (void*)(uintptr_t)(g_next_ev++);
}
int32_t WSACloseEvent(void* e) {
    (void)e;
    return 1;
}
int32_t WSASetEvent(void* e) {
    (void)e;
    return 1;
}
int32_t WSAResetEvent(void* e) {
    (void)e;
    return 1;
}
uint32_t WSAWaitForMultipleEvents(uint32_t c, const void* const* h, int32_t a, uint32_t t, int32_t al) {
    (void)c;
    (void)h;
    (void)a;
    (void)t;
    (void)al;
    return 0x102u;
}
int32_t WSAAddressToStringA(const void* a, uint32_t al, void* p, char* s, uint32_t* l) {
    (void)a;
    (void)al;
    (void)p;
    (void)s;
    (void)l;
    return -1;
}
int32_t WSAAddressToStringW(const void* a, uint32_t al, void* p, uint16_t* s, uint32_t* l) {
    (void)a;
    (void)al;
    (void)p;
    (void)s;
    (void)l;
    return -1;
}
int32_t WSAStringToAddressA(const char* s, int32_t af, void* p, void* a, int32_t* l) {
    (void)s;
    (void)af;
    (void)p;
    (void)a;
    (void)l;
    return -1;
}
int32_t WSAStringToAddressW(const uint16_t* s, int32_t af, void* p, void* a, int32_t* l) {
    (void)s;
    (void)af;
    (void)p;
    (void)a;
    (void)l;
    return -1;
}

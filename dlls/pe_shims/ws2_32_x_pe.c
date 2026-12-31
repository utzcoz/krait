// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

extern void OutputDebugStringA(const char* msg);
extern void* CreateEventA(void* sa, int32_t manual, int32_t init, const char* name);
extern int32_t CloseHandle(void* h);
extern int32_t SetEvent(void* h);
extern int32_t ResetEvent(void* h);
extern uint32_t GetLastError(void);
extern void SetLastError(uint32_t err);
extern uint32_t WaitForMultipleObjects(uint32_t count, const void* const* handles, int32_t wait_all, uint32_t ms);

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:ws2_32_x] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

int32_t WSAStartup(uint16_t ver, uint8_t* data) {
    volatile uint8_t* p;
    size_t i;
    uint8_t req_major = (uint8_t)(ver & 0xFFu);
    uint8_t req_minor = (uint8_t)((ver >> 8) & 0xFFu);
    if (!data) {
        SetLastError(10014u); /* WSAEFAULT */
        return 10014;
    }
    if (req_major < 1u) {
        SetLastError(10092u); /* WSAVERNOTSUPPORTED */
        return 10092;
    }
    p = (volatile uint8_t*)data;
    for (i = 0u; i < 408u; ++i) { /* sizeof(WSADATA) on Win64 */
        p[i] = 0u;
    }
    if (req_major > 2u || (req_major == 2u && req_minor > 2u)) {
        req_major = 2u;
        req_minor = 2u;
    }
    data[0] = req_major;
    data[1] = req_minor;
    data[2] = 2u;
    data[3] = 2u;
    SetLastError(0u);
    return 0;
}
int32_t WSACleanup(void) {
    SetLastError(0u);
    return 0;
}
int32_t WSAGetLastError(void) {
    return (int32_t)GetLastError();
}
void WSASetLastError(int32_t e) {
    SetLastError((uint32_t)e);
}
int64_t socket(int32_t af, int32_t t, int32_t p) {
    (void)af;
    (void)t;
    (void)p;
    SetLastError(10047u); /* WSAEAFNOSUPPORT */
    return -1;
}
int32_t closesocket(int64_t s) {
    (void)s;
    SetLastError(0u);
    return 0;
}
int32_t ioctlsocket(int64_t s, int32_t c, uint32_t* a) {
    (void)s;
    (void)c;
    (void)a;
    SetLastError(10038u); /* WSAENOTSOCK */
    return -1;
}
int32_t bind(int64_t s, const void* a, int32_t l) {
    (void)s;
    (void)a;
    (void)l;
    SetLastError(10038u);
    return -1;
}
int32_t listen(int64_t s, int32_t b) {
    (void)s;
    (void)b;
    SetLastError(10038u);
    return -1;
}
int64_t accept(int64_t s, void* a, int32_t* l) {
    (void)s;
    (void)a;
    (void)l;
    SetLastError(10038u);
    return -1;
}
int32_t connect(int64_t s, const void* a, int32_t l) {
    (void)s;
    (void)a;
    (void)l;
    SetLastError(10038u);
    return -1;
}
int32_t send(int64_t s, const void* b, int32_t l, int32_t f) {
    (void)s;
    (void)b;
    (void)l;
    (void)f;
    SetLastError(10038u);
    return -1;
}
int32_t recv(int64_t s, void* b, int32_t l, int32_t f) {
    (void)s;
    (void)b;
    (void)l;
    (void)f;
    SetLastError(10038u);
    return -1;
}
int32_t sendto(int64_t s, const void* b, int32_t l, int32_t f, const void* a, int32_t al) {
    (void)s;
    (void)b;
    (void)l;
    (void)f;
    (void)a;
    (void)al;
    SetLastError(10038u);
    return -1;
}
int32_t recvfrom(int64_t s, void* b, int32_t l, int32_t f, void* a, int32_t* al) {
    (void)s;
    (void)b;
    (void)l;
    (void)f;
    (void)a;
    (void)al;
    SetLastError(10038u);
    return -1;
}
int32_t shutdown(int64_t s, int32_t h) {
    (void)s;
    (void)h;
    SetLastError(0u);
    return 0;
}
int32_t setsockopt(int64_t s, int32_t lv, int32_t o, const void* v, int32_t ol) {
    (void)s;
    (void)lv;
    (void)o;
    (void)v;
    (void)ol;
    SetLastError(0u);
    return 0;
}
int32_t getsockopt(int64_t s, int32_t lv, int32_t o, void* v, int32_t* ol) {
    (void)s;
    (void)lv;
    (void)o;
    (void)v;
    (void)ol;
    SetLastError(10038u);
    return -1;
}
int32_t getsockname(int64_t s, void* a, int32_t* l) {
    (void)s;
    (void)a;
    (void)l;
    SetLastError(10038u);
    return -1;
}
int32_t getpeername(int64_t s, void* a, int32_t* l) {
    (void)s;
    (void)a;
    (void)l;
    SetLastError(10038u);
    return -1;
}
int32_t select(int32_t n, void* r, void* w, void* e, void* t) {
    (void)n;
    (void)r;
    (void)w;
    (void)e;
    (void)t;
    SetLastError(0u);
    return 0;
}
int32_t WSAPoll(void* f, uint32_t n, int32_t t) {
    (void)f;
    (void)n;
    (void)t;
    SetLastError(0u);
    return 0;
}
int32_t getaddrinfo(const char* n, const char* s, const void* h, void** r) {
    (void)n;
    (void)s;
    (void)h;
    if (r) {
        *r = (void*)0;
    }
    SetLastError(11001u); /* WSAHOST_NOT_FOUND */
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
    SetLastError(11001u);
    return 11001;
}
int32_t gethostname(char* n, int32_t l) {
    if (!n || l <= 0) {
        SetLastError(10014u); /* WSAEFAULT */
        return -1;
    }
    if (l >= 6) {
        n[0] = 'k';
        n[1] = 'r';
        n[2] = 'a';
        n[3] = 'i';
        n[4] = 't';
        n[5] = '\0';
    } else {
        n[0] = '\0';
    }
    SetLastError(0u);
    return 0;
}
int32_t inet_pton(int32_t af, const char* s, void* d) {
    (void)af;
    (void)s;
    (void)d;
    return 0;
}
const char* inet_ntop(int32_t af, const void* s, char* d, size_t l) {
    (void)af;
    (void)s;
    (void)d;
    (void)l;
    SetLastError(10022u); /* WSAEINVAL */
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
    return CreateEventA((void*)0, 1, 0, (const char*)0);
}
int32_t WSACloseEvent(void* e) {
    return e ? CloseHandle(e) : 0;
}
int32_t WSASetEvent(void* e) {
    return e ? SetEvent(e) : 0;
}
int32_t WSAResetEvent(void* e) {
    return e ? ResetEvent(e) : 0;
}
uint32_t WSAWaitForMultipleEvents(uint32_t c, const void* const* h, int32_t a, uint32_t t, int32_t al) {
    (void)al;
    if (c == 0u || !h) {
        SetLastError(87u); /* ERROR_INVALID_PARAMETER */
        return 0xFFFFFFFFu;
    }
    return WaitForMultipleObjects(c, h, a, t);
}
int32_t WSAAddressToStringA(const void* a, uint32_t al, void* p, char* s, uint32_t* l) {
    (void)a;
    (void)al;
    (void)p;
    (void)s;
    (void)l;
    SetLastError(10045u); /* WSAEOPNOTSUPP */
    return -1;
}
int32_t WSAAddressToStringW(const void* a, uint32_t al, void* p, uint16_t* s, uint32_t* l) {
    (void)a;
    (void)al;
    (void)p;
    (void)s;
    (void)l;
    SetLastError(10045u);
    return -1;
}
int32_t WSAStringToAddressA(const char* s, int32_t af, void* p, void* a, int32_t* l) {
    (void)s;
    (void)af;
    (void)p;
    (void)a;
    (void)l;
    SetLastError(10045u);
    return -1;
}
int32_t WSAStringToAddressW(const uint16_t* s, int32_t af, void* p, void* a, int32_t* l) {
    (void)s;
    (void)af;
    (void)p;
    (void)a;
    (void)l;
    SetLastError(10045u);
    return -1;
}

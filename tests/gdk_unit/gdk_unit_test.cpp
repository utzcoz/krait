// SPDX-License-Identifier: GPL-3.0-only
#include "krait_test_assert.hpp"
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <string>
#include <thread>
#include <vector>

#include "krait/gameinput.hpp"
#include "krait/xcurl.hpp"
#include "krait/xgameruntime.hpp"

namespace fs = std::filesystem;

namespace {

KRAIT_MS_ABI void OnTaskRan(void* ctx, uint32_t canceled) {
    if (!canceled && ctx) {
        static_cast<std::atomic<int>*>(ctx)->fetch_add(1);
    }
}

KRAIT_MS_ABI uint64_t OnHttpWrite(const char* ptr, uint64_t size, uint64_t nmemb, void* userdata) {
    auto* body = static_cast<std::string*>(userdata);
    const size_t total = static_cast<size_t>(size * nmemb);
    body->append(ptr, total);
    return total;
}

struct DeviceCbState {
    uint32_t last_id = 0;
    int connects = 0;
    int disconnects = 0;
};

KRAIT_MS_ABI void OnDeviceEvent(uint64_t token, void* ctx, uint32_t device_id, uint32_t connected) {
    (void)token;
    auto* st = static_cast<DeviceCbState*>(ctx);
    st->last_id = device_id;
    if (connected) {
        st->connects += 1;
    } else {
        st->disconnects += 1;
    }
}

void TestGameRuntime() {
    const fs::path tmp = fs::temp_directory_path() / "krait_gdk_unit_tmp";
    fs::remove_all(tmp);
    fs::create_directories(tmp / "save");
    fs::create_directories(tmp / "profile");
    fs::create_directories(tmp / "game" / "DLC" / "pack1");

    ::setenv("KRAIT_OFFLINE", "1", 1);
    ::setenv("KRAIT_SAVE_DIR", (tmp / "save").c_str(), 1);
    ::setenv("KRAIT_PROFILE_DIR", (tmp / "profile").c_str(), 1);
    ::setenv("KRAIT_GAME_DIR", (tmp / "game").c_str(), 1);

    KRAIT_CHECK(XGameRuntimeInitialize() == KRAIT_STATUS_SUCCESS);

    // XTaskQueue threadpool and manual dispatch
    KraitTaskQueueHandle queue = nullptr;
    KRAIT_CHECK(XTaskQueueCreate(KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL, KRAIT_TASK_QUEUE_DISPATCH_MANUAL, &queue) ==
                KRAIT_STATUS_SUCCESS);
    std::atomic<int> work_count{0};
    std::atomic<int> comp_count{0};
    KRAIT_CHECK(XTaskQueueSubmitCallback(queue, KRAIT_TASK_QUEUE_PORT_WORK, &work_count, &OnTaskRan) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XTaskQueueSubmitCallback(queue, KRAIT_TASK_QUEUE_PORT_COMPLETION, &comp_count, &OnTaskRan) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XTaskQueueDispatch(queue, KRAIT_TASK_QUEUE_PORT_COMPLETION, 500) == 1);
    XTaskQueueCloseHandle(queue);
    KRAIT_CHECK(work_count.load() == 1);
    KRAIT_CHECK(comp_count.load() == 1);

    // XUser offline profile
    KraitAsyncBlock user_async{};
    KRAIT_CHECK(XUserAddAsync(0, &user_async) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XAsyncGetStatus(&user_async, 1) == KRAIT_STATUS_SUCCESS);
    KraitUserHandle user = nullptr;
    KRAIT_CHECK(XUserAddResult(&user_async, &user) == KRAIT_STATUS_SUCCESS);
    uint64_t xuid = 0;
    KRAIT_CHECK(XUserGetId(user, &xuid) == KRAIT_STATUS_SUCCESS && xuid != 0);
    char gamertag[64]{};
    uint64_t used = 0;
    KRAIT_CHECK(XUserGetGamertag(user, gamertag, sizeof(gamertag), &used) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(std::string(gamertag) == "KraitPlayer");
    uint32_t state = 99;
    KRAIT_CHECK(XUserGetState(user, &state) == KRAIT_STATUS_SUCCESS && state == KRAIT_USER_STATE_SIGNED_IN);
    char locale[32]{};
    KRAIT_CHECK(XUserGetLocale(user, locale, sizeof(locale), &used) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(std::string(locale) == "en-US");
    KraitAsyncBlock tok_async{};
    KRAIT_CHECK(XUserGetTokenAndSignatureAsync(user, "GET", "https://example.org", &tok_async) == KRAIT_STATUS_SUCCESS);
    char tok_buf[128]{};
    KRAIT_CHECK(XUserGetTokenAndSignatureResult(&tok_async, tok_buf, sizeof(tok_buf), &used) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(std::string(tok_buf).find("offline") != std::string::npos);
    KRAIT_CHECK(fs::is_regular_file(tmp / "profile" / "profile.json"));

    // XGameSave atomic write, read, delete, and quota
    KraitGameSaveProviderHandle provider = nullptr;
    KRAIT_CHECK(XGameSaveInitializeProvider(user, "00000000-0000-0000-0000-000000000001", 0, &provider) ==
                KRAIT_STATUS_SUCCESS);
    KraitGameSaveContainerHandle container = nullptr;
    KRAIT_CHECK(XGameSaveCreateContainer(provider, "slot0", &container) == KRAIT_STATUS_SUCCESS);
    KraitGameSaveUpdateHandle update = nullptr;
    KRAIT_CHECK(XGameSaveCreateUpdate(container, "Slot 0", &update) == KRAIT_STATUS_SUCCESS);
    const std::string payload = "KRAIT_SAVE_PAYLOAD_V1";
    KRAIT_CHECK(XGameSaveSubmitBlobWrite(update, "state.bin", reinterpret_cast<const uint8_t*>(payload.data()),
                                         payload.size()) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XGameSaveSubmitUpdate(update) == KRAIT_STATUS_SUCCESS);
    XGameSaveCloseUpdate(update);

    uint8_t read_buf[64]{};
    uint64_t bytes_read = 0;
    KRAIT_CHECK(XGameSaveReadBlobData(container, "state.bin", read_buf, sizeof(read_buf), &bytes_read) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(bytes_read == payload.size());
    KRAIT_CHECK(std::memcmp(read_buf, payload.data(), payload.size()) == 0);

    int64_t remaining = 0;
    KRAIT_CHECK(XGameSaveGetRemainingQuota(provider, &remaining) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(remaining > 0);
    KraitGameSaveContainerInfo cinfo[4]{};
    uint32_t ccount = 0;
    KRAIT_CHECK(XGameSaveEnumerateContainerInfo(provider, nullptr, cinfo, 4, &ccount) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(ccount == 1 && std::string(cinfo[0].name) == "slot0" && cinfo[0].blob_count == 1);
    KraitGameSaveBlobInfo binfo[4]{};
    uint32_t bcount = 0;
    KRAIT_CHECK(XGameSaveEnumerateBlobInfo(container, "state", binfo, 4, &bcount) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(bcount == 1 && std::string(binfo[0].name) == "state.bin" && binfo[0].size == payload.size());

    KraitGameSaveUpdateHandle del_update = nullptr;
    KRAIT_CHECK(XGameSaveCreateUpdate(container, "Delete", &del_update) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XGameSaveSubmitBlobDelete(del_update, "state.bin") == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XGameSaveSubmitUpdate(del_update) == KRAIT_STATUS_SUCCESS);
    XGameSaveCloseUpdate(del_update);
    KRAIT_CHECK(XGameSaveReadBlobData(container, "state.bin", read_buf, sizeof(read_buf), &bytes_read) ==
                KRAIT_STATUS_NOT_FOUND);

    XGameSaveCloseContainer(container);
    XGameSaveCloseProvider(provider);

    // XStore license & local DLC count
    KraitStoreContextHandle store = nullptr;
    KRAIT_CHECK(XStoreCreateContext(user, &store) == KRAIT_STATUS_SUCCESS);
    KraitAsyncBlock lic_async{};
    KRAIT_CHECK(XStoreQueryGameLicenseAsync(store, &lic_async) == KRAIT_STATUS_SUCCESS);
    KraitStoreLicense lic{};
    KRAIT_CHECK(XStoreQueryGameLicenseResult(&lic_async, &lic) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(lic.is_active == 1 && lic.is_trial == 0 && lic.dlc_count == 1);
    KraitAsyncBlock prod_async{};
    KRAIT_CHECK(XStoreEnumerateProductsAsync(store, &prod_async) == KRAIT_STATUS_SUCCESS);
    KraitStoreProductInfo prods[4]{};
    uint32_t prod_count = 0;
    KRAIT_CHECK(XStoreEnumerateProductsResult(&prod_async, prods, 4, &prod_count) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(prod_count == 2 && prods[0].is_base_game == 1 && std::string(prods[1].store_id) == "pack1");
    XStoreCloseContext(store);

    // XNetworking offline hint
    KraitConnectivityHint hint{};
    KRAIT_CHECK(XNetworkingGetConnectivityHint(&hint) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(hint.network_initialized == KRAIT_NETWORK_INIT_INITIALIZED);
    KRAIT_CHECK(hint.is_offline_mode == 1);

    XUserCloseHandle(user);
    XGameRuntimeUninitialize();

    // Regression: self-close XTaskQueueCloseHandle from inside its own threadpool callback.
    {
        struct SelfCloseCtx {
            KraitTaskQueueHandle q = nullptr;
            std::atomic<int> ran{0};
        };
        auto self_close_cb = [](void* ctx, uint32_t canceled) KRAIT_MS_ABI {
            auto* sc = static_cast<SelfCloseCtx*>(ctx);
            if (!canceled) {
                XTaskQueueCloseHandle(sc->q);
                sc->ran.store(1, std::memory_order_release);
            }
        };
        SelfCloseCtx sc{};
        KRAIT_CHECK(XTaskQueueCreate(KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL, KRAIT_TASK_QUEUE_DISPATCH_MANUAL, &sc.q) ==
                    KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(XTaskQueueSubmitCallback(sc.q, KRAIT_TASK_QUEUE_PORT_WORK, &sc, +self_close_cb) ==
                    KRAIT_STATUS_SUCCESS);
        for (int i = 0; i < 200 && sc.ran.load(std::memory_order_acquire) == 0; ++i) {
            std::this_thread::sleep_for(std::chrono::milliseconds(5));
        }
        KRAIT_CHECK(sc.ran.load(std::memory_order_acquire) == 1);
    }

    // Regression: XGameSaveInitializeProvider before XGameRuntimeInitialize uses env/temp root (not CWD).
    {
        KraitGameSaveProviderHandle pre_prov = nullptr;
        KRAIT_CHECK(XGameSaveInitializeProvider(nullptr, "00000000-0000-0000-0000-000000000002", 0, &pre_prov) ==
                    KRAIT_STATUS_SUCCESS);
        KraitGameSaveContainerHandle pre_cont = nullptr;
        KRAIT_CHECK(XGameSaveCreateContainer(pre_prov, ".", &pre_cont) == KRAIT_STATUS_INVALID_PARAMETER);
        KRAIT_CHECK(XGameSaveCreateContainer(pre_prov, "..", &pre_cont) == KRAIT_STATUS_INVALID_PARAMETER);
        KRAIT_CHECK(XGameSaveCreateContainer(pre_prov, "safe_slot", &pre_cont) == KRAIT_STATUS_SUCCESS);
        KraitGameSaveUpdateHandle pre_upd = nullptr;
        KRAIT_CHECK(XGameSaveCreateUpdate(pre_cont, "Safe", &pre_upd) == KRAIT_STATUS_SUCCESS);
        const uint8_t b = 1;
        KRAIT_CHECK(XGameSaveSubmitBlobWrite(pre_upd, ".", &b, 1) == KRAIT_STATUS_INVALID_PARAMETER);
        KRAIT_CHECK(XGameSaveSubmitBlobDelete(pre_upd, ".") == KRAIT_STATUS_INVALID_PARAMETER);
        uint64_t rbytes = 0;
        uint8_t rb = 0;
        KRAIT_CHECK(XGameSaveReadBlobData(pre_cont, ".", &rb, 1, &rbytes) == KRAIT_STATUS_INVALID_PARAMETER);
        XGameSaveCloseUpdate(pre_upd);
        XGameSaveCloseContainer(pre_cont);
        XGameSaveCloseProvider(pre_prov);
    }

    // Regression: two-step size-query + fetch and blocking XAsyncGetStatus(wait = 1).
    {
        KRAIT_CHECK(XGameRuntimeInitialize() == KRAIT_STATUS_SUCCESS);
        KraitAsyncBlock wait_async{};
        std::thread completer([&wait_async]() {
            std::this_thread::sleep_for(std::chrono::milliseconds(15));
            KRAIT_CHECK(XUserAddAsync(0, &wait_async) == KRAIT_STATUS_SUCCESS);
        });
        KRAIT_CHECK(XAsyncGetStatus(&wait_async, 1) == KRAIT_STATUS_SUCCESS);
        completer.join();
        KraitUserHandle u2 = nullptr;
        KRAIT_CHECK(XUserAddResult(&wait_async, &u2) == KRAIT_STATUS_SUCCESS);

        KraitAsyncBlock tok2{};
        KRAIT_CHECK(XUserGetTokenAndSignatureAsync(u2, "GET", "https://example.org", &tok2) == KRAIT_STATUS_SUCCESS);
        uint64_t req_len = 0;
        KRAIT_CHECK(XUserGetTokenAndSignatureResult(&tok2, nullptr, 0, &req_len) == KRAIT_STATUS_NO_MEMORY);
        KRAIT_CHECK(req_len > 1);
        std::string tok_str(req_len, '\0');
        uint64_t got_len = 0;
        KRAIT_CHECK(XUserGetTokenAndSignatureResult(&tok2, tok_str.data(), req_len, &got_len) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(got_len == req_len);

        KraitStoreContextHandle s2 = nullptr;
        KRAIT_CHECK(XStoreCreateContext(u2, &s2) == KRAIT_STATUS_SUCCESS);
        KraitAsyncBlock p2{};
        KRAIT_CHECK(XStoreEnumerateProductsAsync(s2, &p2) == KRAIT_STATUS_SUCCESS);
        uint32_t cnt = 0;
        KRAIT_CHECK(XStoreEnumerateProductsResult(&p2, nullptr, 0, &cnt) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(cnt == 2);
        std::vector<KraitStoreProductInfo> items(cnt);
        KRAIT_CHECK(XStoreEnumerateProductsResult(&p2, items.data(), cnt, &cnt) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(cnt == 2 && items[0].is_base_game == 1);
        XStoreCloseContext(s2);
        XUserCloseHandle(u2);
        XGameRuntimeUninitialize();
    }

    fs::remove_all(tmp);
}

void TestXCurlLoopbackAndTls() {
    KRAIT_CHECK(KraitCurlGlobalInit(0) == 0);
    KRAIT_CHECK(KraitCurlProbeTlsContext() == 1);

    int srv = ::socket(AF_INET, SOCK_STREAM, 0);
    KRAIT_CHECK(srv >= 0);
    sockaddr_in addr{};
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = 0;
    KRAIT_CHECK(::bind(srv, reinterpret_cast<struct sockaddr*>(&addr), sizeof(addr)) == 0);
    socklen_t addr_len = sizeof(addr);
    KRAIT_CHECK(::getsockname(srv, reinterpret_cast<struct sockaddr*>(&addr), &addr_len) == 0);
    KRAIT_CHECK(::listen(srv, 1) == 0);
    const uint16_t port = ntohs(addr.sin_port);

    std::thread server([srv]() {
        const int client = ::accept(srv, nullptr, nullptr);
        if (client >= 0) {
            char req[1024];
            const ssize_t ignored = ::recv(client, req, sizeof(req), 0);
            (void)ignored;
            const std::string resp = "HTTP/1.1 200 OK\r\n"
                                     "Content-Length: 8\r\n"
                                     "Connection: close\r\n\r\n"
                                     "krait-ok";
            const ssize_t sent = ::send(client, resp.data(), resp.size(), 0);
            (void)sent;
            ::close(client);
        }
        ::close(srv);
    });

    KraitCurlHandle h = KraitCurlEasyInit();
    KRAIT_CHECK(h != nullptr);
    const std::string url = "http://127.0.0.1:" + std::to_string(port) + "/ping";
    std::string body;
    KRAIT_CHECK(KraitCurlEasySetOptPtr(h, KRAIT_CURLOPT_URL, const_cast<char*>(url.c_str())) == 0);
    KRAIT_CHECK(KraitCurlEasySetOptPtr(h, KRAIT_CURLOPT_WRITEFUNCTION, reinterpret_cast<void*>(&OnHttpWrite)) == 0);
    KRAIT_CHECK(KraitCurlEasySetOptPtr(h, KRAIT_CURLOPT_WRITEDATA, &body) == 0);
    KRAIT_CHECK(KraitCurlEasySetOptLong(h, KRAIT_CURLOPT_TIMEOUT_MS, 5000) == 0);
    KRAIT_CHECK(KraitCurlEasyPerform(h) == 0);
    int64_t code = 0;
    KRAIT_CHECK(KraitCurlEasyGetInfoLong(h, KRAIT_CURLINFO_RESPONSE_CODE, &code) == 0);
    KRAIT_CHECK(code == 200);
    KRAIT_CHECK(body == "krait-ok");

    KraitCurlEasyCleanup(h);
    server.join();

    // Test HTTP POST with custom header, 302 redirect, and chunked transfer decoding.
    int srv2 = ::socket(AF_INET, SOCK_STREAM, 0);
    KRAIT_CHECK(srv2 >= 0);
    sockaddr_in addr2{};
    addr2.sin_family = AF_INET;
    addr2.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr2.sin_port = 0;
    KRAIT_CHECK(::bind(srv2, reinterpret_cast<struct sockaddr*>(&addr2), sizeof(addr2)) == 0);
    socklen_t len2 = sizeof(addr2);
    KRAIT_CHECK(::getsockname(srv2, reinterpret_cast<struct sockaddr*>(&addr2), &len2) == 0);
    KRAIT_CHECK(::listen(srv2, 2) == 0);
    const uint16_t port2 = ntohs(addr2.sin_port);
    std::string captured_req;
    std::thread server2([srv2, &captured_req]() {
        for (int i = 0; i < 2; ++i) {
            const int client = ::accept(srv2, nullptr, nullptr);
            if (client >= 0) {
                char req[2048]{};
                const ssize_t n = ::recv(client, req, sizeof(req) - 1, 0);
                if (i == 0 && n > 0) {
                    captured_req.assign(req, static_cast<size_t>(n));
                    const std::string redir =
                        "HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    const ssize_t sent = ::send(client, redir.data(), redir.size(), 0);
                    (void)sent;
                } else {
                    const std::string chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n"
                                                "Connection: close\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
                    const ssize_t sent = ::send(client, chunked.data(), chunked.size(), 0);
                    (void)sent;
                }
                ::close(client);
            }
        }
        ::close(srv2);
    });
    KraitCurlHandle h2 = KraitCurlEasyInit();
    KraitCurlSlistHandle hdrs = KraitCurlSlistAppend(nullptr, "X-Krait-Test: yes");
    const std::string url2 = "http://127.0.0.1:" + std::to_string(port2) + "/start";
    std::string body2;
    KRAIT_CHECK(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_URL, const_cast<char*>(url2.c_str())) == 0);
    KRAIT_CHECK(KraitCurlEasySetOptLong(h2, KRAIT_CURLOPT_POST, 1) == 0);
    KRAIT_CHECK(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_POSTFIELDS, const_cast<char*>("a=1")) == 0);
    KRAIT_CHECK(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_HTTPHEADER, hdrs) == 0);
    KRAIT_CHECK(KraitCurlEasySetOptLong(h2, KRAIT_CURLOPT_FOLLOWLOCATION, 1) == 0);
    KRAIT_CHECK(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_WRITEFUNCTION, reinterpret_cast<void*>(&OnHttpWrite)) == 0);
    KRAIT_CHECK(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_WRITEDATA, &body2) == 0);
    KRAIT_CHECK(KraitCurlEasyPerform(h2) == 0);
    KRAIT_CHECK(KraitCurlEasyGetInfoLong(h2, KRAIT_CURLINFO_RESPONSE_CODE, &code) == 0 && code == 200);
    KRAIT_CHECK(body2 == "hello world");
    KRAIT_CHECK(captured_req.find("POST /start") != std::string::npos);
    KRAIT_CHECK(captured_req.find("X-Krait-Test: yes") != std::string::npos);
    KRAIT_CHECK(captured_req.find("a=1") != std::string::npos);
    KraitCurlSlistFreeAll(hdrs);
    KraitCurlEasyCleanup(h2);
    server2.join();

    // Regression: CRLF header rejection, chunked length overflow safety, redirect limit (47), and header stripping.
    {
        KraitCurlHandle h_crlf = KraitCurlEasyInit();
        KraitCurlSlistHandle bad_hdr = KraitCurlSlistAppend(nullptr, "X-Bad: 1\r\nEvil: 2");
        KRAIT_CHECK(KraitCurlEasySetOptPtr(h_crlf, KRAIT_CURLOPT_URL, const_cast<char*>("http://127.0.0.1/x")) == 0);
        KRAIT_CHECK(KraitCurlEasySetOptPtr(h_crlf, KRAIT_CURLOPT_HTTPHEADER, bad_hdr) == 0);
        KRAIT_CHECK(KraitCurlEasyPerform(h_crlf) == 3);
        KraitCurlSlistFreeAll(bad_hdr);
        KraitCurlEasyCleanup(h_crlf);

        // Overflowing chunk header must not crash or over-read.
        int srv3 = ::socket(AF_INET, SOCK_STREAM, 0);
        KRAIT_CHECK(srv3 >= 0);
        sockaddr_in a3{};
        a3.sin_family = AF_INET;
        a3.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        a3.sin_port = 0;
        KRAIT_CHECK(::bind(srv3, reinterpret_cast<struct sockaddr*>(&a3), sizeof(a3)) == 0);
        socklen_t l3 = sizeof(a3);
        KRAIT_CHECK(::getsockname(srv3, reinterpret_cast<struct sockaddr*>(&a3), &l3) == 0);
        KRAIT_CHECK(::listen(srv3, 1) == 0);
        const uint16_t p3 = ntohs(a3.sin_port);
        std::thread server3([srv3]() {
            const int c = ::accept(srv3, nullptr, nullptr);
            if (c >= 0) {
                char buf[512];
                (void)::recv(c, buf, sizeof(buf), 0);
                const std::string resp = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
                                         "FFFFFFFFFFFFFFF0\r\nabc\r\n0\r\n\r\n";
                (void)::send(c, resp.data(), resp.size(), 0);
                ::close(c);
            }
            ::close(srv3);
        });
        KraitCurlHandle h3 = KraitCurlEasyInit();
        std::string b3;
        const std::string u3 = "http://127.0.0.1:" + std::to_string(p3) + "/ov";
        KRAIT_CHECK(KraitCurlEasySetOptPtr(h3, KRAIT_CURLOPT_URL, const_cast<char*>(u3.c_str())) == 0);
        KRAIT_CHECK(KraitCurlEasySetOptPtr(h3, KRAIT_CURLOPT_WRITEFUNCTION, reinterpret_cast<void*>(&OnHttpWrite)) ==
                    0);
        KRAIT_CHECK(KraitCurlEasySetOptPtr(h3, KRAIT_CURLOPT_WRITEDATA, &b3) == 0);
        KRAIT_CHECK(KraitCurlEasyPerform(h3) == 0);
        KRAIT_CHECK(b3.empty());
        KraitCurlEasyCleanup(h3);
        server3.join();

        // Infinite 302 loop returns CURLE_TOO_MANY_REDIRECTS (47).
        int srv4 = ::socket(AF_INET, SOCK_STREAM, 0);
        KRAIT_CHECK(srv4 >= 0);
        sockaddr_in a4{};
        a4.sin_family = AF_INET;
        a4.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        a4.sin_port = 0;
        KRAIT_CHECK(::bind(srv4, reinterpret_cast<struct sockaddr*>(&a4), sizeof(a4)) == 0);
        socklen_t l4 = sizeof(a4);
        KRAIT_CHECK(::getsockname(srv4, reinterpret_cast<struct sockaddr*>(&a4), &l4) == 0);
        KRAIT_CHECK(::listen(srv4, 8) == 0);
        const uint16_t p4 = ntohs(a4.sin_port);
        std::thread server4([srv4]() {
            for (int i = 0; i < 6; ++i) {
                const int c = ::accept(srv4, nullptr, nullptr);
                if (c >= 0) {
                    char buf[512];
                    (void)::recv(c, buf, sizeof(buf), 0);
                    const std::string r =
                        "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    (void)::send(c, r.data(), r.size(), 0);
                    ::close(c);
                }
            }
            ::close(srv4);
        });
        KraitCurlHandle h4 = KraitCurlEasyInit();
        const std::string u4 = "http://127.0.0.1:" + std::to_string(p4) + "/loop";
        KRAIT_CHECK(KraitCurlEasySetOptPtr(h4, KRAIT_CURLOPT_URL, const_cast<char*>(u4.c_str())) == 0);
        KRAIT_CHECK(KraitCurlEasySetOptLong(h4, KRAIT_CURLOPT_FOLLOWLOCATION, 1) == 0);
        KRAIT_CHECK(KraitCurlEasyPerform(h4) == 47);
        KraitCurlEasyCleanup(h4);
        server4.join();

        // Cross-origin redirect strips Authorization and Cookie headers.
        int srv5_a = ::socket(AF_INET, SOCK_STREAM, 0);
        int srv5_b = ::socket(AF_INET, SOCK_STREAM, 0);
        KRAIT_CHECK(srv5_a >= 0 && srv5_b >= 0);
        sockaddr_in a5a{}, a5b{};
        a5a.sin_family = a5b.sin_family = AF_INET;
        a5a.sin_addr.s_addr = a5b.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        KRAIT_CHECK(::bind(srv5_a, reinterpret_cast<struct sockaddr*>(&a5a), sizeof(a5a)) == 0);
        KRAIT_CHECK(::bind(srv5_b, reinterpret_cast<struct sockaddr*>(&a5b), sizeof(a5b)) == 0);
        socklen_t l5a = sizeof(a5a), l5b = sizeof(a5b);
        KRAIT_CHECK(::getsockname(srv5_a, reinterpret_cast<struct sockaddr*>(&a5a), &l5a) == 0);
        KRAIT_CHECK(::getsockname(srv5_b, reinterpret_cast<struct sockaddr*>(&a5b), &l5b) == 0);
        KRAIT_CHECK(::listen(srv5_a, 1) == 0 && ::listen(srv5_b, 1) == 0);
        const uint16_t p5a = ntohs(a5a.sin_port);
        const uint16_t p5b = ntohs(a5b.sin_port);
        std::string b_req;
        std::thread server5([srv5_a, srv5_b, p5b, &b_req]() {
            const int ca = ::accept(srv5_a, nullptr, nullptr);
            if (ca >= 0) {
                char buf[1024];
                (void)::recv(ca, buf, sizeof(buf), 0);
                const std::string r = "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:" + std::to_string(p5b) +
                                      "/target\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                (void)::send(ca, r.data(), r.size(), 0);
                ::close(ca);
            }
            const int cb = ::accept(srv5_b, nullptr, nullptr);
            if (cb >= 0) {
                char buf[1024]{};
                const ssize_t n = ::recv(cb, buf, sizeof(buf) - 1, 0);
                if (n > 0) {
                    b_req.assign(buf, static_cast<size_t>(n));
                }
                const std::string r = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
                (void)::send(cb, r.data(), r.size(), 0);
                ::close(cb);
            }
            ::close(srv5_a);
            ::close(srv5_b);
        });
        KraitCurlHandle h5 = KraitCurlEasyInit();
        KraitCurlSlistHandle sh5 = KraitCurlSlistAppend(nullptr, "Authorization: Bearer secret");
        sh5 = KraitCurlSlistAppend(sh5, "Cookie: sid=123");
        const std::string u5 = "http://127.0.0.1:" + std::to_string(p5a) + "/redir";
        KRAIT_CHECK(KraitCurlEasySetOptPtr(h5, KRAIT_CURLOPT_URL, const_cast<char*>(u5.c_str())) == 0);
        KRAIT_CHECK(KraitCurlEasySetOptPtr(h5, KRAIT_CURLOPT_HTTPHEADER, sh5) == 0);
        KRAIT_CHECK(KraitCurlEasySetOptLong(h5, KRAIT_CURLOPT_FOLLOWLOCATION, 1) == 0);
        KRAIT_CHECK(KraitCurlEasyPerform(h5) == 0);
        KRAIT_CHECK(b_req.find("Authorization:") == std::string::npos);
        KRAIT_CHECK(b_req.find("Cookie:") == std::string::npos);
        KraitCurlSlistFreeAll(sh5);
        KraitCurlEasyCleanup(h5);
        server5.join();
    }

    KraitCurlGlobalCleanup();
}

void TestGameInput() {
    KraitGameInputHandle gi = nullptr;
    KRAIT_CHECK(GameInputCreate(&gi) == KRAIT_STATUS_SUCCESS);

    DeviceCbState cb_state{};
    uint64_t token = 0;
    KRAIT_CHECK(GameInputRegisterDeviceCallback(gi, &cb_state, &OnDeviceEvent, &token) == KRAIT_STATUS_SUCCESS);

    const uint32_t dev_id = krait::VirtualGamepad::Attach();
    KRAIT_CHECK(cb_state.connects == 1 && cb_state.last_id == dev_id);

    krait::VirtualGamepad::SetDeadzone(0.10f);
    KraitGamepadState inject{};
    inject.buttons = KRAIT_BTN_A | KRAIT_BTN_SHARE;
    inject.left_trigger = 0.25f;
    inject.right_trigger = 0.90f;
    inject.left_thumbstick_x = 0.04f;
    inject.left_thumbstick_y = 0.03f;
    inject.right_thumbstick_x = 1.0f;
    inject.right_thumbstick_y = 0.0f;
    krait::VirtualGamepad::InjectState(dev_id, inject);

    KraitGamepadState reading{};
    KRAIT_CHECK(GameInputGetCurrentGamepadReading(gi, dev_id, &reading) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK((reading.buttons & KRAIT_BTN_A) != 0);
    KRAIT_CHECK((reading.buttons & KRAIT_BTN_SHARE) != 0);
    KRAIT_CHECK(std::fabs(reading.left_thumbstick_x) < 1e-5f);
    KRAIT_CHECK(std::fabs(reading.left_thumbstick_y) < 1e-5f);
    KRAIT_CHECK(std::fabs(reading.right_thumbstick_x - 1.0f) < 1e-4f);
    KRAIT_CHECK(std::fabs(reading.right_trigger - 0.90f) < 1e-4f);

    KraitRumbleParams rumble{0.5f, 0.8f, 0.3f, 0.95f};
    KRAIT_CHECK(GameInputSetRumbleState(gi, dev_id, &rumble) == KRAIT_STATUS_SUCCESS);
    const KraitRumbleParams observed = krait::VirtualGamepad::LastRumble(dev_id);
    KRAIT_CHECK(std::fabs(observed.left_trigger - 0.3f) < 1e-5f);
    KRAIT_CHECK(std::fabs(observed.right_trigger - 0.95f) < 1e-5f);

    KraitGameInputDeviceInfo info{};
    KRAIT_CHECK(GameInputGetDeviceInfo(gi, dev_id, &info) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(info.device_id == dev_id && info.connected == 1u);
    KRAIT_CHECK((info.supported_kinds & KRAIT_GAMEINPUT_KIND_GAMEPAD) != 0u);
    KRAIT_CHECK(info.vendor_id == 0x045Eu);

    struct ReadingCbState {
        uint32_t count = 0;
        uint32_t last_kind = 0;
    };
    auto on_reading = [](uint64_t, void* ctx, uint32_t, uint32_t kind, uint64_t) KRAIT_MS_ABI {
        auto* st = static_cast<ReadingCbState*>(ctx);
        st->count += 1u;
        st->last_kind = kind;
    };
    ReadingCbState rcb{};
    uint64_t rtok = 0;
    KraitGameInputDispatcherHandle disp = nullptr;
    KRAIT_CHECK(GameInputCreateDispatcher(gi, &disp) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(GameInputRegisterReadingCallback(gi, dev_id, KRAIT_GAMEINPUT_KIND_KEYBOARD | KRAIT_GAMEINPUT_KIND_MOUSE,
                                                 &rcb, +on_reading, &rtok) == KRAIT_STATUS_SUCCESS);

    KraitKeyboardState kb{};
    kb.keys[0x41] = 1u;
    krait::VirtualGamepad::InjectKeyboardState(dev_id, kb);
    KraitKeyboardState kb_out{};
    KRAIT_CHECK(GameInputGetCurrentKeyboardReading(gi, dev_id, &kb_out) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(kb_out.keys[0x41] == 1u);

    KraitMouseState ms{};
    ms.buttons = 1u;
    ms.position_x = 120;
    ms.position_y = -45;
    ms.wheel_y = 3;
    krait::VirtualGamepad::InjectMouseState(dev_id, ms);
    KraitMouseState ms_out{};
    KRAIT_CHECK(GameInputGetCurrentMouseReading(gi, dev_id, &ms_out) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(ms_out.buttons == 1u && ms_out.position_x == 120 && ms_out.wheel_y == 3);

    /* Queued until dispatched manually. */
    KRAIT_CHECK(rcb.count == 0u);
    uint32_t dispatched = 0;
    KRAIT_CHECK(GameInputDispatchEvents(disp, UINT64_MAX, &dispatched) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(dispatched == 2u && rcb.count == 2u && rcb.last_kind == KRAIT_GAMEINPUT_KIND_MOUSE);

    /* Unregistering purges already-queued events so freed context is never invoked. */
    krait::VirtualGamepad::InjectKeyboardState(dev_id, kb);
    GameInputUnregisterReadingCallback(gi, rtok);
    uint32_t after_unreg = 99u;
    KRAIT_CHECK(GameInputDispatchEvents(disp, 0, &after_unreg) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(after_unreg == 0u && rcb.count == 2u);
    GameInputReleaseDispatcher(disp);

    /* NaN deadzone/trigger/stick/rumble inputs sanitize to finite values. */
    krait::VirtualGamepad::SetDeadzone(NAN);
    KraitGamepadState nan_in{};
    nan_in.left_trigger = NAN;
    nan_in.right_trigger = INFINITY;
    nan_in.left_thumbstick_x = NAN;
    nan_in.left_thumbstick_y = INFINITY;
    krait::VirtualGamepad::InjectState(dev_id, nan_in);
    KraitGamepadState nan_out{};
    KRAIT_CHECK(GameInputGetCurrentGamepadReading(gi, dev_id, &nan_out) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(nan_out.left_trigger == 0.0f && nan_out.right_trigger == 0.0f);
    KRAIT_CHECK(nan_out.left_thumbstick_x == 0.0f && nan_out.left_thumbstick_y == 0.0f);
    KraitRumbleParams nan_rumble{NAN, INFINITY, NAN, INFINITY};
    KRAIT_CHECK(GameInputSetRumbleState(gi, dev_id, &nan_rumble) == KRAIT_STATUS_SUCCESS);
    const KraitRumbleParams obs_nan = krait::VirtualGamepad::LastRumble(dev_id);
    KRAIT_CHECK(obs_nan.low_frequency == 0.0f && obs_nan.high_frequency == 0.0f && obs_nan.left_trigger == 0.0f &&
                obs_nan.right_trigger == 0.0f);

    char backend_name[32]{};
    KRAIT_CHECK(GameInputProbeBackendName(backend_name, sizeof(backend_name)) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(std::string(backend_name) == "evdev" || std::string(backend_name) == "sdl3");

    krait::VirtualGamepad::Detach(dev_id);
    KRAIT_CHECK(cb_state.disconnects == 1);
    GameInputUnregisterDeviceCallback(gi, token);

    (void)GameInputEnumerateEvdevDevices();
    GameInputRelease(gi);
}

} // namespace

int main() {
    TestGameRuntime();
    TestXCurlLoopbackAndTls();
    TestGameInput();
    std::puts("gdk_unit_test passed");
    return 0;
}

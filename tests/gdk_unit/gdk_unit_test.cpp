// SPDX-License-Identifier: GPL-3.0-only
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

#include <atomic>
#include <cassert>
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

    assert(XGameRuntimeInitialize() == KRAIT_STATUS_SUCCESS);

    // XTaskQueue threadpool and manual dispatch
    KraitTaskQueueHandle queue = nullptr;
    assert(XTaskQueueCreate(KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL, KRAIT_TASK_QUEUE_DISPATCH_MANUAL, &queue) ==
           KRAIT_STATUS_SUCCESS);
    std::atomic<int> work_count{0};
    std::atomic<int> comp_count{0};
    assert(XTaskQueueSubmitCallback(queue, KRAIT_TASK_QUEUE_PORT_WORK, &work_count, &OnTaskRan) ==
           KRAIT_STATUS_SUCCESS);
    assert(XTaskQueueSubmitCallback(queue, KRAIT_TASK_QUEUE_PORT_COMPLETION, &comp_count, &OnTaskRan) ==
           KRAIT_STATUS_SUCCESS);
    assert(XTaskQueueDispatch(queue, KRAIT_TASK_QUEUE_PORT_COMPLETION, 500) == 1);
    XTaskQueueCloseHandle(queue);
    assert(work_count.load() == 1);
    assert(comp_count.load() == 1);

    // XUser offline profile
    KraitAsyncBlock user_async{};
    assert(XUserAddAsync(0, &user_async) == KRAIT_STATUS_SUCCESS);
    assert(XAsyncGetStatus(&user_async, 1) == KRAIT_STATUS_SUCCESS);
    KraitUserHandle user = nullptr;
    assert(XUserAddResult(&user_async, &user) == KRAIT_STATUS_SUCCESS);
    uint64_t xuid = 0;
    assert(XUserGetId(user, &xuid) == KRAIT_STATUS_SUCCESS && xuid != 0);
    char gamertag[64]{};
    uint64_t used = 0;
    assert(XUserGetGamertag(user, gamertag, sizeof(gamertag), &used) == KRAIT_STATUS_SUCCESS);
    assert(std::string(gamertag) == "KraitPlayer");
    uint32_t state = 99;
    assert(XUserGetState(user, &state) == KRAIT_STATUS_SUCCESS && state == KRAIT_USER_STATE_SIGNED_IN);
    char locale[32]{};
    assert(XUserGetLocale(user, locale, sizeof(locale), &used) == KRAIT_STATUS_SUCCESS);
    assert(std::string(locale) == "en-US");
    KraitAsyncBlock tok_async{};
    assert(XUserGetTokenAndSignatureAsync(user, "GET", "https://example.org", &tok_async) == KRAIT_STATUS_SUCCESS);
    char tok_buf[128]{};
    assert(XUserGetTokenAndSignatureResult(&tok_async, tok_buf, sizeof(tok_buf), &used) == KRAIT_STATUS_SUCCESS);
    assert(std::string(tok_buf).find("offline") != std::string::npos);
    assert(fs::is_regular_file(tmp / "profile" / "profile.json"));

    // XGameSave atomic write, read, delete, and quota
    KraitGameSaveProviderHandle provider = nullptr;
    assert(XGameSaveInitializeProvider(user, "00000000-0000-0000-0000-000000000001", 0, &provider) ==
           KRAIT_STATUS_SUCCESS);
    KraitGameSaveContainerHandle container = nullptr;
    assert(XGameSaveCreateContainer(provider, "slot0", &container) == KRAIT_STATUS_SUCCESS);
    KraitGameSaveUpdateHandle update = nullptr;
    assert(XGameSaveCreateUpdate(container, "Slot 0", &update) == KRAIT_STATUS_SUCCESS);
    const std::string payload = "KRAIT_SAVE_PAYLOAD_V1";
    assert(XGameSaveSubmitBlobWrite(update, "state.bin", reinterpret_cast<const uint8_t*>(payload.data()),
                                    payload.size()) == KRAIT_STATUS_SUCCESS);
    assert(XGameSaveSubmitUpdate(update) == KRAIT_STATUS_SUCCESS);
    XGameSaveCloseUpdate(update);

    uint8_t read_buf[64]{};
    uint64_t bytes_read = 0;
    assert(XGameSaveReadBlobData(container, "state.bin", read_buf, sizeof(read_buf), &bytes_read) ==
           KRAIT_STATUS_SUCCESS);
    assert(bytes_read == payload.size());
    assert(std::memcmp(read_buf, payload.data(), payload.size()) == 0);

    int64_t remaining = 0;
    assert(XGameSaveGetRemainingQuota(provider, &remaining) == KRAIT_STATUS_SUCCESS);
    assert(remaining > 0);
    KraitGameSaveContainerInfo cinfo[4]{};
    uint32_t ccount = 0;
    assert(XGameSaveEnumerateContainerInfo(provider, nullptr, cinfo, 4, &ccount) == KRAIT_STATUS_SUCCESS);
    assert(ccount == 1 && std::string(cinfo[0].name) == "slot0" && cinfo[0].blob_count == 1);
    KraitGameSaveBlobInfo binfo[4]{};
    uint32_t bcount = 0;
    assert(XGameSaveEnumerateBlobInfo(container, "state", binfo, 4, &bcount) == KRAIT_STATUS_SUCCESS);
    assert(bcount == 1 && std::string(binfo[0].name) == "state.bin" && binfo[0].size == payload.size());

    KraitGameSaveUpdateHandle del_update = nullptr;
    assert(XGameSaveCreateUpdate(container, "Delete", &del_update) == KRAIT_STATUS_SUCCESS);
    assert(XGameSaveSubmitBlobDelete(del_update, "state.bin") == KRAIT_STATUS_SUCCESS);
    assert(XGameSaveSubmitUpdate(del_update) == KRAIT_STATUS_SUCCESS);
    XGameSaveCloseUpdate(del_update);
    assert(XGameSaveReadBlobData(container, "state.bin", read_buf, sizeof(read_buf), &bytes_read) ==
           KRAIT_STATUS_NOT_FOUND);

    XGameSaveCloseContainer(container);
    XGameSaveCloseProvider(provider);

    // XStore license & local DLC count
    KraitStoreContextHandle store = nullptr;
    assert(XStoreCreateContext(user, &store) == KRAIT_STATUS_SUCCESS);
    KraitAsyncBlock lic_async{};
    assert(XStoreQueryGameLicenseAsync(store, &lic_async) == KRAIT_STATUS_SUCCESS);
    KraitStoreLicense lic{};
    assert(XStoreQueryGameLicenseResult(&lic_async, &lic) == KRAIT_STATUS_SUCCESS);
    assert(lic.is_active == 1 && lic.is_trial == 0 && lic.dlc_count == 1);
    KraitAsyncBlock prod_async{};
    assert(XStoreEnumerateProductsAsync(store, &prod_async) == KRAIT_STATUS_SUCCESS);
    KraitStoreProductInfo prods[4]{};
    uint32_t prod_count = 0;
    assert(XStoreEnumerateProductsResult(&prod_async, prods, 4, &prod_count) == KRAIT_STATUS_SUCCESS);
    assert(prod_count == 2 && prods[0].is_base_game == 1 && std::string(prods[1].store_id) == "pack1");
    XStoreCloseContext(store);

    // XNetworking offline hint
    KraitConnectivityHint hint{};
    assert(XNetworkingGetConnectivityHint(&hint) == KRAIT_STATUS_SUCCESS);
    assert(hint.network_initialized == KRAIT_NETWORK_INIT_INITIALIZED);
    assert(hint.is_offline_mode == 1);

    XUserCloseHandle(user);
    XGameRuntimeUninitialize();
    fs::remove_all(tmp);
}

void TestXCurlLoopbackAndTls() {
    assert(KraitCurlGlobalInit(0) == 0);
    assert(KraitCurlProbeTlsContext() == 1);

    int srv = ::socket(AF_INET, SOCK_STREAM, 0);
    assert(srv >= 0);
    sockaddr_in addr{};
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = 0;
    assert(::bind(srv, reinterpret_cast<struct sockaddr*>(&addr), sizeof(addr)) == 0);
    socklen_t addr_len = sizeof(addr);
    assert(::getsockname(srv, reinterpret_cast<struct sockaddr*>(&addr), &addr_len) == 0);
    assert(::listen(srv, 1) == 0);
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
    assert(h != nullptr);
    const std::string url = "http://127.0.0.1:" + std::to_string(port) + "/ping";
    std::string body;
    assert(KraitCurlEasySetOptPtr(h, KRAIT_CURLOPT_URL, const_cast<char*>(url.c_str())) == 0);
    assert(KraitCurlEasySetOptPtr(h, KRAIT_CURLOPT_WRITEFUNCTION, reinterpret_cast<void*>(&OnHttpWrite)) == 0);
    assert(KraitCurlEasySetOptPtr(h, KRAIT_CURLOPT_WRITEDATA, &body) == 0);
    assert(KraitCurlEasySetOptLong(h, KRAIT_CURLOPT_TIMEOUT_MS, 5000) == 0);
    assert(KraitCurlEasyPerform(h) == 0);
    int64_t code = 0;
    assert(KraitCurlEasyGetInfoLong(h, KRAIT_CURLINFO_RESPONSE_CODE, &code) == 0);
    assert(code == 200);
    assert(body == "krait-ok");

    KraitCurlEasyCleanup(h);
    server.join();

    // Test HTTP POST with custom header, 302 redirect, and chunked transfer decoding.
    int srv2 = ::socket(AF_INET, SOCK_STREAM, 0);
    assert(srv2 >= 0);
    sockaddr_in addr2{};
    addr2.sin_family = AF_INET;
    addr2.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr2.sin_port = 0;
    assert(::bind(srv2, reinterpret_cast<struct sockaddr*>(&addr2), sizeof(addr2)) == 0);
    socklen_t len2 = sizeof(addr2);
    assert(::getsockname(srv2, reinterpret_cast<struct sockaddr*>(&addr2), &len2) == 0);
    assert(::listen(srv2, 2) == 0);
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
    assert(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_URL, const_cast<char*>(url2.c_str())) == 0);
    assert(KraitCurlEasySetOptLong(h2, KRAIT_CURLOPT_POST, 1) == 0);
    assert(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_POSTFIELDS, const_cast<char*>("a=1")) == 0);
    assert(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_HTTPHEADER, hdrs) == 0);
    assert(KraitCurlEasySetOptLong(h2, KRAIT_CURLOPT_FOLLOWLOCATION, 1) == 0);
    assert(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_WRITEFUNCTION, reinterpret_cast<void*>(&OnHttpWrite)) == 0);
    assert(KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_WRITEDATA, &body2) == 0);
    assert(KraitCurlEasyPerform(h2) == 0);
    assert(KraitCurlEasyGetInfoLong(h2, KRAIT_CURLINFO_RESPONSE_CODE, &code) == 0 && code == 200);
    assert(body2 == "hello world");
    assert(captured_req.find("POST /start") != std::string::npos);
    assert(captured_req.find("X-Krait-Test: yes") != std::string::npos);
    assert(captured_req.find("a=1") != std::string::npos);
    KraitCurlSlistFreeAll(hdrs);
    KraitCurlEasyCleanup(h2);
    server2.join();

    KraitCurlGlobalCleanup();
}

void TestGameInput() {
    KraitGameInputHandle gi = nullptr;
    assert(GameInputCreate(&gi) == KRAIT_STATUS_SUCCESS);

    DeviceCbState cb_state{};
    uint64_t token = 0;
    assert(GameInputRegisterDeviceCallback(gi, &cb_state, &OnDeviceEvent, &token) == KRAIT_STATUS_SUCCESS);

    const uint32_t dev_id = krait::VirtualGamepad::Attach();
    assert(cb_state.connects == 1 && cb_state.last_id == dev_id);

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
    assert(GameInputGetCurrentGamepadReading(gi, dev_id, &reading) == KRAIT_STATUS_SUCCESS);
    assert((reading.buttons & KRAIT_BTN_A) != 0);
    assert((reading.buttons & KRAIT_BTN_SHARE) != 0);
    assert(std::fabs(reading.left_thumbstick_x) < 1e-5f);
    assert(std::fabs(reading.left_thumbstick_y) < 1e-5f);
    assert(std::fabs(reading.right_thumbstick_x - 1.0f) < 1e-4f);
    assert(std::fabs(reading.right_trigger - 0.90f) < 1e-4f);

    KraitRumbleParams rumble{0.5f, 0.8f, 0.3f, 0.95f};
    assert(GameInputSetRumbleState(gi, dev_id, &rumble) == KRAIT_STATUS_SUCCESS);
    const KraitRumbleParams observed = krait::VirtualGamepad::LastRumble(dev_id);
    assert(std::fabs(observed.left_trigger - 0.3f) < 1e-5f);
    assert(std::fabs(observed.right_trigger - 0.95f) < 1e-5f);

    KraitGameInputDeviceInfo info{};
    assert(GameInputGetDeviceInfo(gi, dev_id, &info) == KRAIT_STATUS_SUCCESS);
    assert(info.device_id == dev_id && info.connected == 1u);
    assert((info.supported_kinds & KRAIT_GAMEINPUT_KIND_GAMEPAD) != 0u);
    assert(info.vendor_id == 0x045Eu);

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
    assert(GameInputCreateDispatcher(gi, &disp) == KRAIT_STATUS_SUCCESS);
    assert(GameInputRegisterReadingCallback(gi, dev_id, KRAIT_GAMEINPUT_KIND_KEYBOARD | KRAIT_GAMEINPUT_KIND_MOUSE,
                                            &rcb, +on_reading, &rtok) == KRAIT_STATUS_SUCCESS);

    KraitKeyboardState kb{};
    kb.keys[0x41] = 1u;
    krait::VirtualGamepad::InjectKeyboardState(dev_id, kb);
    KraitKeyboardState kb_out{};
    assert(GameInputGetCurrentKeyboardReading(gi, dev_id, &kb_out) == KRAIT_STATUS_SUCCESS);
    assert(kb_out.keys[0x41] == 1u);

    KraitMouseState ms{};
    ms.buttons = 1u;
    ms.position_x = 120;
    ms.position_y = -45;
    ms.wheel_y = 3;
    krait::VirtualGamepad::InjectMouseState(dev_id, ms);
    KraitMouseState ms_out{};
    assert(GameInputGetCurrentMouseReading(gi, dev_id, &ms_out) == KRAIT_STATUS_SUCCESS);
    assert(ms_out.buttons == 1u && ms_out.position_x == 120 && ms_out.wheel_y == 3);

    /* Queued until dispatched manually. */
    assert(rcb.count == 0u);
    uint32_t dispatched = 0;
    assert(GameInputDispatchEvents(disp, 0, &dispatched) == KRAIT_STATUS_SUCCESS);
    assert(dispatched == 2u && rcb.count == 2u && rcb.last_kind == KRAIT_GAMEINPUT_KIND_MOUSE);

    GameInputUnregisterReadingCallback(gi, rtok);
    GameInputReleaseDispatcher(disp);

    char backend_name[32]{};
    assert(GameInputProbeBackendName(backend_name, sizeof(backend_name)) == KRAIT_STATUS_SUCCESS);
    assert(std::string(backend_name) == "evdev" || std::string(backend_name) == "sdl3");

    krait::VirtualGamepad::Detach(dev_id);
    assert(cb_state.disconnects == 1);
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

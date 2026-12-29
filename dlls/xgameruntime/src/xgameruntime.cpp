// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xgameruntime.hpp"

#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

namespace fs = std::filesystem;

namespace {

constexpr uint64_t kDefaultXuid = 0x000900004B524149ULL;
constexpr int64_t kDefaultSaveQuota = 256LL * 1024 * 1024;
constexpr uint32_t kIanaEthernet = 6u;

std::mutex g_runtime_mutex;
int32_t g_init_refcount = 0;
bool g_offline_mode = true;
fs::path g_save_root;
fs::path g_profile_dir;
fs::path g_game_dir;

struct ProfileData {
    std::string gamertag = "KraitPlayer";
    uint64_t xuid = kDefaultXuid;
    std::string locale = "en-US";
};

ProfileData g_profile;

struct TaskItem {
    void* context = nullptr;
    KraitTaskQueueCallback callback = nullptr;
};

struct TaskPort {
    uint32_t mode = KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL;
    std::mutex mutex;
    std::condition_variable cv;
    std::deque<TaskItem> items;
    bool stopping = false;
    std::thread worker;
};

struct TaskQueueObj {
    TaskPort ports[2];
};

struct UserObj {
    uint64_t xuid = 0;
    std::string gamertag;
    std::string locale = "en-US";
    uint32_t state = KRAIT_USER_STATE_SIGNED_IN;
};

struct SaveProviderObj {
    fs::path root_dir;
    std::string scid;
};

struct SaveContainerObj {
    fs::path dir;
    std::string name;
};

struct SaveOp {
    bool is_delete = false;
    std::string blob_name;
    std::vector<uint8_t> data;
};

struct SaveUpdateObj {
    fs::path container_dir;
    std::string display_name;
    std::vector<SaveOp> ops;
};

struct StoreContextObj {
    uint64_t xuid = 0;
};

bool IsSafeName(const char* raw) {
    if (!raw || raw[0] == '\0') {
        return false;
    }
    const std::string_view sv(raw);
    if (sv.find("..") != std::string_view::npos || sv.find('/') != std::string_view::npos ||
        sv.find('\\') != std::string_view::npos) {
        return false;
    }
    return true;
}

void WorkerLoop(TaskPort* port) {
    while (true) {
        TaskItem item;
        {
            std::unique_lock lock(port->mutex);
            port->cv.wait(lock, [port] { return port->stopping || !port->items.empty(); });
            if (port->stopping && port->items.empty()) {
                return;
            }
            item = port->items.front();
            port->items.pop_front();
        }
        if (item.callback) {
            item.callback(item.context, 0);
        }
    }
}

void StartPortWorker(TaskPort& port, uint32_t mode) {
    port.mode = mode;
    if (mode == KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL || mode == KRAIT_TASK_QUEUE_DISPATCH_SERIALIZED_THREADPOOL) {
        port.worker = std::thread(WorkerLoop, &port);
    }
}

void StopPortWorker(TaskPort& port) {
    {
        std::lock_guard lock(port.mutex);
        port.stopping = true;
    }
    port.cv.notify_all();
    if (port.worker.joinable()) {
        port.worker.join();
    }
    std::deque<TaskItem> remaining;
    {
        std::lock_guard lock(port.mutex);
        remaining.swap(port.items);
    }
    for (const auto& item : remaining) {
        if (item.callback) {
            item.callback(item.context, 1);
        }
    }
}

std::string ReadFileString(const fs::path& path) {
    std::ifstream in(path);
    if (!in) {
        return {};
    }
    std::ostringstream ss;
    ss << in.rdbuf();
    return ss.str();
}

std::string ExtractJsonString(const std::string& json, const std::string& key) {
    const std::string pattern = "\"" + key + "\"";
    const size_t key_pos = json.find(pattern);
    if (key_pos == std::string::npos) {
        return {};
    }
    const size_t colon = json.find(':', key_pos + pattern.size());
    if (colon == std::string::npos) {
        return {};
    }
    const size_t q1 = json.find('"', colon + 1);
    if (q1 == std::string::npos) {
        return {};
    }
    const size_t q2 = json.find('"', q1 + 1);
    if (q2 == std::string::npos) {
        return {};
    }
    return json.substr(q1 + 1, q2 - q1 - 1);
}

uint64_t ExtractJsonU64(const std::string& json, const std::string& key, uint64_t fallback) {
    const std::string pattern = "\"" + key + "\"";
    const size_t key_pos = json.find(pattern);
    if (key_pos == std::string::npos) {
        return fallback;
    }
    const size_t colon = json.find(':', key_pos + pattern.size());
    if (colon == std::string::npos) {
        return fallback;
    }
    size_t pos = colon + 1;
    while (pos < json.size() && (json[pos] == ' ' || json[pos] == '\t')) {
        ++pos;
    }
    try {
        return std::stoull(json.substr(pos), nullptr, 0);
    } catch (...) {
        return fallback;
    }
}

void LoadOrCreateProfileLocked() {
    g_profile = ProfileData{};
    if (g_profile_dir.empty()) {
        return;
    }
    std::error_code ec;
    fs::create_directories(g_profile_dir, ec);
    const fs::path profile_path = g_profile_dir / "profile.json";
    if (fs::is_regular_file(profile_path, ec)) {
        const std::string text = ReadFileString(profile_path);
        const std::string gt = ExtractJsonString(text, "gamertag");
        const std::string loc = ExtractJsonString(text, "locale");
        if (!gt.empty())
            g_profile.gamertag = gt;
        if (!loc.empty())
            g_profile.locale = loc;
        g_profile.xuid = ExtractJsonU64(text, "xuid", kDefaultXuid);
        return;
    }
    std::ofstream out(profile_path);
    if (out) {
        out << "{\n"
            << "  \"gamertag\": \"" << g_profile.gamertag << "\",\n"
            << "  \"xuid\": " << g_profile.xuid << ",\n"
            << "  \"locale\": \"" << g_profile.locale << "\"\n"
            << "}\n";
    }
}

KRAIT_MS_ABI void AsyncCompletionThunk(void* ctx, uint32_t canceled) {
    (void)canceled;
    auto* blk = static_cast<KraitAsyncBlock*>(ctx);
    if (blk && blk->callback) {
        blk->callback(blk);
    }
}

void CompleteAsync(KraitAsyncBlock* async, int32_t status, void* result_ptr) {
    if (!async) {
        return;
    }
    async->status = status;
    async->result_ptr = result_ptr;
    async->completed = 1u;
    if (async->callback) {
        if (async->queue) {
            XTaskQueueSubmitCallback(async->queue, KRAIT_TASK_QUEUE_PORT_COMPLETION, async, &AsyncCompletionThunk);
        } else {
            async->callback(async);
        }
    }
}

uint32_t CountLocalDlc() {
    if (g_game_dir.empty()) {
        return 0;
    }
    std::error_code ec;
    const fs::path dlc_dir = g_game_dir / "DLC";
    if (!fs::is_directory(dlc_dir, ec)) {
        return 0;
    }
    uint32_t count = 0;
    for (const auto& entry : fs::directory_iterator(dlc_dir, ec)) {
        if (entry.is_directory(ec) || entry.is_regular_file(ec)) {
            ++count;
        }
    }
    return count;
}

} // namespace

extern "C" {

KRAIT_MS_ABI int32_t XGameRuntimeInitialize(void) {
    std::lock_guard lock(g_runtime_mutex);
    if (g_init_refcount == 0) {
        const char* offline_env = std::getenv("KRAIT_OFFLINE");
        g_offline_mode = !(offline_env && std::string_view(offline_env) == "0");

        if (const char* save_env = std::getenv("KRAIT_SAVE_DIR")) {
            g_save_root = fs::path(save_env);
        } else {
            g_save_root = fs::temp_directory_path() / "krait_saves";
        }

        if (const char* prof_env = std::getenv("KRAIT_PROFILE_DIR")) {
            g_profile_dir = fs::path(prof_env);
        } else {
            g_profile_dir = g_save_root / "profile";
        }

        if (const char* game_env = std::getenv("KRAIT_GAME_DIR")) {
            g_game_dir = fs::path(game_env);
        } else {
            g_game_dir.clear();
        }

        LoadOrCreateProfileLocked();
    }
    ++g_init_refcount;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XGameRuntimeUninitialize(void) {
    std::lock_guard lock(g_runtime_mutex);
    if (g_init_refcount > 0) {
        --g_init_refcount;
    }
}

KRAIT_MS_ABI int32_t XTaskQueueCreate(uint32_t work_mode, uint32_t completion_mode, KraitTaskQueueHandle* out_queue) {
    if (!out_queue || work_mode > KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE ||
        completion_mode > KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* q = new TaskQueueObj();
    StartPortWorker(q->ports[KRAIT_TASK_QUEUE_PORT_WORK], work_mode);
    StartPortWorker(q->ports[KRAIT_TASK_QUEUE_PORT_COMPLETION], completion_mode);
    *out_queue = q;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XTaskQueueCloseHandle(KraitTaskQueueHandle queue) {
    if (!queue) {
        return;
    }
    auto* q = static_cast<TaskQueueObj*>(queue);
    StopPortWorker(q->ports[KRAIT_TASK_QUEUE_PORT_WORK]);
    StopPortWorker(q->ports[KRAIT_TASK_QUEUE_PORT_COMPLETION]);
    delete q;
}

KRAIT_MS_ABI int32_t XTaskQueueSubmitCallback(KraitTaskQueueHandle queue, uint32_t port_idx, void* context,
                                              KraitTaskQueueCallback callback) {
    if (!queue || port_idx > KRAIT_TASK_QUEUE_PORT_COMPLETION || !callback) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* q = static_cast<TaskQueueObj*>(queue);
    TaskPort& port = q->ports[port_idx];
    if (port.mode == KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE) {
        callback(context, 0);
        return KRAIT_STATUS_SUCCESS;
    }
    {
        std::lock_guard lock(port.mutex);
        port.items.push_back(TaskItem{context, callback});
    }
    port.cv.notify_one();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI uint32_t XTaskQueueDispatch(KraitTaskQueueHandle queue, uint32_t port_idx, uint32_t timeout_ms) {
    if (!queue || port_idx > KRAIT_TASK_QUEUE_PORT_COMPLETION) {
        return 0;
    }
    auto* q = static_cast<TaskQueueObj*>(queue);
    TaskPort& port = q->ports[port_idx];
    TaskItem item;
    {
        std::unique_lock lock(port.mutex);
        if (port.items.empty()) {
            if (timeout_ms == 0) {
                return 0;
            }
            if (!port.cv.wait_for(lock, std::chrono::milliseconds(timeout_ms),
                                  [&] { return port.stopping || !port.items.empty(); })) {
                return 0;
            }
        }
        if (port.items.empty()) {
            return 0;
        }
        item = port.items.front();
        port.items.pop_front();
    }
    if (item.callback) {
        item.callback(item.context, 0);
    }
    return 1;
}

KRAIT_MS_ABI int32_t XAsyncGetStatus(KraitAsyncBlock* async, uint32_t wait) {
    (void)wait;
    if (!async) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if (!async->completed) {
        return 1;
    }
    return async->status;
}

KRAIT_MS_ABI int32_t XUserAddAsync(uint32_t options, KraitAsyncBlock* async) {
    (void)options;
    if (!async) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    ProfileData profile;
    {
        std::lock_guard lock(g_runtime_mutex);
        profile = g_profile;
    }
    auto* user = new UserObj{profile.xuid, profile.gamertag, profile.locale, KRAIT_USER_STATE_SIGNED_IN};
    CompleteAsync(async, KRAIT_STATUS_SUCCESS, user);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XUserAddResult(KraitAsyncBlock* async, KraitUserHandle* out_user) {
    if (!async || !out_user || !async->result_ptr) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_user = async->result_ptr;
    async->result_ptr = nullptr;
    return async->status;
}

KRAIT_MS_ABI int32_t XUserGetId(KraitUserHandle user, uint64_t* out_xuid) {
    if (!user || !out_xuid) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_xuid = static_cast<UserObj*>(user)->xuid;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XUserGetGamertag(KraitUserHandle user, char* buffer, uint64_t buffer_size, uint64_t* out_used) {
    if (!user || !buffer || buffer_size == 0) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* u = static_cast<UserObj*>(user);
    const size_t copy_len = std::min(u->gamertag.size(), static_cast<size_t>(buffer_size - 1));
    std::memcpy(buffer, u->gamertag.data(), copy_len);
    buffer[copy_len] = '\0';
    if (out_used) {
        *out_used = copy_len + 1;
    }
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XUserGetState(KraitUserHandle user, uint32_t* out_state) {
    if (!user || !out_state) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_state = static_cast<UserObj*>(user)->state;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XUserGetLocale(KraitUserHandle user, char* buffer, uint64_t buffer_size, uint64_t* out_used) {
    if (!user || !buffer || buffer_size == 0) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* u = static_cast<UserObj*>(user);
    const size_t copy_len = std::min(u->locale.size(), static_cast<size_t>(buffer_size - 1));
    std::memcpy(buffer, u->locale.data(), copy_len);
    buffer[copy_len] = '\0';
    if (out_used) {
        *out_used = copy_len + 1;
    }
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XUserGetTokenAndSignatureAsync(KraitUserHandle user, const char* http_method, const char* url,
                                                    KraitAsyncBlock* async) {
    (void)http_method;
    (void)url;
    if (!user || !async) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::string token = "XBL3.0 x=offline;krait_local_token";
    bool offline = true;
    {
        std::lock_guard lock(g_runtime_mutex);
        offline = g_offline_mode;
    }
    if (!offline) {
        if (const char* env_tok = std::getenv("KRAIT_XODUS_TOKEN")) {
            if (env_tok[0] != '\0') {
                token = env_tok;
            }
        } else {
            std::lock_guard lock(g_runtime_mutex);
            const fs::path sess = g_profile_dir / "xodus_session.json";
            std::error_code ec;
            if (fs::is_regular_file(sess, ec)) {
                const std::string t = ExtractJsonString(ReadFileString(sess), "token");
                if (!t.empty()) {
                    token = t;
                }
            }
        }
    }
    auto* heap_tok = new std::string(std::move(token));
    CompleteAsync(async, KRAIT_STATUS_SUCCESS, heap_tok);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XUserGetTokenAndSignatureResult(KraitAsyncBlock* async, char* token_buf, uint64_t token_buf_size,
                                                     uint64_t* out_used) {
    if (!async || !async->result_ptr || !token_buf || token_buf_size == 0) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* tok = static_cast<std::string*>(async->result_ptr);
    const size_t copy_len = std::min(tok->size(), static_cast<size_t>(token_buf_size - 1));
    std::memcpy(token_buf, tok->data(), copy_len);
    token_buf[copy_len] = '\0';
    if (out_used) {
        *out_used = tok->size() + 1;
    }
    delete tok;
    async->result_ptr = nullptr;
    return async->status;
}

KRAIT_MS_ABI void XUserCloseHandle(KraitUserHandle user) {
    delete static_cast<UserObj*>(user);
}

KRAIT_MS_ABI int32_t XGameSaveInitializeProvider(KraitUserHandle user, const char* scid, uint32_t sync_on_demand,
                                                 KraitGameSaveProviderHandle* out_provider) {
    (void)user;
    (void)sync_on_demand;
    if (!out_provider || !scid) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    fs::path root;
    {
        std::lock_guard lock(g_runtime_mutex);
        root = g_save_root / "xgamesave";
    }
    std::error_code ec;
    fs::create_directories(root, ec);
    if (ec) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    *out_provider = new SaveProviderObj{root, scid};
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XGameSaveCloseProvider(KraitGameSaveProviderHandle provider) {
    delete static_cast<SaveProviderObj*>(provider);
}

KRAIT_MS_ABI int32_t XGameSaveCreateContainer(KraitGameSaveProviderHandle provider, const char* name,
                                              KraitGameSaveContainerHandle* out_container) {
    if (!provider || !out_container || !IsSafeName(name)) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* p = static_cast<SaveProviderObj*>(provider);
    const fs::path dir = p->root_dir / name;
    std::error_code ec;
    fs::create_directories(dir, ec);
    if (ec) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    *out_container = new SaveContainerObj{dir, name};
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XGameSaveCloseContainer(KraitGameSaveContainerHandle container) {
    delete static_cast<SaveContainerObj*>(container);
}

KRAIT_MS_ABI int32_t XGameSaveCreateUpdate(KraitGameSaveContainerHandle container, const char* display_name,
                                           KraitGameSaveUpdateHandle* out_update) {
    if (!container || !out_update) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* c = static_cast<SaveContainerObj*>(container);
    *out_update = new SaveUpdateObj{c->dir, display_name ? display_name : "", {}};
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XGameSaveSubmitBlobWrite(KraitGameSaveUpdateHandle update, const char* blob_name,
                                              const uint8_t* data, uint64_t size) {
    if (!update || !IsSafeName(blob_name) || (size > 0 && !data)) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* u = static_cast<SaveUpdateObj*>(update);
    SaveOp op;
    op.is_delete = false;
    op.blob_name = blob_name;
    if (size > 0) {
        op.data.assign(data, data + size);
    }
    u->ops.push_back(std::move(op));
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XGameSaveSubmitBlobDelete(KraitGameSaveUpdateHandle update, const char* blob_name) {
    if (!update || !IsSafeName(blob_name)) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* u = static_cast<SaveUpdateObj*>(update);
    u->ops.push_back(SaveOp{true, blob_name, {}});
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XGameSaveSubmitUpdate(KraitGameSaveUpdateHandle update) {
    if (!update) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* u = static_cast<SaveUpdateObj*>(update);
    std::error_code ec;
    fs::create_directories(u->container_dir, ec);
    for (const auto& op : u->ops) {
        const fs::path target = u->container_dir / op.blob_name;
        if (op.is_delete) {
            fs::remove(target, ec);
            continue;
        }
        const fs::path tmp = u->container_dir / (op.blob_name + ".tmp");
        {
            std::ofstream out(tmp, std::ios::binary | std::ios::trunc);
            if (!out) {
                return KRAIT_STATUS_NO_MEMORY;
            }
            if (!op.data.empty()) {
                out.write(reinterpret_cast<const char*>(op.data.data()), static_cast<std::streamsize>(op.data.size()));
            }
            out.flush();
            if (!out.good()) {
                return KRAIT_STATUS_NO_MEMORY;
            }
        }
        fs::rename(tmp, target, ec);
        if (ec) {
            return KRAIT_STATUS_NO_MEMORY;
        }
    }
    u->ops.clear();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XGameSaveCloseUpdate(KraitGameSaveUpdateHandle update) {
    delete static_cast<SaveUpdateObj*>(update);
}

KRAIT_MS_ABI int32_t XGameSaveReadBlobData(KraitGameSaveContainerHandle container, const char* blob_name,
                                           uint8_t* buffer, uint64_t buffer_size, uint64_t* out_read) {
    if (!container || !IsSafeName(blob_name) || !out_read) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* c = static_cast<SaveContainerObj*>(container);
    const fs::path path = c->dir / blob_name;
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in) {
        return KRAIT_STATUS_NOT_FOUND;
    }
    const std::streamsize file_size = in.tellg();
    if (file_size < 0) {
        return KRAIT_STATUS_NOT_FOUND;
    }
    *out_read = static_cast<uint64_t>(file_size);
    if (!buffer || buffer_size < static_cast<uint64_t>(file_size)) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    in.seekg(0, std::ios::beg);
    if (file_size > 0 && !in.read(reinterpret_cast<char*>(buffer), file_size)) {
        return KRAIT_STATUS_NOT_FOUND;
    }
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XGameSaveGetRemainingQuota(KraitGameSaveProviderHandle provider, int64_t* out_remaining_bytes) {
    if (!provider || !out_remaining_bytes) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* p = static_cast<SaveProviderObj*>(provider);
    int64_t used = 0;
    std::error_code ec;
    for (const auto& entry : fs::recursive_directory_iterator(p->root_dir, ec)) {
        if (entry.is_regular_file(ec)) {
            used += static_cast<int64_t>(entry.file_size(ec));
        }
    }
    *out_remaining_bytes = used < kDefaultSaveQuota ? (kDefaultSaveQuota - used) : 0;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XGameSaveEnumerateContainerInfo(KraitGameSaveProviderHandle provider, const char* prefix,
                                                     KraitGameSaveContainerInfo* out_items, uint32_t max_items,
                                                     uint32_t* out_count) {
    if (!provider || !out_count) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* p = static_cast<SaveProviderObj*>(provider);
    const std::string_view pfx = prefix ? std::string_view(prefix) : std::string_view{};
    std::vector<KraitGameSaveContainerInfo> items;
    std::error_code ec;
    if (fs::is_directory(p->root_dir, ec)) {
        for (const auto& entry : fs::directory_iterator(p->root_dir, ec)) {
            if (!entry.is_directory(ec)) {
                continue;
            }
            const std::string name = entry.path().filename().string();
            if (!pfx.empty() && !name.starts_with(pfx)) {
                continue;
            }
            KraitGameSaveContainerInfo info{};
            std::strncpy(info.name, name.c_str(), sizeof(info.name) - 1);
            for (const auto& f : fs::directory_iterator(entry.path(), ec)) {
                if (f.is_regular_file(ec)) {
                    info.blob_count += 1;
                    info.total_size += f.file_size(ec);
                }
            }
            items.push_back(info);
        }
    }
    *out_count = static_cast<uint32_t>(items.size());
    if (out_items && max_items > 0) {
        const size_t n = std::min<size_t>(items.size(), max_items);
        std::memcpy(out_items, items.data(), n * sizeof(KraitGameSaveContainerInfo));
    }
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XGameSaveEnumerateBlobInfo(KraitGameSaveContainerHandle container, const char* prefix,
                                                KraitGameSaveBlobInfo* out_items, uint32_t max_items,
                                                uint32_t* out_count) {
    if (!container || !out_count) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* c = static_cast<SaveContainerObj*>(container);
    const std::string_view pfx = prefix ? std::string_view(prefix) : std::string_view{};
    std::vector<KraitGameSaveBlobInfo> items;
    std::error_code ec;
    if (fs::is_directory(c->dir, ec)) {
        for (const auto& entry : fs::directory_iterator(c->dir, ec)) {
            if (!entry.is_regular_file(ec)) {
                continue;
            }
            const std::string name = entry.path().filename().string();
            if (!pfx.empty() && !name.starts_with(pfx)) {
                continue;
            }
            KraitGameSaveBlobInfo info{};
            std::strncpy(info.name, name.c_str(), sizeof(info.name) - 1);
            info.size = entry.file_size(ec);
            items.push_back(info);
        }
    }
    *out_count = static_cast<uint32_t>(items.size());
    if (out_items && max_items > 0) {
        const size_t n = std::min<size_t>(items.size(), max_items);
        std::memcpy(out_items, items.data(), n * sizeof(KraitGameSaveBlobInfo));
    }
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XStoreCreateContext(KraitUserHandle user, KraitStoreContextHandle* out_context) {
    if (!out_context) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const uint64_t xuid = user ? static_cast<UserObj*>(user)->xuid : kDefaultXuid;
    *out_context = new StoreContextObj{xuid};
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XStoreCloseContext(KraitStoreContextHandle context) {
    delete static_cast<StoreContextObj*>(context);
}

KRAIT_MS_ABI int32_t XStoreQueryGameLicenseAsync(KraitStoreContextHandle context, KraitAsyncBlock* async) {
    if (!context || !async) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* license = new KraitStoreLicense{};
    license->is_active = 1u;
    license->is_trial = 0u;
    {
        std::lock_guard lock(g_runtime_mutex);
        license->dlc_count = CountLocalDlc();
    }
    CompleteAsync(async, KRAIT_STATUS_SUCCESS, license);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XStoreQueryGameLicenseResult(KraitAsyncBlock* async, KraitStoreLicense* out_license) {
    if (!async || !out_license || !async->result_ptr) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* lic = static_cast<KraitStoreLicense*>(async->result_ptr);
    *out_license = *lic;
    delete lic;
    async->result_ptr = nullptr;
    return async->status;
}

KRAIT_MS_ABI int32_t XStoreEnumerateProductsAsync(KraitStoreContextHandle context, KraitAsyncBlock* async) {
    if (!context || !async) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* list = new std::vector<KraitStoreProductInfo>();
    KraitStoreProductInfo base{};
    const char* sid = std::getenv("KRAIT_STORE_ID");
    std::strncpy(base.store_id, (sid && sid[0] != '\0') ? sid : "BASE_GAME", sizeof(base.store_id) - 1);
    std::strncpy(base.title, "Base Title", sizeof(base.title) - 1);
    base.is_base_game = 1u;
    base.is_owned = 1u;
    list->push_back(base);

    {
        std::lock_guard lock(g_runtime_mutex);
        if (!g_game_dir.empty()) {
            std::error_code ec;
            const fs::path dlc_dir = g_game_dir / "DLC";
            if (fs::is_directory(dlc_dir, ec)) {
                for (const auto& entry : fs::directory_iterator(dlc_dir, ec)) {
                    if (entry.is_directory(ec) || entry.is_regular_file(ec)) {
                        KraitStoreProductInfo dlc{};
                        const std::string name = entry.path().filename().string();
                        std::strncpy(dlc.store_id, name.c_str(), sizeof(dlc.store_id) - 1);
                        std::strncpy(dlc.title, name.c_str(), sizeof(dlc.title) - 1);
                        dlc.is_base_game = 0u;
                        dlc.is_owned = 1u;
                        list->push_back(dlc);
                    }
                }
            }
        }
    }
    CompleteAsync(async, KRAIT_STATUS_SUCCESS, list);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XStoreEnumerateProductsResult(KraitAsyncBlock* async, KraitStoreProductInfo* out_items,
                                                   uint32_t max_items, uint32_t* out_count) {
    if (!async || !async->result_ptr || !out_count) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* list = static_cast<std::vector<KraitStoreProductInfo>*>(async->result_ptr);
    *out_count = static_cast<uint32_t>(list->size());
    if (out_items && max_items > 0) {
        const size_t n = std::min<size_t>(list->size(), max_items);
        std::memcpy(out_items, list->data(), n * sizeof(KraitStoreProductInfo));
    }
    delete list;
    async->result_ptr = nullptr;
    return async->status;
}

KRAIT_MS_ABI int32_t XNetworkingGetConnectivityHint(KraitConnectivityHint* out_hint) {
    if (!out_hint) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard lock(g_runtime_mutex);
    out_hint->connectivity_level =
        g_offline_mode ? KRAIT_CONNECTIVITY_LOCAL_ACCESS : KRAIT_CONNECTIVITY_INTERNET_ACCESS;
    out_hint->network_initialized = KRAIT_NETWORK_INIT_INITIALIZED;
    out_hint->iana_interface_type = kIanaEthernet;
    out_hint->is_offline_mode = g_offline_mode ? 1u : 0u;
    return KRAIT_STATUS_SUCCESS;
}

} // extern "C"

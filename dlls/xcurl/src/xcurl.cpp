// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xcurl.hpp"

#include <arpa/inet.h>
#include <netdb.h>
#include <openssl/ssl.h>
#include <openssl/x509v3.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

#include <algorithm>
#include <cctype>
#include <cerrno>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

struct KraitCurlSlist {
    std::string data;
    KraitCurlSlist* next = nullptr;
};

namespace {

struct CurlEasyObj {
    std::string url;
    std::string custom_method;
    std::string post_fields;
    std::vector<std::string> headers;
    bool is_post = false;
    bool is_head = false;
    bool follow_location = false;
    KraitCurlWriteFn write_fn = nullptr;
    void* write_data = nullptr;
    int64_t timeout_ms = 10000;
    bool ssl_verify_peer = true;
    int64_t response_code = 0;
};

struct ParsedUrl {
    bool is_https = false;
    bool is_ipv6 = false;
    std::string host;
    std::string port;
    std::string path;
};

constexpr size_t kMaxResponseBytes = 64u * 1024u * 1024u;

bool HasCrLfOrNul(std::string_view sv) {
    for (unsigned char c : sv) {
        if (c == '\r' || c == '\n' || c == '\0') {
            return true;
        }
    }
    return false;
}

bool HasControlOrWs(std::string_view sv) {
    for (unsigned char c : sv) {
        if (c <= 0x20u || c == 0x7Fu) {
            return true;
        }
    }
    return false;
}

bool IsValidPort(std::string_view port) {
    if (port.empty() || port.size() > 5u) {
        return false;
    }
    uint32_t v = 0u;
    for (char ch : port) {
        if (!std::isdigit(static_cast<unsigned char>(ch))) {
            return false;
        }
        v = v * 10u + static_cast<uint32_t>(ch - '0');
    }
    return v >= 1u && v <= 65535u;
}

std::string FormatHostHeader(const ParsedUrl& parsed) {
    const std::string host_part = parsed.is_ipv6 ? ("[" + parsed.host + "]") : parsed.host;
    const bool is_default_port = (parsed.is_https && parsed.port == "443") || (!parsed.is_https && parsed.port == "80");
    return is_default_port ? host_part : (host_part + ":" + parsed.port);
}

std::string FormatOriginAuthority(const ParsedUrl& parsed) {
    const std::string host_part = parsed.is_ipv6 ? ("[" + parsed.host + "]") : parsed.host;
    return host_part + ":" + parsed.port;
}

bool IsIpLiteral(const std::string& host) {
    in_addr v4{};
    in6_addr v6{};
    return ::inet_pton(AF_INET, host.c_str(), &v4) == 1 || ::inet_pton(AF_INET6, host.c_str(), &v6) == 1;
}

std::string ToLowerCopy(std::string_view sv) {
    std::string out(sv);
    std::transform(out.begin(), out.end(), out.begin(),
                   [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    return out;
}

std::string TrimWs(std::string_view sv) {
    while (!sv.empty() && (sv.front() == ' ' || sv.front() == '\t' || sv.front() == '\r')) {
        sv.remove_prefix(1);
    }
    while (!sv.empty() && (sv.back() == ' ' || sv.back() == '\t' || sv.back() == '\r')) {
        sv.remove_suffix(1);
    }
    return std::string(sv);
}

bool ParseHttpUrl(const std::string& url, ParsedUrl& out) {
    out = {};
    if (HasControlOrWs(url)) {
        return false;
    }
    std::string_view rest = url;
    if (rest.starts_with("https://")) {
        out.is_https = true;
        rest.remove_prefix(8);
    } else if (rest.starts_with("http://")) {
        out.is_https = false;
        rest.remove_prefix(7);
    } else {
        return false;
    }

    const size_t slash = rest.find('/');
    const std::string_view authority = slash == std::string_view::npos ? rest : rest.substr(0, slash);
    out.path = slash == std::string_view::npos ? "/" : std::string(rest.substr(slash));
    if (authority.empty()) {
        return false;
    }

    if (authority.front() == '[') {
        const size_t close = authority.find(']');
        if (close == std::string_view::npos || close == 1u) {
            return false;
        }
        out.is_ipv6 = true;
        out.host = std::string(authority.substr(1, close - 1));
        const std::string_view tail = authority.substr(close + 1);
        if (tail.empty()) {
            out.port = out.is_https ? "443" : "80";
        } else if (tail.front() == ':') {
            out.port = std::string(tail.substr(1));
        } else {
            return false;
        }
    } else {
        const size_t colon = authority.rfind(':');
        if (colon != std::string_view::npos) {
            out.host = std::string(authority.substr(0, colon));
            out.port = std::string(authority.substr(colon + 1));
        } else {
            out.host = std::string(authority);
            out.port = out.is_https ? "443" : "80";
        }
    }
    return !out.host.empty() && IsValidPort(out.port);
}

int ConnectTcp(const std::string& host, const std::string& port, int64_t timeout_ms) {
    addrinfo hints{};
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;

    struct addrinfo* res = nullptr;
    if (::getaddrinfo(host.c_str(), port.c_str(), &hints, &res) != 0) {
        return -1;
    }

    int fd = -1;
    for (struct addrinfo* p = res; p != nullptr; p = p->ai_next) {
        fd = ::socket(p->ai_family, p->ai_socktype, p->ai_protocol);
        if (fd < 0) {
            continue;
        }
        timeval tv{};
        tv.tv_sec = timeout_ms / 1000;
        tv.tv_usec = (timeout_ms % 1000) * 1000;
        ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        ::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));

        if (::connect(fd, p->ai_addr, p->ai_addrlen) == 0) {
            break;
        }
        ::close(fd);
        fd = -1;
    }

    ::freeaddrinfo(res);
    return fd;
}

int64_t ParseHttpStatusCode(const std::string& headers) {
    const size_t sp = headers.find(' ');
    if (sp == std::string::npos || sp + 4 > headers.size()) {
        return 0;
    }
    return std::atoi(headers.c_str() + sp + 1);
}

std::string FindHeaderValue(const std::string& headers, std::string_view key_lower) {
    size_t pos = headers.find("\r\n");
    if (pos == std::string::npos) {
        return {};
    }
    pos += 2;
    while (pos < headers.size()) {
        size_t end = headers.find("\r\n", pos);
        if (end == std::string::npos) {
            end = headers.size();
        }
        const std::string_view line(headers.data() + pos, end - pos);
        const size_t colon = line.find(':');
        if (colon != std::string_view::npos && ToLowerCopy(line.substr(0, colon)) == key_lower) {
            return TrimWs(line.substr(colon + 1));
        }
        if (end == headers.size()) {
            break;
        }
        pos = end + 2;
    }
    return {};
}

std::string DecodeChunkedBody(const std::string& raw) {
    std::string out;
    size_t pos = 0;
    while (pos < raw.size()) {
        const size_t line_end = raw.find("\r\n", pos);
        if (line_end == std::string::npos) {
            break;
        }
        std::string size_str = raw.substr(pos, line_end - pos);
        const size_t semi = size_str.find(';');
        if (semi != std::string::npos) {
            size_str.resize(semi);
        }
        size_str = TrimWs(size_str);
        if (size_str.empty() || !std::isxdigit(static_cast<unsigned char>(size_str[0]))) {
            break;
        }
        errno = 0;
        char* endptr = nullptr;
        const unsigned long long parsed_len = std::strtoull(size_str.c_str(), &endptr, 16);
        if (errno != 0 || endptr == size_str.c_str() || *endptr != '\0') {
            break;
        }
        const size_t chunk_len = static_cast<size_t>(parsed_len);
        pos = line_end + 2;
        if (chunk_len == 0) {
            break;
        }
        if (chunk_len > raw.size() - pos) {
            break;
        }
        out.append(raw.data() + pos, chunk_len);
        pos += chunk_len;
        if (pos + 2 <= raw.size() && raw[pos] == '\r' && raw[pos + 1] == '\n') {
            pos += 2;
        }
    }
    return out;
}

[[gnu::noinline]] int32_t PerformImpl(CurlEasyObj* easy) {
    if (!easy) {
        return 1;
    }
    easy->response_code = 0;
    std::string current_url = easy->url;
    std::string method = easy->custom_method;
    if (method.empty()) {
        if (easy->is_head) {
            method = "HEAD";
        } else if (easy->is_post || !easy->post_fields.empty()) {
            method = "POST";
        } else {
            method = "GET";
        }
    }
    if (HasControlOrWs(method)) {
        return 3;
    }
    std::vector<std::string> active_headers = easy->headers;
    for (const auto& h : active_headers) {
        if (HasCrLfOrNul(h)) {
            return 3;
        }
    }
    std::string body_to_send = easy->post_fields;

    for (int hop = 0; hop <= 5; ++hop) {
        ParsedUrl parsed;
        if (!ParseHttpUrl(current_url, parsed)) {
            return 3;
        }

        const int fd = ConnectTcp(parsed.host, parsed.port, easy->timeout_ms);
        if (fd < 0) {
            return 7;
        }

        SSL_CTX* ctx = nullptr;
        SSL* ssl = nullptr;
        if (parsed.is_https) {
            ctx = SSL_CTX_new(TLS_client_method());
            if (!ctx) {
                ::close(fd);
                return 35;
            }
            if (easy->ssl_verify_peer) {
                SSL_CTX_set_default_verify_paths(ctx);
                SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, nullptr);
            }
            ssl = SSL_new(ctx);
            if (!ssl) {
                SSL_CTX_free(ctx);
                ::close(fd);
                return 35;
            }
            const bool is_ip = IsIpLiteral(parsed.host);
            if (easy->ssl_verify_peer) {
                SSL_set_hostflags(ssl, X509_CHECK_FLAG_NO_PARTIAL_WILDCARDS);
                X509_VERIFY_PARAM* param = SSL_get0_param(ssl);
                const int verify_ok = is_ip
                                          ? X509_VERIFY_PARAM_set1_ip_asc(param, parsed.host.c_str())
                                          : X509_VERIFY_PARAM_set1_host(param, parsed.host.c_str(), parsed.host.size());
                if (verify_ok != 1) {
                    SSL_free(ssl);
                    SSL_CTX_free(ctx);
                    ::close(fd);
                    return 35;
                }
            }
            if (!is_ip) {
                SSL_set_tlsext_host_name(ssl, parsed.host.c_str());
            }
            SSL_set_fd(ssl, fd);
            if (SSL_connect(ssl) != 1) {
                SSL_free(ssl);
                SSL_CTX_free(ctx);
                ::close(fd);
                return 35;
            }
        }

        std::string req = method + " " + parsed.path + " HTTP/1.1\r\nHost: " + FormatHostHeader(parsed) +
                          "\r\nConnection: close\r\nUser-Agent: Krait-XCurl/1.0\r\n";
        bool has_content_len = false;
        for (const auto& h : active_headers) {
            req += h + "\r\n";
            if (ToLowerCopy(h).starts_with("content-length:")) {
                has_content_len = true;
            }
        }
        if (!body_to_send.empty() && !has_content_len) {
            req += "Content-Length: " + std::to_string(body_to_send.size()) + "\r\n";
        }
        req += "\r\n";
        if (!body_to_send.empty()) {
            req += body_to_send;
        }

        size_t sent = 0;
        while (sent < req.size()) {
            const ssize_t n = ssl ? SSL_write(ssl, req.data() + sent, static_cast<int>(req.size() - sent))
                                  : ::send(fd, req.data() + sent, req.size() - sent, MSG_NOSIGNAL);
            if (n < 0 && !ssl && errno == EINTR) {
                continue;
            }
            if (n <= 0) {
                if (ssl) {
                    SSL_free(ssl);
                    SSL_CTX_free(ctx);
                }
                ::close(fd);
                return 55;
            }
            sent += static_cast<size_t>(n);
        }

        std::string response;
        char buf[4096];
        int32_t recv_err = 0;
        while (true) {
            const ssize_t n = ssl ? SSL_read(ssl, buf, sizeof(buf)) : ::recv(fd, buf, sizeof(buf), 0);
            if (n > 0) {
                if (static_cast<size_t>(n) > kMaxResponseBytes - response.size()) {
                    recv_err = 23;
                    break;
                }
                response.append(buf, static_cast<size_t>(n));
                continue;
            }
            if (n == 0) {
                break;
            }
            if (ssl) {
                const int ssl_err = SSL_get_error(ssl, static_cast<int>(n));
                if (ssl_err == SSL_ERROR_ZERO_RETURN) {
                    break;
                }
                recv_err = (errno == EAGAIN || errno == EWOULDBLOCK) ? 28 : 56;
                break;
            }
            if (errno == EINTR) {
                continue;
            }
            recv_err = (errno == EAGAIN || errno == EWOULDBLOCK) ? 28 : 56;
            break;
        }

        if (ssl) {
            SSL_shutdown(ssl);
            SSL_free(ssl);
            SSL_CTX_free(ctx);
        }
        ::close(fd);
        if (recv_err != 0) {
            return recv_err;
        }

        const size_t sep = response.find("\r\n\r\n");
        if (sep == std::string::npos) {
            return 52;
        }
        const std::string resp_headers = response.substr(0, sep);
        const int64_t code = ParseHttpStatusCode(resp_headers);
        easy->response_code = code;

        if (easy->follow_location && (code == 301 || code == 302 || code == 303 || code == 307 || code == 308)) {
            const std::string loc = FindHeaderValue(resp_headers, "location");
            if (!loc.empty()) {
                if (hop >= 5) {
                    return 47;
                }
                std::string next_url;
                if (loc.starts_with("http://") || loc.starts_with("https://")) {
                    next_url = loc;
                } else if (loc.starts_with("//")) {
                    next_url = (parsed.is_https ? "https:" : "http:") + loc;
                } else {
                    const std::string scheme = parsed.is_https ? "https://" : "http://";
                    const std::string slash = (!loc.empty() && loc.front() == '/') ? "" : "/";
                    next_url = scheme + FormatOriginAuthority(parsed) + slash + loc;
                }
                ParsedUrl next_parsed{};
                if (!ParseHttpUrl(next_url, next_parsed)) {
                    return 3;
                }
                const bool origin_changed = next_parsed.is_https != parsed.is_https ||
                                            ToLowerCopy(next_parsed.host) != ToLowerCopy(parsed.host) ||
                                            next_parsed.port != parsed.port;
                if (origin_changed) {
                    active_headers.erase(std::remove_if(active_headers.begin(), active_headers.end(),
                                                        [](const std::string& h) {
                                                            const std::string low = ToLowerCopy(h);
                                                            return low.starts_with("authorization:") ||
                                                                   low.starts_with("proxy-authorization:") ||
                                                                   low.starts_with("cookie:");
                                                        }),
                                         active_headers.end());
                }
                current_url = std::move(next_url);
                if (code == 301 || code == 302 || code == 303) {
                    method = "GET";
                    body_to_send.clear();
                }
                continue;
            }
        }

        std::string body = response.substr(sep + 4);
        const std::string te = ToLowerCopy(FindHeaderValue(resp_headers, "transfer-encoding"));
        if (te.find("chunked") != std::string::npos) {
            body = DecodeChunkedBody(body);
        }
        if (method != "HEAD" && easy->write_fn && !body.empty()) {
            const uint64_t written = easy->write_fn(body.data(), 1, body.size(), easy->write_data);
            if (written != body.size()) {
                return 23;
            }
        }
        return 0;
    }
    return 47;
}

} // namespace

extern "C" {

KRAIT_MS_ABI KraitCurlSlistHandle KraitCurlSlistAppend(KraitCurlSlistHandle list, const char* header) {
    if (!header) {
        return list;
    }
    auto* node = new KraitCurlSlist{header, nullptr};
    if (!list) {
        return node;
    }
    auto* cur = list;
    while (cur->next) {
        cur = cur->next;
    }
    cur->next = node;
    return list;
}

KRAIT_MS_ABI void KraitCurlSlistFreeAll(KraitCurlSlistHandle list) {
    while (list) {
        auto* next = list->next;
        delete list;
        list = next;
    }
}

KRAIT_MS_ABI int32_t KraitCurlGlobalInit(uint64_t flags) {
    (void)flags;
    return 0;
}

KRAIT_MS_ABI void KraitCurlGlobalCleanup(void) {}

KRAIT_MS_ABI KraitCurlHandle KraitCurlEasyInit(void) {
    return new CurlEasyObj();
}

KRAIT_MS_ABI void KraitCurlEasyCleanup(KraitCurlHandle handle) {
    delete static_cast<CurlEasyObj*>(handle);
}

KRAIT_MS_ABI int32_t KraitCurlEasySetOptPtr(KraitCurlHandle handle, int32_t opt, void* value) {
    if (!handle) {
        return 1;
    }
    auto* easy = static_cast<CurlEasyObj*>(handle);
    switch (opt) {
    case KRAIT_CURLOPT_URL:
        easy->url = value ? static_cast<const char*>(value) : "";
        return 0;
    case KRAIT_CURLOPT_POSTFIELDS:
        easy->post_fields = value ? static_cast<const char*>(value) : "";
        return 0;
    case KRAIT_CURLOPT_CUSTOMREQUEST:
        easy->custom_method = value ? static_cast<const char*>(value) : "";
        return 0;
    case KRAIT_CURLOPT_HTTPHEADER: {
        easy->headers.clear();
        for (auto* cur = static_cast<KraitCurlSlist*>(value); cur != nullptr; cur = cur->next) {
            easy->headers.push_back(cur->data);
        }
        return 0;
    }
    case KRAIT_CURLOPT_WRITEDATA:
        easy->write_data = value;
        return 0;
    case KRAIT_CURLOPT_WRITEFUNCTION:
        easy->write_fn = reinterpret_cast<KraitCurlWriteFn>(value);
        return 0;
    default:
        return 1;
    }
}

KRAIT_MS_ABI int32_t KraitCurlEasySetOptLong(KraitCurlHandle handle, int32_t opt, int64_t value) {
    if (!handle) {
        return 1;
    }
    auto* easy = static_cast<CurlEasyObj*>(handle);
    switch (opt) {
    case KRAIT_CURLOPT_POST:
        easy->is_post = (value != 0);
        return 0;
    case KRAIT_CURLOPT_NOBODY:
        easy->is_head = (value != 0);
        return 0;
    case KRAIT_CURLOPT_FOLLOWLOCATION:
        easy->follow_location = (value != 0);
        return 0;
    case KRAIT_CURLOPT_TIMEOUT_MS:
        easy->timeout_ms = value > 0 ? value : 10000;
        return 0;
    case KRAIT_CURLOPT_SSL_VERIFYPEER:
        easy->ssl_verify_peer = (value != 0);
        return 0;
    default:
        return 1;
    }
}

KRAIT_MS_ABI int32_t KraitCurlEasyPerform(KraitCurlHandle handle) {
    return PerformImpl(static_cast<CurlEasyObj*>(handle));
}

KRAIT_MS_ABI int32_t KraitCurlEasyGetInfoLong(KraitCurlHandle handle, int32_t info, int64_t* out_value) {
    if (!handle || !out_value) {
        return 1;
    }
    auto* easy = static_cast<CurlEasyObj*>(handle);
    if (info == KRAIT_CURLINFO_RESPONSE_CODE) {
        *out_value = easy->response_code;
        return 0;
    }
    return 1;
}

KRAIT_MS_ABI int32_t KraitCurlProbeTlsContext(void) {
    SSL_CTX* ctx = SSL_CTX_new(TLS_client_method());
    if (!ctx) {
        return 0;
    }
    const int ok = SSL_CTX_set_default_verify_paths(ctx);
    SSL_CTX_free(ctx);
    return ok == 1 ? 1 : 0;
}

} // extern "C"

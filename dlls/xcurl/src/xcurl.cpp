// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xcurl.hpp"

#include <arpa/inet.h>
#include <netdb.h>
#include <openssl/ssl.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <string>

namespace {

struct CurlEasyObj {
    std::string url;
    KraitCurlWriteFn write_fn = nullptr;
    void* write_data = nullptr;
    int64_t timeout_ms = 10000;
    bool ssl_verify_peer = true;
    int64_t response_code = 0;
};

struct ParsedUrl {
    bool is_https = false;
    std::string host;
    std::string port;
    std::string path;
};

bool ParseHttpUrl(const std::string& url, ParsedUrl& out) {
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

    const size_t colon = authority.rfind(':');
    if (colon != std::string_view::npos) {
        out.host = std::string(authority.substr(0, colon));
        out.port = std::string(authority.substr(colon + 1));
    } else {
        out.host = std::string(authority);
        out.port = out.is_https ? "443" : "80";
    }
    return !out.host.empty() && !out.port.empty();
}

int ConnectTcp(const std::string& host, const std::string& port, int64_t timeout_ms) {
    struct addrinfo hints{};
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
        struct timeval tv{};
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

} // namespace

extern "C" {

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
    if (!handle) {
        return 1;
    }
    auto* easy = static_cast<CurlEasyObj*>(handle);
    easy->response_code = 0;

    ParsedUrl parsed;
    if (!ParseHttpUrl(easy->url, parsed)) {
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
        SSL_set_tlsext_host_name(ssl, parsed.host.c_str());
        SSL_set_fd(ssl, fd);
        if (SSL_connect(ssl) != 1) {
            SSL_free(ssl);
            SSL_CTX_free(ctx);
            ::close(fd);
            return 35;
        }
    }

    const std::string req = "GET " + parsed.path +
                            " HTTP/1.1\r\n"
                            "Host: " +
                            parsed.host +
                            "\r\n"
                            "Connection: close\r\n"
                            "User-Agent: Krait-XCurl/1.0\r\n\r\n";

    ssize_t sent = 0;
    while (static_cast<size_t>(sent) < req.size()) {
        const ssize_t n = ssl ? SSL_write(ssl, req.data() + sent, static_cast<int>(req.size() - sent))
                              : ::send(fd, req.data() + sent, req.size() - sent, 0);
        if (n <= 0) {
            if (ssl) {
                SSL_free(ssl);
                SSL_CTX_free(ctx);
            }
            ::close(fd);
            return 55;
        }
        sent += n;
    }

    std::string response;
    char buf[4096];
    while (true) {
        const int n = ssl ? SSL_read(ssl, buf, sizeof(buf)) : static_cast<int>(::recv(fd, buf, sizeof(buf), 0));
        if (n <= 0) {
            break;
        }
        response.append(buf, static_cast<size_t>(n));
    }

    if (ssl) {
        SSL_shutdown(ssl);
        SSL_free(ssl);
        SSL_CTX_free(ctx);
    }
    ::close(fd);

    const size_t sep = response.find("\r\n\r\n");
    if (sep == std::string::npos) {
        return 52;
    }
    easy->response_code = ParseHttpStatusCode(response.substr(0, sep));
    const std::string body = response.substr(sep + 4);
    if (easy->write_fn && !body.empty()) {
        easy->write_fn(body.data(), 1, body.size(), easy->write_data);
    }
    return 0;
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

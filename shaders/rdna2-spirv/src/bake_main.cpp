// SPDX-License-Identifier: GPL-3.0-only
#include <atomic>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "krait/shader/container.hpp"
#include "krait/shader/pipeline.hpp"

namespace fs = std::filesystem;

int main(int argc, char** argv) {
    if (argc < 2) {
        std::cerr << "Usage: krait-shader-bake <game-dir> --cache <path> [--backend=hlsl|spirv] [--threads N]\n";
        return 1;
    }

    std::string game_dir = argv[1];
    std::string cache_path;
    std::string backend_name = "hlsl";
    unsigned threads = std::max(1u, std::thread::hardware_concurrency());

    for (int i = 2; i < argc; ++i) {
        const std::string a = argv[i];
        if (a == "--cache" && i + 1 < argc) {
            cache_path = argv[++i];
        } else if (a.rfind("--cache=", 0) == 0) {
            cache_path = a.substr(8);
        } else if (a.rfind("--backend=", 0) == 0) {
            backend_name = a.substr(10);
        } else if (a == "--threads" && i + 1 < argc) {
            threads = static_cast<unsigned>(std::max(1, std::atoi(argv[++i])));
        } else if (a.rfind("--threads=", 0) == 0) {
            threads = static_cast<unsigned>(std::max(1, std::atoi(a.substr(10).c_str())));
        }
    }

    if (cache_path.empty()) {
        cache_path = (fs::path(game_dir) / "cache_v1.bin").string();
    }

    krait::shader::ShaderPipeline pipeline;
    pipeline.SetPreferredBackend(backend_name == "spirv" ? krait::shader::ShaderBackend::DirectSpirv
                                                         : krait::shader::ShaderBackend::Hlsl);
    if (!pipeline.OpenCache(cache_path)) {
        std::cerr << "error: failed to open shader cache: " << cache_path << "\n";
        return 2;
    }

    std::vector<krait::shader::ParsedShaderContainer> work;
    std::error_code ec;
    if (!fs::is_directory(game_dir, ec) || ec) {
        std::cerr << "error: game directory not accessible: " << game_dir << "\n";
        return 2;
    }
    fs::recursive_directory_iterator iter(game_dir, ec);
    if (ec) {
        std::cerr << "error: failed to scan game directory: " << ec.message() << "\n";
        return 2;
    }
    for (const auto& entry : iter) {
        if (!entry.is_regular_file(ec) || ec) {
            ec.clear();
            continue;
        }
        const std::string ext = entry.path().extension().string();
        if (ext != ".krsh" && ext != ".sodb" && ext != ".pso" && ext != ".dxbc") {
            continue;
        }
        std::ifstream in(entry.path(), std::ios::binary | std::ios::ate);
        const std::streamsize sz = in ? static_cast<std::streamsize>(in.tellg()) : std::streamsize{0};
        if (sz <= 0) {
            continue;
        }
        in.seekg(0, std::ios::beg);
        std::vector<uint8_t> bytes(static_cast<size_t>(sz));
        if (!in.read(reinterpret_cast<char*>(bytes.data()), sz) || in.gcount() != sz) {
            std::cerr << "warning: failed to read shader file: " << entry.path().string() << "\n";
            continue;
        }

        std::string err;
        if (bytes.size() >= 4 && std::memcmp(bytes.data(), "SODB", 4) == 0) {
            std::vector<krait::shader::ParsedShaderContainer> bundle;
            if (krait::shader::ParseSodbBundle(bytes.data(), bytes.size(), bundle, err)) {
                for (auto& p : bundle) {
                    work.push_back(std::move(p));
                }
            }
        } else {
            krait::shader::ParsedShaderContainer parsed{};
            if (krait::shader::ParseShaderContainer(bytes.data(), bytes.size(), parsed, err)) {
                work.push_back(std::move(parsed));
            }
        }
    }

    std::atomic<size_t> next_idx{0};
    std::atomic<uint32_t> compiled{0};
    std::atomic<uint32_t> cached{0};
    std::atomic<uint32_t> stripped{0};
    std::atomic<uint32_t> failed{0};

    std::vector<std::thread> workers;
    const unsigned n_workers = std::min<unsigned>(threads, std::max<unsigned>(1u, static_cast<unsigned>(work.size())));
    for (unsigned t = 0; t < n_workers; ++t) {
        workers.emplace_back([&]() {
            while (true) {
                const size_t i = next_idx.fetch_add(1, std::memory_order_relaxed);
                if (i >= work.size()) {
                    break;
                }
                const auto res = pipeline.TranslateParsed(work[i], true);
                if (!res.ok) {
                    failed.fetch_add(1, std::memory_order_relaxed);
                    std::cerr << "bake error: " << res.error << "\n";
                } else if (res.lane == krait::shader::ContainerLane::DxilStrip) {
                    stripped.fetch_add(1, std::memory_order_relaxed);
                } else if (res.cache_hit) {
                    cached.fetch_add(1, std::memory_order_relaxed);
                } else {
                    compiled.fetch_add(1, std::memory_order_relaxed);
                }
            }
        });
    }
    for (auto& w : workers) {
        w.join();
    }

    std::cout << "Baked " << work.size() << " shaders: compiled=" << compiled.load() << " cache_hit=" << cached.load()
              << " dxil_stripped=" << stripped.load() << " failed=" << failed.load() << " cache=" << cache_path << "\n";
    return failed.load() == 0 ? 0 : 3;
}

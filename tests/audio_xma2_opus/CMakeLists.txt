# SPDX-License-Identifier: GPL-3.0-only

add_executable(audio_unit_test audio_unit_test.cpp)
target_link_libraries(audio_unit_test PRIVATE
    krait_test_support
    krait_xaudio2_x
    PkgConfig::AVCODEC
    PkgConfig::AVUTIL
    PkgConfig::OPUS
    Threads::Threads
)
add_test(NAME audio_unit_test COMMAND audio_unit_test)

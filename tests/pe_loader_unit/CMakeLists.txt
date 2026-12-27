# SPDX-License-Identifier: GPL-3.0-only

add_executable(pe_loader_unit_test pe_loader_unit_test.cpp)
target_link_libraries(pe_loader_unit_test PRIVATE
    krait_test_support
    krait_pe_loader
    krait_xmem
    krait_telemetry
    Threads::Threads
)

add_test(NAME pe_loader_unit_test COMMAND pe_loader_unit_test)

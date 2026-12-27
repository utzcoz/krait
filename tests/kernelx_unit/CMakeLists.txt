# SPDX-License-Identifier: GPL-3.0-only

add_executable(kernelx_unit_test kernelx_unit_test.cpp)
target_link_libraries(kernelx_unit_test PRIVATE
    krait_test_support
    krait_kernelx
    krait_xmem
    krait_telemetry
    Threads::Threads
)

add_test(NAME kernelx_unit_test COMMAND kernelx_unit_test)

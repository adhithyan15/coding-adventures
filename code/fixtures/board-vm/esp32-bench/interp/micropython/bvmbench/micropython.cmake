# BVM21: the bvmbench user C module for CMake-built MicroPython ports
# (esp32, rp2). build_mpy.sh stages this directory with the bench core and
# bvm_native.h beside it, then passes USER_C_MODULES=<staged>/micropython.cmake.
add_library(usermod_bvmbench INTERFACE)
target_sources(usermod_bvmbench INTERFACE
    ${CMAKE_CURRENT_LIST_DIR}/modbvmbench.c
    ${CMAKE_CURRENT_LIST_DIR}/bench_port_micropython.c
    ${CMAKE_CURRENT_LIST_DIR}/bench_core.c
)
target_include_directories(usermod_bvmbench INTERFACE ${CMAKE_CURRENT_LIST_DIR})
target_link_libraries(usermod INTERFACE usermod_bvmbench)

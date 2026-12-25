cmake_minimum_required(VERSION 3.16)
project(nizho-crest-edge LANGUAGES CXX)

option(NIZHO_CREST_EDGE_PLUGIN "Build the KWin plugin (needs kwin-devel)" ON)
# A second plugin that moves the pointer over D-Bus, for scripts/test-crest-bar-live.py. Never in the image.
option(NIZHO_TEST_HAND "Build the test-only pointer" OFF)

include(CTest)

# When a push is a push has no KWin in it, so its test builds anywhere.
add_executable(test_push test_push.cpp)
target_compile_features(test_push PRIVATE cxx_std_17)
if(BUILD_TESTING)
    add_test(NAME push COMMAND test_push)
endif()

if(NIZHO_CREST_EDGE_PLUGIN)
    find_package(ECM REQUIRED NO_MODULE)
    set(CMAKE_MODULE_PATH ${ECM_MODULE_PATH})
    set(CMAKE_CXX_STANDARD 23)   # workspace.h of KWin 6.8 needs std::expected
    set(CMAKE_AUTOMOC ON)

    find_package(Qt6 REQUIRED COMPONENTS Core Gui Widgets DBus)
    find_package(KWin REQUIRED)

    # The IID is "org.kde.kwin.PluginFactoryInterface" + KWin's plugin version string.
    find_file(NIZHO_KWIN_CONFIG_H config-kwin.h PATHS ${KWin_INCLUDE_DIRS} /usr/include/kwin REQUIRED)
    file(STRINGS ${NIZHO_KWIN_CONFIG_H} _kwin_ver REGEX "define KWIN_PLUGIN_VERSION_STRING")
    string(REGEX REPLACE ".*\"([^\"]+)\".*" "\\1" _kwin_ver "${_kwin_ver}")
    message(STATUS "KWin plugin version string: ${_kwin_ver}")

    function(nizho_kwin_plugin name source)
        add_library(${name} MODULE ${source})
        target_compile_definitions(${name} PRIVATE NIZHO_PLUGIN_IID="org.kde.kwin.PluginFactoryInterface${_kwin_ver}")
        set_target_properties(${name} PROPERTIES PREFIX "")
        target_link_libraries(${name} PRIVATE KWin::kwin Qt6::Core Qt6::Gui Qt6::DBus)
    endfunction()

    nizho_kwin_plugin(nizho-crest-edge plugin.cpp)
    if(NIZHO_TEST_HAND)
        nizho_kwin_plugin(nizho-test-hand tests/hand.cpp)
    endif()

    # The same check as for the gestures plugin: loads it the way KWin does, so a plugin KWin would
    # refuse fails the build instead of shipping.
    add_executable(check_load ../kwin-gestures/check_load.cpp)
    target_link_libraries(check_load PRIVATE KWin::kwin Qt6::Core)
    add_dependencies(check_load nizho-crest-edge)
endif()

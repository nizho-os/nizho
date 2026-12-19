cmake_minimum_required(VERSION 3.20)
project(nizho-crest LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.6 REQUIRED COMPONENTS Gui Quick DBus Svg)
find_package(KF6GlobalAccel REQUIRED)
find_package(LayerShellQt REQUIRED)

# The look is chosen at build time (-DCREST_LOOK=nizho) and can be overridden with --look.
set(CREST_LOOK "nizho" CACHE STRING "Default Crest look (directory under qml/looks)")

# Where the QML lives at run time. The default is the source tree (host builds); the image
# builds with -DCREST_QML_DIR=/usr/share/nizho-crest/qml.
set(CREST_QML_DIR "${CMAKE_CURRENT_SOURCE_DIR}/qml" CACHE PATH "Directory holding Shell.qml and looks/")

# Test hooks (org.nizho.CrestTest, --test-hooks, --key) exist only in harness builds.
option(CREST_TEST_HOOKS "Build the test-only D-Bus interface and flags" OFF)

qt_add_executable(nizho-crest main.cpp)
if(CREST_TEST_HOOKS)
    target_compile_definitions(nizho-crest PRIVATE CREST_TEST_HOOKS)
endif()
target_compile_definitions(nizho-crest PRIVATE
    CREST_QML_DIR="${CREST_QML_DIR}"
    CREST_LOOK="${CREST_LOOK}")
target_link_libraries(nizho-crest PRIVATE Qt6::Gui Qt6::Quick Qt6::DBus Qt6::Svg
    KF6::GlobalAccel LayerShellQt::Interface)
install(TARGETS nizho-crest DESTINATION bin)

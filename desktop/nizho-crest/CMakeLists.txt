cmake_minimum_required(VERSION 3.20)
project(nizho-crest LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.6 REQUIRED COMPONENTS Gui Quick DBus Svg)
find_package(KF6GlobalAccel REQUIRED)
find_package(LayerShellQt REQUIRED)

# The look is chosen at build time (-DCREST_LOOK=<dir under qml/looks>; empty = the brand's own
# look) and can be overridden with --look.
set(CREST_LOOK "" CACHE STRING "Default Crest look (directory under qml/looks); empty = CREST_BRAND")

# The brand names the app, the D-Bus names and the desktop id. The shared core has no other
# brand text: everything else comes from the look (qml/looks/<name>).
set(CREST_BRAND "nizho" CACHE STRING "Brand: nizho | arka")
set_property(CACHE CREST_BRAND PROPERTY STRINGS nizho arka)
if(CREST_BRAND STREQUAL "nizho")
    set(CREST_APP "nizho-crest")
    set(CREST_BUS "org.nizho.Crest")
    set(CREST_TEST_BUS "org.nizho.CrestTest")
    set(CREST_MEETING_BUS "org.nizho.Meeting1")
    set(CREST_DESKTOP_ID "org.nizho.crest")
    set(CREST_CONFIG "nizhocrestrc")
    set(CREST_PRIVACY_BUS "org.nizho.PrivacyIndicator")
    set(CREST_PRIVACY_PATH "/org/nizho/PrivacyIndicator")
elseif(CREST_BRAND STREQUAL "arka")
    set(CREST_APP "arka-crest")
    set(CREST_BUS "org.arka.Crest")
    set(CREST_TEST_BUS "org.arka.CrestTest")
    set(CREST_MEETING_BUS "org.arka.Meeting1")
    set(CREST_DESKTOP_ID "org.arka.crest")
    set(CREST_CONFIG "arkacrestrc")
    set(CREST_PRIVACY_BUS "org.arka.PrivacyIndicator")
    set(CREST_PRIVACY_PATH "/org/arka/PrivacyIndicator")
else()
    message(FATAL_ERROR "CREST_BRAND must be nizho or arka")
endif()

if(CREST_LOOK STREQUAL "")
    set(CREST_LOOK "${CREST_BRAND}")
endif()

# Where the QML lives at run time. The default is the source tree (host builds); the image
# builds with -DCREST_QML_DIR=/usr/share/nizho-crest/qml.
set(CREST_QML_DIR "${CMAKE_CURRENT_SOURCE_DIR}/qml" CACHE PATH "Directory holding Shell.qml and looks/")

# Test hooks (the brand's CrestTest interface, --test-hooks, --key) exist only in harness builds.
option(CREST_TEST_HOOKS "Build the test-only D-Bus interface and flags" OFF)

qt_add_executable(nizho-crest main.cpp media.cpp media.h)
set_target_properties(nizho-crest PROPERTIES OUTPUT_NAME "${CREST_APP}")
if(CREST_TEST_HOOKS)
    target_compile_definitions(nizho-crest PRIVATE CREST_TEST_HOOKS)
    find_package(Qt6 REQUIRED COMPONENTS Test)
    qt_add_executable(tst_media tests/tst_media.cpp media.cpp media.h)
    target_link_libraries(tst_media PRIVATE Qt6::Quick Qt6::DBus Qt6::Test)
    target_compile_definitions(tst_media PRIVATE CREST_TEST_HOOKS
        CREST_PRIVACY_BUS="${CREST_PRIVACY_BUS}" CREST_PRIVACY_PATH="${CREST_PRIVACY_PATH}")
endif()
target_compile_definitions(nizho-crest PRIVATE
    CREST_APP="${CREST_APP}"
    CREST_BUS="${CREST_BUS}"
    CREST_TEST_BUS="${CREST_TEST_BUS}"
    CREST_MEETING_BUS="${CREST_MEETING_BUS}"
    CREST_PRIVACY_BUS="${CREST_PRIVACY_BUS}"
    CREST_PRIVACY_PATH="${CREST_PRIVACY_PATH}"
    CREST_DESKTOP_ID="${CREST_DESKTOP_ID}"
    CREST_CONFIG="${CREST_CONFIG}"
    CREST_QML_DIR="${CREST_QML_DIR}"
    CREST_LOOK="${CREST_LOOK}")
target_link_libraries(nizho-crest PRIVATE Qt6::Gui Qt6::Quick Qt6::DBus Qt6::Svg
    KF6::GlobalAccel LayerShellQt::Interface)
install(TARGETS nizho-crest DESTINATION bin)

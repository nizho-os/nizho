cmake_minimum_required(VERSION 3.20)
project(nizho-ribbon-dock LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.6 REQUIRED COMPONENTS Gui Quick Svg DBus)
find_package(LayerShellQt 6.6 REQUIRED)   # setScreen
find_package(KF6GlobalAccel REQUIRED)
find_package(PNG REQUIRED)

# Where the QML lives at run time. The default is the source tree (host builds).
set(RIBBON_QML_DIR "${CMAKE_CURRENT_SOURCE_DIR}/qml" CACHE PATH "Directory holding Dock.qml and looks/")

# Test hooks (--grab, --z, --theme, --idle-check) exist only in harness builds.
option(RIBBON_TEST_HOOKS "Build the test-only flags" OFF)

# The launchers a new dock starts with: the same list Classic's dock ships (read at run time).
set(RIBBON_PINS_CONF "${CMAKE_CURRENT_SOURCE_DIR}/../crystal-dock/panel_1.conf" CACHE FILEPATH "Default launchers (panel_1.conf)")

qt_add_executable(nizho-ribbon-dock main.cpp ribbonsurface.cpp ribbonsurface.h taskicon.cpp taskicon.h pictures.cpp pictures.h)
if(RIBBON_TEST_HOOKS)
    target_compile_definitions(nizho-ribbon-dock PRIVATE RIBBON_TEST_HOOKS)
endif()
target_compile_definitions(nizho-ribbon-dock PRIVATE
    RIBBON_APP="nizho-ribbon-dock"
    RIBBON_DESKTOP_ID="org.nizho.ribbon-dock"
    RIBBON_QML_DIR="${RIBBON_QML_DIR}"
    RIBBON_PINS_CONF="${RIBBON_PINS_CONF}")
# The QML plugins (org.kde.taskmanager) are loaded from the system at run time, not linked.
set_target_properties(nizho-ribbon-dock PROPERTIES QT_SKIP_AUTO_QML_PLUGIN_INCLUSION TRUE)
target_link_libraries(nizho-ribbon-dock PRIVATE Qt6::Gui Qt6::Quick Qt6::Svg Qt6::DBus LayerShellQt::Interface KF6::GlobalAccel PNG::PNG)
install(TARGETS nizho-ribbon-dock DESTINATION bin)

# The TaskIcon rule test (a QtQuickTest with the C++ type registered). RIBBON_ICONS_DIR names a folder with the
# approved still's five SVG icons.
option(RIBBON_BUILD_TESTS "Build the TaskIcon test" OFF)
if(RIBBON_BUILD_TESTS)
    find_package(Qt6 REQUIRED COMPONENTS QuickTest)
    qt_add_executable(ribbon-taskicon-test tests/tst_taskicon_main.cpp taskicon.cpp taskicon.h pictures.cpp pictures.h)
    target_compile_definitions(ribbon-taskicon-test PRIVATE QUICK_TEST_SOURCE_DIR="${CMAKE_CURRENT_SOURCE_DIR}/tests")
    set_target_properties(ribbon-taskicon-test PROPERTIES QT_SKIP_AUTO_QML_PLUGIN_INCLUSION TRUE)
    target_link_libraries(ribbon-taskicon-test PRIVATE Qt6::Gui Qt6::Quick Qt6::QuickTest Qt6::Svg PNG::PNG)
endif()

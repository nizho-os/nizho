cmake_minimum_required(VERSION 3.20)
project(nizho-wheel LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.6 REQUIRED COMPONENTS Gui Quick DBus)
find_package(KF6GlobalAccel REQUIRED)
find_package(KF6WindowSystem REQUIRED)
find_package(LayerShellQt REQUIRED)

qt_add_executable(nizho-wheel main.cpp)
qt_add_resources(nizho-wheel "qml" PREFIX "/" FILES Wheel.qml accent.js shades.js)
# The shared spring (desktop/nizho-motion), compiled in as the QML module org.nizho.motion. The image build
# copies that folder next to this one and passes its place in NIZHO_MOTION_DIR.
set(NIZHO_MOTION_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../desktop/nizho-motion" CACHE PATH "desktop/nizho-motion")
set(NIZHO_MOTION_FILES qmldir Spring.qml Motion.js)
list(TRANSFORM NIZHO_MOTION_FILES PREPEND "${NIZHO_MOTION_DIR}/")
foreach(f ${NIZHO_MOTION_FILES})
    get_filename_component(n "${f}" NAME)
    set_source_files_properties("${f}" PROPERTIES QT_RESOURCE_ALIAS "${n}")
endforeach()
qt_add_resources(nizho-wheel "motion" PREFIX "/org/nizho/motion" FILES ${NIZHO_MOTION_FILES})
target_link_libraries(nizho-wheel PRIVATE Qt6::Gui Qt6::Quick Qt6::DBus
    KF6::GlobalAccel KF6::WindowSystem LayerShellQt::Interface)
install(TARGETS nizho-wheel DESTINATION bin)

cmake_minimum_required(VERSION 3.20)
project(nizho-edit LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.6 REQUIRED COMPONENTS Gui Quick QuickControls2)

qt_add_executable(nizho-edit main.cpp)
qt_add_resources(nizho-edit "qml" PREFIX "/" FILES Edit.qml Player.qml)
# The shared spring (desktop/nizho-motion), compiled in as the QML module org.nizho.motion. The image build
# copies that folder next to this one and passes its place in NIZHO_MOTION_DIR.
set(NIZHO_MOTION_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../desktop/nizho-motion" CACHE PATH "desktop/nizho-motion")
set(NIZHO_MOTION_FILES qmldir Spring.qml Motion.js)
list(TRANSFORM NIZHO_MOTION_FILES PREPEND "${NIZHO_MOTION_DIR}/")
foreach(f ${NIZHO_MOTION_FILES})
    get_filename_component(n "${f}" NAME)
    set_source_files_properties("${f}" PROPERTIES QT_RESOURCE_ALIAS "${n}")
endforeach()
qt_add_resources(nizho-edit "motion" PREFIX "/org/nizho/motion" FILES ${NIZHO_MOTION_FILES})
target_link_libraries(nizho-edit PRIVATE Qt6::Gui Qt6::Quick Qt6::QuickControls2)
install(TARGETS nizho-edit DESTINATION bin)

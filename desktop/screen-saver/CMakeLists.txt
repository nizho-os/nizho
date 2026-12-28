cmake_minimum_required(VERSION 3.20)
project(nizho-screen-saver LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.6 REQUIRED COMPONENTS Gui Quick)
find_package(LayerShellQt REQUIRED)
find_package(KF6Screen REQUIRED)     # libkscreen, for whether the screens are off

qt_add_executable(nizho-screen-saver-view main.cpp)
# The .qsb files are committed; run build-shaders.sh after changing a shader.
qt_add_resources(nizho-screen-saver-view "saver" PREFIX "/"
    FILES Saver.qml field.frag.qsb faces.frag.qsb final.frag.qsb)
target_link_libraries(nizho-screen-saver-view PRIVATE Qt6::Gui Qt6::Quick LayerShellQt::Interface KF6::ScreenDpms)
install(TARGETS nizho-screen-saver-view DESTINATION bin)

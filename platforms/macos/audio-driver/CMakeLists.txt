cmake_minimum_required(VERSION 3.20)
project(audio_driver CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

set(CODESIGN_ID "" CACHE STRING
    "Codesign identity for the driver bundle (empty to skip signing)")
set(TEAM_ID "" CACHE STRING "Apple Team ID the driver requires of the app that calls it")
if(TEAM_ID STREQUAL "")
  message(FATAL_ERROR "TEAM_ID is empty: build with build.sh, which reads it from signing.local.toml")
endif()

set(GENERATED_DIR "${CMAKE_CURRENT_SOURCE_DIR}/generated")
set(SHARED_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../shared")

# The bundle name comes from the generated Info.plist so it follows branding.
file(READ "${GENERATED_DIR}/Info.plist" INFO_PLIST)
string(REGEX MATCH "CFBundleExecutable</key>[ \t\r\n]*<string>([^<]+)</string>" _ "${INFO_PLIST}")
set(DRIVER_NAME "${CMAKE_MATCH_1}")
if(DRIVER_NAME STREQUAL "")
  message(FATAL_ERROR "CFBundleExecutable not found in generated/Info.plist")
endif()

add_subdirectory("${CMAKE_CURRENT_SOURCE_DIR}/third_party/libASPL"
    "${CMAKE_CURRENT_BINARY_DIR}/libASPL" EXCLUDE_FROM_ALL)

find_library(COREFOUNDATION CoreFoundation REQUIRED)
find_library(SECURITY Security REQUIRED)

add_library(AudioDriver MODULE src/driver.cpp src/shm_publisher.cpp src/client_check.cpp)
target_include_directories(AudioDriver PRIVATE src "${SHARED_DIR}" "${GENERATED_DIR}")
target_link_libraries(AudioDriver PRIVATE libASPL ${SECURITY} ${COREFOUNDATION})
target_compile_definitions(AudioDriver PRIVATE TEAM_ID="${TEAM_ID}")
target_compile_options(AudioDriver PRIVATE -Wall -Wextra -Wno-unused-parameter -fvisibility=hidden)
set_target_properties(AudioDriver PROPERTIES
  OUTPUT_NAME "${DRIVER_NAME}"
  BUNDLE TRUE
  BUNDLE_EXTENSION driver
  PREFIX ""
  SUFFIX ""
  MACOSX_BUNDLE_INFO_PLIST "${GENERATED_DIR}/Info.plist"
)

if(NOT CODESIGN_ID STREQUAL "")
  add_custom_command(TARGET AudioDriver POST_BUILD
    COMMAND codesign --force --sign "${CODESIGN_ID}" "$<TARGET_BUNDLE_DIR:AudioDriver>"
    COMMENT "Signing ${DRIVER_NAME}.driver"
    VERBATIM)
endif()

enable_testing()
add_executable(ring_test tests/ring_test.cpp)
target_include_directories(ring_test PRIVATE src)
target_compile_options(ring_test PRIVATE -Wall -Wextra)
find_package(Threads REQUIRED)
target_link_libraries(ring_test PRIVATE Threads::Threads)
add_test(NAME ring_test COMMAND ring_test)

add_executable(shm_test tests/shm_test.cpp src/shm_publisher.cpp src/client_check.cpp)
target_include_directories(shm_test PRIVATE src "${SHARED_DIR}" "${GENERATED_DIR}")
target_compile_definitions(shm_test PRIVATE TEAM_ID="${TEAM_ID}")
target_compile_options(shm_test PRIVATE -Wall -Wextra)
target_link_libraries(shm_test PRIVATE Threads::Threads ${SECURITY} ${COREFOUNDATION})
add_test(NAME shm_test COMMAND shm_test "${SHARED_DIR}/shm_golden.bin")

cmake_minimum_required(VERSION 3.24)

# Cargo.toml is the single place where the version is written down.
file(STRINGS "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" _version REGEX "^version = " LIMIT_COUNT 1)
string(REGEX MATCH "[0-9]+\\.[0-9]+\\.[0-9]+" _version "${_version}")

# Every part has its own compiler, so CMake only conducts.
project(open-hrmonitor VERSION "${_version}" LANGUAGES NONE)

list(APPEND CMAKE_MODULE_PATH "${CMAKE_CURRENT_SOURCE_DIR}/cmake")
include(CTest)
set(CMAKE_INSTALL_BINDIR bin CACHE STRING "Where to install programs, below the prefix")
include(AndroidSdk)

if(NOT CMAKE_BUILD_TYPE)
  set(CMAKE_BUILD_TYPE Release CACHE STRING "Debug or Release" FORCE)
endif()

option(HRM_BUILD_SERVER "Build the server with its dashboard" ON)
option(HRM_BUILD_SIMULATOR "Build the simulated watch" ON)
option(HRM_BUILD_OPENDECK "Build the OpenDeck plugin" ON)
option(HRM_BUILD_ANDROID "Build the Wear OS and phone apps" ${HRM_ANDROID_FOUND})
option(HRM_BUILD_TIZEN "Package the app for Tizen watches" ON)

# Finished products are collected here.
set(HRM_DIST_DIR "${CMAKE_BINARY_DIR}/dist")
file(MAKE_DIRECTORY "${HRM_DIST_DIR}")

include(Rust)
if(HRM_BUILD_SERVER)
  hrm_add_rust_binary(server PACKAGE hrm-server BINARY hrmonitor INSTALL)
endif()
if(HRM_BUILD_SIMULATOR)
  hrm_add_rust_binary(simulator PACKAGE hrm-simulator BINARY hrm-simulator)
endif()
if(HRM_BUILD_OPENDECK)
  add_subdirectory(plugins/opendeck)
endif()
if(HRM_BUILD_ANDROID)
  add_subdirectory(android)
endif()
if(HRM_BUILD_TIZEN)
  add_subdirectory(tizen)
endif()

if(BUILD_TESTING)
  add_test(NAME rust COMMAND "${CARGO}" test --workspace --locked WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}")
endif()

message(STATUS "Open HR Monitor ${PROJECT_VERSION}: server=${HRM_BUILD_SERVER} opendeck=${HRM_BUILD_OPENDECK} "
  "android=${HRM_BUILD_ANDROID} tizen=${HRM_BUILD_TIZEN}")

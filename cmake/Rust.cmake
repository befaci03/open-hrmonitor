find_program(CARGO cargo REQUIRED HINTS "$ENV{HOME}/.cargo/bin" "$ENV{USERPROFILE}/.cargo/bin")
find_program(RUSTC rustc REQUIRED HINTS "$ENV{HOME}/.cargo/bin" "$ENV{USERPROFILE}/.cargo/bin")

execute_process(COMMAND "${RUSTC}" -vV OUTPUT_VARIABLE _rustc_info COMMAND_ERROR_IS_FATAL ANY)
string(REGEX MATCH "host: ([^\n]+)" _ "${_rustc_info}")
set(HRM_RUST_HOST "${CMAKE_MATCH_1}")

if(CMAKE_BUILD_TYPE STREQUAL "Debug")
  set(HRM_CARGO_PROFILE debug)
  set(HRM_CARGO_FLAGS --locked)
else()
  set(HRM_CARGO_PROFILE release)
  set(HRM_CARGO_FLAGS --locked --release)
endif()
set(HRM_CARGO_DIR "${CMAKE_BINARY_DIR}/cargo")

# Cargo tracks changes itself and is quick when there are none, so these targets always run it.
# USES_TERMINAL also keeps Ninja from running several of them at once, which would only make
# them wait for each other's lock.
function(hrm_add_rust_binary target)
  cmake_parse_arguments(ARG "INSTALL" "PACKAGE;BINARY" "" ${ARGN})
  if(HRM_RUST_HOST MATCHES "windows")
    set(suffix ".exe")
  endif()
  set(output "${HRM_CARGO_DIR}/${HRM_CARGO_PROFILE}/${ARG_BINARY}${suffix}")
  add_custom_target(${target} ALL
    COMMAND "${CARGO}" build ${HRM_CARGO_FLAGS} --package ${ARG_PACKAGE} --target-dir "${HRM_CARGO_DIR}"
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${output}" "${HRM_DIST_DIR}/"
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    BYPRODUCTS "${output}" "${HRM_DIST_DIR}/${ARG_BINARY}${suffix}"
    COMMENT "Building ${ARG_BINARY}"
    USES_TERMINAL VERBATIM)
  if(ARG_INSTALL)
    install(PROGRAMS "${output}" DESTINATION "${CMAKE_INSTALL_BINDIR}")
  endif()
endfunction()

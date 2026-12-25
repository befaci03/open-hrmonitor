set(HRM_OPENDECK_TARGETS "${HRM_RUST_HOST}" CACHE STRING
  "Rust targets to include in the plugin, separated by semicolons. Each needs its linker set up.")

set(HRM_OPENDECK_PREBUILT "" CACHE PATH
  "Folder with a finished hrm-opendeck-<target> for each target. Leave it empty to build them.")

set(_id io.github.befaci03.hrmonitor.sdPlugin)
set(_stage "${CMAKE_CURRENT_BINARY_DIR}/stage")
set(_plugin "${_stage}/${_id}")
set(_archive "${HRM_DIST_DIR}/open-hrmonitor.streamDeckPlugin")

set(_paths "")
set(_build "")
set(_copy "")
foreach(target IN LISTS HRM_OPENDECK_TARGETS)
  if(target MATCHES "windows")
    set(suffix ".exe")
  else()
    set(suffix "")
  endif()
  list(APPEND _paths "    \"${target}\": \"bin/hrm-opendeck-${target}${suffix}\"")
  if(HRM_OPENDECK_PREBUILT)
    set(_binary "${HRM_OPENDECK_PREBUILT}/hrm-opendeck-${target}${suffix}")
  else()
    set(_binary "${HRM_CARGO_DIR}/${target}/${HRM_CARGO_PROFILE}/hrm-opendeck${suffix}")
    list(APPEND _build COMMAND "${CARGO}" build ${HRM_CARGO_FLAGS} --package hrm-opendeck
      --target ${target} --target-dir "${HRM_CARGO_DIR}")
  endif()
  list(APPEND _copy COMMAND "${CMAKE_COMMAND}" -E copy "${_binary}"
    "${_plugin}/bin/hrm-opendeck-${target}${suffix}")
endforeach()
list(JOIN _paths ",\n" HRM_CODE_PATHS)
configure_file(assets/manifest.json.in "${CMAKE_CURRENT_BINARY_DIR}/manifest.json" @ONLY)

add_custom_target(opendeck ALL
  ${_build}
  COMMAND "${CMAKE_COMMAND}" -E rm -rf "${_stage}"
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${_plugin}/bin"
  COMMAND "${CMAKE_COMMAND}" -E copy_directory assets/icons "${_plugin}/icons"
  COMMAND "${CMAKE_COMMAND}" -E copy_directory assets/inspector "${_plugin}/inspector"
  COMMAND "${CMAKE_COMMAND}" -E copy "${CMAKE_CURRENT_BINARY_DIR}/manifest.json"
    "${CMAKE_SOURCE_DIR}/LICENSE" assets/archivo-OFL.txt "${_plugin}/"
  ${_copy}
  COMMAND "${CMAKE_COMMAND}" -E chdir "${_stage}"
    "${CMAKE_COMMAND}" -E tar cf "${_archive}" --format=zip "${_id}"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  BYPRODUCTS "${_archive}"
  COMMENT "Building the OpenDeck plugin"
  USES_TERMINAL VERBATIM)

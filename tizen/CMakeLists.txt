# With Tizen Studio installed and a certificate profile set up, this makes a signed package that
# watches accept. Without it you get the plain project folder to import into Tizen Studio.
find_program(HRM_TIZEN_CLI NAMES tizen tizen.bat
  HINTS "$ENV{TIZEN_STUDIO}/tools/ide/bin" "$ENV{HOME}/tizen-studio/tools/ide/bin" "C:/tizen-studio/tools/ide/bin"
  DOC "Command line tool of Tizen Studio")
set(HRM_TIZEN_PROFILE "" CACHE STRING "Certificate profile from Tizen Studio that signs the package")

configure_file(config.xml.in "${CMAKE_CURRENT_BINARY_DIR}/config.xml" @ONLY)
set(_project "${HRM_DIST_DIR}/tizen")

add_custom_target(tizen ALL
  COMMAND "${CMAKE_COMMAND}" -E rm -rf "${_project}"
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${_project}"
  COMMAND "${CMAKE_COMMAND}" -E copy_directory js "${_project}/js"
  COMMAND "${CMAKE_COMMAND}" -E copy_directory css "${_project}/css"
  COMMAND "${CMAKE_COMMAND}" -E copy index.html icon.png "${CMAKE_CURRENT_BINARY_DIR}/config.xml" "${_project}/"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Collecting the Tizen app"
  VERBATIM)

if(HRM_TIZEN_CLI AND HRM_TIZEN_PROFILE)
  add_custom_command(TARGET tizen POST_BUILD
    COMMAND "${HRM_TIZEN_CLI}" build-web -- "${_project}"
    COMMAND "${HRM_TIZEN_CLI}" package -t wgt -s "${HRM_TIZEN_PROFILE}" -o "${HRM_DIST_DIR}" -- "${_project}/.buildResult"
    COMMENT "Signing the Tizen package"
    VERBATIM)
else()
  message(STATUS "Tizen: set HRM_TIZEN_PROFILE (and install Tizen Studio) to get a signed package. See tizen/README.md")
endif()

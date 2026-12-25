if(WIN32)
  set(_gradlew cmd /c gradlew.bat)
else()
  set(_gradlew ./gradlew)
endif()
set(_gradle "${CMAKE_COMMAND}" -E env "ANDROID_HOME=${HRM_ANDROID_SDK}" ${_gradlew} --console=plain)

# Release builds are signed with the debug key unless HRM_KEYSTORE is set. See build.gradle.kts.
add_custom_target(android ALL
  COMMAND ${_gradle} :wear:assembleRelease :mobile:assembleRelease
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    wear/build/outputs/apk/release/wear-release.apk "${HRM_DIST_DIR}/open-hrmonitor-watch.apk"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    mobile/build/outputs/apk/release/mobile-release.apk "${HRM_DIST_DIR}/open-hrmonitor-phone.apk"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  BYPRODUCTS "${HRM_DIST_DIR}/open-hrmonitor-watch.apk" "${HRM_DIST_DIR}/open-hrmonitor-phone.apk"
  COMMENT "Building the Wear OS and phone apps"
  USES_TERMINAL VERBATIM)

if(BUILD_TESTING)
  add_test(NAME android COMMAND ${_gradle} :core:testDebugUnitTest :mobile:testDebugUnitTest WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
endif()

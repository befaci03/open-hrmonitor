# Look for what the Android apps need. Gradle itself comes with the wrapper in android/.
set(HRM_ANDROID_FOUND OFF)
find_path(HRM_ANDROID_SDK platform-tools
  HINTS "$ENV{ANDROID_HOME}" "$ENV{ANDROID_SDK_ROOT}"
  PATHS "$ENV{HOME}/Android/Sdk" "$ENV{HOME}/Library/Android/sdk" "$ENV{LOCALAPPDATA}/Android/Sdk"
  NO_DEFAULT_PATH DOC "Android SDK folder")
find_program(HRM_JAVA java HINTS "$ENV{JAVA_HOME}/bin")
if(HRM_ANDROID_SDK AND HRM_JAVA)
  set(HRM_ANDROID_FOUND ON)
else()
  message(STATUS "Android SDK or Java not found, skipping the Wear OS and phone apps")
endif()

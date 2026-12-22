set(LIB_NAME_BASE oapv)

file(GLOB LIB_INC "../inc/*.h")
file(GLOB_RECURSE LIB_RUST_SRC "*.rs")

find_program(CARGO_EXECUTABLE cargo REQUIRED)

if(CMAKE_BUILD_TYPE STREQUAL "Debug")
  set(CARGO_PROFILE_ARG "")
  set(CARGO_PROFILE_DIR debug)
else()
  set(CARGO_PROFILE_ARG "--release")
  set(CARGO_PROFILE_DIR release)
endif()

if(OAPV_ENABLE_SANITIZERS)
  message(WARNING "OAPV_ENABLE_SANITIZERS applies to the C apps only, not to the Rust library")
endif()

# SOVERSION must keep increasing across releases, so it carries both
# OAPV_VER_APISET and OAPV_VER_MAJOR
if(VERSION_MAJOR GREATER_EQUAL 10)
  message(FATAL_ERROR "OAPV_VER_MAJOR >= 10 needs a new SOVERSION rule")
endif()
math(EXPR LIB_SOVERSION "${VERSION_APISET} * 10 + ${VERSION_MAJOR}")

set(OAPV_RUST_TARGET "" CACHE STRING "Rust target triple for cross-compiling the library; empty for the host")

set(CARGO_TARGET_DIR ${CMAKE_BINARY_DIR}/cargo)
if(OAPV_RUST_TARGET)
  string(TOUPPER "${OAPV_RUST_TARGET}" RUST_TARGET_ENV)
  string(REPLACE "-" "_" RUST_TARGET_ENV "${RUST_TARGET_ENV}")
  set(CARGO_TARGET_ARG --target ${OAPV_RUST_TARGET})
  set(CARGO_LINKER_ENV "CARGO_TARGET_${RUST_TARGET_ENV}_LINKER=${CMAKE_C_COMPILER}")
  set(CARGO_OUT_DIR ${CARGO_TARGET_DIR}/${OAPV_RUST_TARGET}/${CARGO_PROFILE_DIR})
else()
  set(CARGO_TARGET_ARG "")
  set(CARGO_LINKER_ENV "")
  set(CARGO_OUT_DIR ${CARGO_TARGET_DIR}/${CARGO_PROFILE_DIR})
endif()
set(RUST_STATIC_LIB ${CARGO_OUT_DIR}/${CMAKE_STATIC_LIBRARY_PREFIX}${LIB_NAME_BASE}${CMAKE_STATIC_LIBRARY_SUFFIX})
set(RUST_SHARED_LIB ${CARGO_OUT_DIR}/${CMAKE_SHARED_LIBRARY_PREFIX}${LIB_NAME_BASE}${CMAKE_SHARED_LIBRARY_SUFFIX})

if(APPLE)
  set(RUST_SONAME_FLAGS "-C link-arg=-Wl,-install_name,@rpath/lib${LIB_NAME_BASE}.${LIB_SOVERSION}.dylib")
elseif(UNIX)
  set(RUST_SONAME_FLAGS "-C link-arg=-Wl,-soname,lib${LIB_NAME_BASE}.so.${LIB_SOVERSION}")
else()
  set(RUST_SONAME_FLAGS "")
endif()

add_custom_command(
  OUTPUT ${RUST_STATIC_LIB} ${RUST_SHARED_LIB}
  COMMAND ${CMAKE_COMMAND} -E env
          CARGO_TARGET_DIR=${CARGO_TARGET_DIR}
          "RUSTFLAGS=${RUST_SONAME_FLAGS}"
          ${CARGO_LINKER_ENV}
          ${CARGO_EXECUTABLE} build --lib ${CARGO_PROFILE_ARG} ${CARGO_TARGET_ARG}
          --manifest-path ${PROJECT_SOURCE_DIR}/Cargo.toml
  DEPENDS ${LIB_RUST_SRC} ${LIB_INC} ${PROJECT_SOURCE_DIR}/Cargo.toml
  WORKING_DIRECTORY ${PROJECT_SOURCE_DIR}
  COMMENT "Building the Rust oapv library"
  USES_TERMINAL
  VERBATIM)
add_custom_target(oapv_rust ALL DEPENDS ${RUST_STATIC_LIB} ${RUST_SHARED_LIB})

find_package(Threads REQUIRED)

if(OAPV_BUILD_STATIC_LIB)
  add_library(${LIB_NAME_BASE} STATIC IMPORTED GLOBAL)
  set_target_properties(${LIB_NAME_BASE} PROPERTIES
    IMPORTED_LOCATION ${RUST_STATIC_LIB}
    INTERFACE_COMPILE_DEFINITIONS OAPV_STATIC_DEFINE
    INTERFACE_LINK_LIBRARIES "Threads::Threads;${CMAKE_DL_LIBS};m")
  if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    set_property(TARGET ${LIB_NAME_BASE} APPEND PROPERTY INTERFACE_LINK_LIBRARIES "gcc_s;rt;util")
  endif()
  add_dependencies(${LIB_NAME_BASE} oapv_rust)
endif()

if(OAPV_BUILD_SHARED_LIB)
  set(RUST_SHARED_LIB_VERSIONED ${CMAKE_BINARY_DIR}/lib/lib${LIB_NAME_BASE}.so.${LIB_SOVERSION}.${VERSION_MINOR}.${VERSION_PATCH})
  if(UNIX AND NOT APPLE)
    # lay the library out like a CMake shared library target
    add_custom_command(
      TARGET oapv_rust POST_BUILD
      COMMAND ${CMAKE_COMMAND} -E make_directory ${CMAKE_BINARY_DIR}/lib
      COMMAND ${CMAKE_COMMAND} -E copy ${RUST_SHARED_LIB} ${RUST_SHARED_LIB_VERSIONED}
      COMMAND ${CMAKE_COMMAND} -E create_symlink lib${LIB_NAME_BASE}.so.${LIB_SOVERSION}.${VERSION_MINOR}.${VERSION_PATCH}
              ${CMAKE_BINARY_DIR}/lib/lib${LIB_NAME_BASE}.so.${LIB_SOVERSION}
      COMMAND ${CMAKE_COMMAND} -E create_symlink lib${LIB_NAME_BASE}.so.${LIB_SOVERSION}
              ${CMAKE_BINARY_DIR}/lib/lib${LIB_NAME_BASE}.so
      VERBATIM)
    set(RUST_SHARED_LIB_LINK ${RUST_SHARED_LIB_VERSIONED})
  else()
    set(RUST_SHARED_LIB_LINK ${RUST_SHARED_LIB})
  endif()

  add_library(${LIB_NAME_BASE}_dynamic SHARED IMPORTED GLOBAL)
  set_target_properties(${LIB_NAME_BASE}_dynamic PROPERTIES
    IMPORTED_LOCATION ${RUST_SHARED_LIB_LINK}
    IMPORTED_SONAME lib${LIB_NAME_BASE}.so.${LIB_SOVERSION})
  add_dependencies(${LIB_NAME_BASE}_dynamic oapv_rust)

  include(GenerateExportHeader)
  generate_export_header(${LIB_NAME_BASE}_dynamic
                         BASE_NAME OAPV
                         EXPORT_FILE_NAME ${CMAKE_BINARY_DIR}/include/oapv/oapv_exports.h)
endif()

# Install rules
include(GNUInstallDirs)

if(OAPV_BUILD_STATIC_LIB)
  install(FILES ${RUST_STATIC_LIB} COMPONENT Development DESTINATION ${CMAKE_INSTALL_LIBDIR})
endif()

if(OAPV_BUILD_SHARED_LIB)
  if(UNIX AND NOT APPLE)
    install(FILES ${RUST_SHARED_LIB_VERSIONED} COMPONENT Libraries DESTINATION ${CMAKE_INSTALL_LIBDIR})
    install(FILES ${CMAKE_BINARY_DIR}/lib/lib${LIB_NAME_BASE}.so.${LIB_SOVERSION}
            COMPONENT Libraries DESTINATION ${CMAKE_INSTALL_LIBDIR})
    install(FILES ${CMAKE_BINARY_DIR}/lib/lib${LIB_NAME_BASE}.so
            COMPONENT Development DESTINATION ${CMAKE_INSTALL_LIBDIR})
  else()
    install(FILES ${RUST_SHARED_LIB} COMPONENT Libraries DESTINATION ${CMAKE_INSTALL_LIBDIR})
  endif()
  install(FILES ${CMAKE_BINARY_DIR}/include/oapv/oapv_exports.h
          COMPONENT Development DESTINATION ${CMAKE_INSTALL_INCLUDEDIR}/${LIB_NAME_BASE})
endif()

install(FILES ${LIB_INC} COMPONENT Development DESTINATION ${CMAKE_INSTALL_INCLUDEDIR}/${LIB_NAME_BASE})

if(NOT MSVC)
  if(OAPV_BUILD_SHARED_LIB)
    set(EXTRA_CFLAGS "")
    set(EXTRA_CFLAGS_PRIVATE "-DOAPV_STATIC_DEFINE")
  else()
    set(EXTRA_CFLAGS "-DOAPV_STATIC_DEFINE")
    set(EXTRA_CFLAGS_PRIVATE "")
  endif()
  if(NOT WIN32)
    set(EXTRA_CFLAGS_PRIVATE "${EXTRA_CFLAGS_PRIVATE} -pthread")
  endif()
  configure_file(
    "${CMAKE_SOURCE_DIR}/pkgconfig/${LIB_NAME_BASE}.pc.in"
    "${CMAKE_BINARY_DIR}/${LIB_NAME_BASE}.pc" @ONLY)

  install(FILES
    "${CMAKE_BINARY_DIR}/${LIB_NAME_BASE}.pc" DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig
  )
endif()

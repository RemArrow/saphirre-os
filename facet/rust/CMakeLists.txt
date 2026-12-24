# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later

# Builds the Rust side with cargo, as one static library, and offers it as the target "facet".
find_program(CARGO cargo REQUIRED)

set(facet_library ${CMAKE_CURRENT_BINARY_DIR}/release/libfacet.a)
file(GLOB_RECURSE facet_sources CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/*.rs ${CMAKE_CURRENT_SOURCE_DIR}/*Cargo.toml)

add_custom_command(
    OUTPUT ${facet_library}
    COMMAND ${CMAKE_COMMAND} -E env CARGO_TARGET_DIR=${CMAKE_CURRENT_BINARY_DIR} ${CARGO} build --release --locked --offline --quiet --package facet
    WORKING_DIRECTORY ${CMAKE_CURRENT_SOURCE_DIR}
    DEPENDS ${facet_sources} ${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock
    COMMENT "Building the Rust library"
    VERBATIM
)
add_custom_target(facet_cargo DEPENDS ${facet_library})

add_library(facet STATIC IMPORTED GLOBAL)
set_target_properties(facet PROPERTIES
    IMPORTED_LOCATION ${facet_library}
    INTERFACE_INCLUDE_DIRECTORIES ${CMAKE_CURRENT_SOURCE_DIR}/ffi/include
)
add_dependencies(facet facet_cargo)

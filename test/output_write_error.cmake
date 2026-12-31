# /dev/full opens successfully but fails writes, including buffered writes at close.
function(expect_write_error expected)
    execute_process(COMMAND ${ARGN}
        RESULT_VARIABLE status OUTPUT_VARIABLE output ERROR_VARIABLE error)
    if(NOT status MATCHES "^[1-9][0-9]*$" OR NOT "${output}${error}" MATCHES "${expected}")
        message(SEND_ERROR "Expected '${expected}' and a nonzero exit, got ${status}: ${output}${error}")
    endif()
endfunction()

# Reconstructed images require a recognized extension.
string(RANDOM LENGTH 12 name)
foreach(ext yuv y4m)
    execute_process(COMMAND "${CMAKE_COMMAND}" -E create_symlink /dev/full "${name}.${ext}"
        RESULT_VARIABLE status)
    if(NOT status EQUAL 0)
        message(FATAL_ERROR "Could not link ${name}.${ext} to /dev/full")
    endif()
endforeach()

expect_write_error("cannot write bitstream" "${ENC}" -i "${INPUT}" --max-au 1 -o /dev/full)
expect_write_error("cannot write reconstructed video" "${ENC}" -i "${INPUT}" --max-au 1 -r "${name}.yuv")
expect_write_error("cannot write Y4M header" "${ENC}" -i "${INPUT}" --max-au 1 -r "${name}.y4m")
file(REMOVE "${name}.yuv" "${name}.y4m")

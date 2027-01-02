# The input sequence carries F25:1. Check the reconstructed stream itself.
set(recon "recon_rate.y4m")
file(REMOVE "${recon}")
execute_process(COMMAND "${ENCODER}" -i "${INPUT}" --max-au 1 -r "${recon}"
                RESULT_VARIABLE result)
if(NOT result STREQUAL "0")
    message(FATAL_ERROR "Encoding failed: ${result}")
endif()
file(STRINGS "${recon}" header LIMIT_COUNT 1 LIMIT_INPUT 80)
file(REMOVE "${recon}")
if(NOT header MATCHES "^YUV4MPEG2 .* F25:1 ")
    message(FATAL_ERROR "Expected a 25 fps reconstruction, got: ${header}")
endif()

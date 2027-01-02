# Place a distinct frame between two identical frames. Seeking one access
# unit must encode the middle frame, just as if it were the entire input.
string(ASCII 1 outer)
string(ASCII 2 middle)
foreach(i RANGE 1 14) # 64 x 64, 4:2:2, two bytes per sample
    set(outer "${outer}${outer}")
    set(middle "${middle}${middle}")
endforeach()
file(WRITE seek_0.yuv "${middle}")
file(WRITE seek_1.yuv "${outer}${middle}${outer}")

foreach(n 0 1)
    file(REMOVE seek_${n}.apv)
    execute_process(COMMAND "${ENCODER}" -i seek_${n}.yuv -w 64 -h 64 -z 25
                    -d 10 --input-csp 2 --seek ${n} --max-au 1 -o seek_${n}.apv
                    RESULT_VARIABLE result)
    file(READ seek_${n}.apv prefix LIMIT 1 HEX)
    if(NOT result STREQUAL "0" OR prefix STREQUAL "")
        message(FATAL_ERROR "No successful encode with --seek ${n}")
    endif()
    file(SHA256 seek_${n}.apv hash_${n})
endforeach()

if(NOT hash_0 STREQUAL hash_1)
    message(FATAL_ERROR "--seek 1 did not encode the second frame")
endif()

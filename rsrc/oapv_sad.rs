/*
 * Copyright (c) 2026 Samsung Electronics Co., Ltd.
 * All Rights Reserved.
 *
 * Redistribution and use in source and binary forms, with or without
 * modification, are permitted provided that the following conditions are met:
 *
 * - Redistributions of source code must retain the above copyright notice,
 *   this list of conditions and the following disclaimer.
 *
 * - Redistributions in binary form must reproduce the above copyright notice,
 *   this list of conditions and the following disclaimer in the documentation
 *   and/or other materials provided with the distribution.
 *
 * - Neither the name of the copyright owner, nor the names of its contributors
 *   may be used to endorse or promote products derived from this software
 *   without specific prior written permission.
 *
 * THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
 * AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
 * IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
 * ARE DISCLAIMED.IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE
 * LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
 * CONSEQUENTIAL DAMAGES(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
 * SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
 * INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
 * CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
 * ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
 * POSSIBILITY OF SUCH DAMAGE.
 */

use core::ffi::{c_int, c_void};

use crate::oapv_def::*;

pub unsafe fn oapv_ssd_16b(w: c_int, h: c_int, src1: *mut c_void, src2: *mut c_void, s_src1: c_int, s_src2: c_int) -> s64 {
    let mut s1 = src1 as *const s16;
    let mut s2 = src2 as *const s16;
    let mut ssd: s64 = 0;
    for _ in 0..h {
        for j in 0..w as usize {
            let diff = *s1.add(j) as i32 - *s2.add(j) as i32;
            ssd = ssd.wrapping_add(diff.wrapping_mul(diff) as s64);
        }
        s1 = s1.offset(s_src1 as isize);
        s2 = s2.offset(s_src2 as isize);
    }
    ssd
}

pub unsafe fn oapv_dc_removed_had8x8(org: *mut pel, s_org: c_int) -> c_int {
    let mut sub = [0i32; 64];
    let mut interm1 = [[0i32; 8]; 8];
    let mut interm2 = [[0i32; 8]; 8];
    let mut interm3 = [[0i32; 8]; 8];
    let mut orgn = org as *const pel;
    for k in (0..64).step_by(8) {
        for i in 0..8 {
            sub[k + i] = *orgn.add(i) as i32;
        }
        orgn = orgn.offset(s_org as isize);
    }

    for j in 0..8 {
        let jj = j << 3;
        interm2[j][0] = sub[jj] + sub[jj + 4];
        interm2[j][1] = sub[jj + 1] + sub[jj + 5];
        interm2[j][2] = sub[jj + 2] + sub[jj + 6];
        interm2[j][3] = sub[jj + 3] + sub[jj + 7];
        interm2[j][4] = sub[jj] - sub[jj + 4];
        interm2[j][5] = sub[jj + 1] - sub[jj + 5];
        interm2[j][6] = sub[jj + 2] - sub[jj + 6];
        interm2[j][7] = sub[jj + 3] - sub[jj + 7];

        interm1[j][0] = interm2[j][0] + interm2[j][2];
        interm1[j][1] = interm2[j][1] + interm2[j][3];
        interm1[j][2] = interm2[j][0] - interm2[j][2];
        interm1[j][3] = interm2[j][1] - interm2[j][3];
        interm1[j][4] = interm2[j][4] + interm2[j][6];
        interm1[j][5] = interm2[j][5] + interm2[j][7];
        interm1[j][6] = interm2[j][4] - interm2[j][6];
        interm1[j][7] = interm2[j][5] - interm2[j][7];

        interm2[j][0] = interm1[j][0] + interm1[j][1];
        interm2[j][1] = interm1[j][0] - interm1[j][1];
        interm2[j][2] = interm1[j][2] + interm1[j][3];
        interm2[j][3] = interm1[j][2] - interm1[j][3];
        interm2[j][4] = interm1[j][4] + interm1[j][5];
        interm2[j][5] = interm1[j][4] - interm1[j][5];
        interm2[j][6] = interm1[j][6] + interm1[j][7];
        interm2[j][7] = interm1[j][6] - interm1[j][7];
    }

    for i in 0..8 {
        interm3[0][i] = interm2[0][i] + interm2[4][i];
        interm3[1][i] = interm2[1][i] + interm2[5][i];
        interm3[2][i] = interm2[2][i] + interm2[6][i];
        interm3[3][i] = interm2[3][i] + interm2[7][i];
        interm3[4][i] = interm2[0][i] - interm2[4][i];
        interm3[5][i] = interm2[1][i] - interm2[5][i];
        interm3[6][i] = interm2[2][i] - interm2[6][i];
        interm3[7][i] = interm2[3][i] - interm2[7][i];

        interm1[0][i] = interm3[0][i] + interm3[2][i];
        interm1[1][i] = interm3[1][i] + interm3[3][i];
        interm1[2][i] = interm3[0][i] - interm3[2][i];
        interm1[3][i] = interm3[1][i] - interm3[3][i];
        interm1[4][i] = interm3[4][i] + interm3[6][i];
        interm1[5][i] = interm3[5][i] + interm3[7][i];
        interm1[6][i] = interm3[4][i] - interm3[6][i];
        interm1[7][i] = interm3[5][i] - interm3[7][i];

        interm2[0][i] = (interm1[0][i] + interm1[1][i]).abs();
        interm2[1][i] = (interm1[0][i] - interm1[1][i]).abs();
        interm2[2][i] = (interm1[2][i] + interm1[3][i]).abs();
        interm2[3][i] = (interm1[2][i] - interm1[3][i]).abs();
        interm2[4][i] = (interm1[4][i] + interm1[5][i]).abs();
        interm2[5][i] = (interm1[4][i] - interm1[5][i]).abs();
        interm2[6][i] = (interm1[6][i] + interm1[7][i]).abs();
        interm2[7][i] = (interm1[6][i] - interm1[7][i]).abs();
    }

    let mut satd = 0i32;
    for j in 1..8 {
        satd += interm2[0][j];
    }
    for row in interm2.iter().skip(1) {
        for v in row {
            satd += v;
        }
    }
    (satd + 2) >> 2
}

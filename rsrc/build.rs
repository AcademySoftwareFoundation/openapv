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

// takes the version numbers from inc/oapv.h, the only place they are set

use std::{env, fs, path::Path};

fn main() {
    let header = Path::new(env!("CARGO_MANIFEST_DIR")).join("inc/oapv.h");
    println!("cargo:rerun-if-changed={}", header.display());
    let text = fs::read_to_string(&header).expect("cannot read inc/oapv.h");

    let ver = |name: &str| -> u32 {
        let line = text
            .lines()
            .find(|l| l.split_whitespace().take(2).eq(["#define", name]))
            .unwrap_or_else(|| panic!("{name} not found in inc/oapv.h"));
        let val = line.split_whitespace().nth(2).unwrap().trim_matches(|c| c == '(' || c == ')');
        val.parse().unwrap_or_else(|_| panic!("{name} is not a number in inc/oapv.h"))
    };
    let (a, m, n, p) = (ver("OAPV_VER_APISET"), ver("OAPV_VER_MAJOR"), ver("OAPV_VER_MINOR"), ver("OAPV_VER_PATCH"));

    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("oapv_version.rs");
    fs::write(
        out,
        format!(
            "pub const OAPV_VER_APISET: u32 = {a};\n\
             pub const OAPV_VER_MAJOR: u32 = {m};\n\
             pub const OAPV_VER_MINOR: u32 = {n};\n\
             pub const OAPV_VER_PATCH: u32 = {p};\n\
             static OAPV_VERSION_STRING: &[u8] = b\"{a}.{m}.{n}.{p}\\0\";\n"
        ),
    )
    .unwrap();
}

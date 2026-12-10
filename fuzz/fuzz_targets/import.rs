#![no_main]
//! The whole import (parse, mesh checks, recognition, design JSON) on arbitrary bytes: it may
//! fail with an error, but never panic. Read as binary STL, which turns any 84+ bytes into
//! triangles, so most inputs reach recognition.

use revmesh_core::{ImportOptions, import};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = import(data, "part.stl", &ImportOptions::default());
});

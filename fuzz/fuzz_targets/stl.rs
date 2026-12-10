#![no_main]
//! The STL reader on arbitrary bytes: never panics, streamed and in-memory reads agree.

libfuzzer_sys::fuzz_target!(|data: &[u8]| revmesh_fuzz::parse_whole_and_streamed(data, "part.stl"));

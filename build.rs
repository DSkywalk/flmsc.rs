//! Builds LAME, the MP3 encoder that compresses the downloads. It is the same copy as in Android.

use std::fs;

/// Folder with the C sources.
const SOURCES: &str = "lame/libmp3lame";

/// Compiles every source file into the program.
fn main() {
    println!("cargo:rerun-if-changed=lame");
    let files = fs::read_dir(SOURCES).expect("the folder lame is missing");
    let files = files.filter_map(|file| Some(file.ok()?.path()));
    let mut build = cc::Build::new();
    build
        .files(files.filter(|path| path.extension().is_some_and(|extension| extension == "c")))
        .include("lame/include")
        .include(SOURCES)
        .define("ieee754_float32_t", "float")
        // It takes a while to encode a song: always with the best speed.
        .opt_level(3)
        .debug(false)
        .warnings(false)
        .flag_if_supported("-w");
    for name in ["STDINT_H", "INTTYPES_H", "ERRNO_H", "FCNTL_H", "LIMITS_H"] {
        build.define(&format!("HAVE_{name}"), None);
    }
    build
        .define("STDC_HEADERS", None)
        .define("NDEBUG", None)
        .compile("mp3lame");
}

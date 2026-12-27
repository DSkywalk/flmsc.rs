//! Builds LAME, the MP3 encoder that compresses the downloads, the same copy as in Android; and puts
//! the icon in the program of Windows.

use std::{env, fs};

/// Folder with the C sources.
const SOURCES: &str = "lame/libmp3lame";

/// Prepares what the program needs.
fn main() {
    build_lame();
    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "windows") {
        add_icon();
    }
}

/// Adds the icon and the name that Windows shows.
fn add_icon() {
    println!("cargo:rerun-if-changed=packaging/fl-music.ico");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("packaging/fl-music.ico");
    resource.set("ProductName", "FL.music").set("FileDescription", "FL.music");
    resource.compile().expect("the icon can't be added");
}

/// Compiles every source file of LAME into the program.
fn build_lame() {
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

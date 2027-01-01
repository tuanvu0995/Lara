//! Compiles the system's drawing library (the App SDK's gui/) for
//! the machine the browser runs on. Only the C compiler and `ar` are called, so there is no build crate.

use std::env;
use std::process::Command;

/// The root of MeoOS, which carries Lara at lara/, seen from this crate.
const ROOT: &str = "../../..";
/// The MeoOS App SDK, MeoOS's submodule `sdk`: what apps link and include.
const SDK: &str = "../../../sdk";
const DRAWING: [&str; 3] = ["gui/gfx.c", "gui/gfx_fontdata.c", "gui/icons12.c"];
/// What the library wants beside them, our own.
const TABLES: &str = "src/scaled_fonts.c";

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("cannot run {command:?}: {error}"));
    assert!(status.success(), "failed: {command:?}");
}

fn main() {
    let output = env::var("OUT_DIR").expect("OUT_DIR");

    // For SenOS the library is built by the bare-metal cross compiler: its ELF objects link into the Linux
    // program, and the host's compiler would make objects of the host.
    let senos = env::var_os("CARGO_FEATURE_SENOS").is_some();
    let tool = |name: &str, host: &str, cross: &str| {
        env::var(name).unwrap_or_else(|_| if senos { cross } else { host }.into())
    };
    // tools/browser-senos.sh names the cross compiler of the architecture in CC and AR
    let compiler = tool("CC", "cc", "aarch64-elf-gcc");
    let cross_flags: &[&str] = if senos {
        &[
            "-ffreestanding",
            "-fno-stack-protector",
            // The cross compiler brings no C library: the headers for third-party code of the tree serve.
            "-isystem",
            "../../../sdk/include/libc",
        ]
    } else {
        &[]
    };
    let objects: Vec<String> = DRAWING
        .iter()
        .map(|source| format!("{SDK}/{source}"))
        .chain([TABLES.to_owned()])
        .map(|path| {
            println!("cargo:rerun-if-changed={path}");
            let name = path.rsplit('/').next().expect("a file name");
            let object = format!("{output}/{name}.o");
            run(Command::new(&compiler)
                .args([
                    "-std=gnu11",
                    "-O2",
                    "-Wall",
                    "-Wextra",
                    "-fPIC",
                    "-c",
                    &path,
                    "-o",
                    &object,
                ])
                .args(cross_flags)
                // gui/gfx.c includes kernel.h only for the standard types: the host tests' stand-in serves.
                .arg(format!("-I{ROOT}/tests/host/stub"))
                .arg(format!("-I{SDK}/include")));
            object
        })
        .collect();
    run(Command::new(tool("AR", "ar", "aarch64-elf-ar"))
        .arg("rcs")
        .arg(format!("{output}/libsenos_gfx.a"))
        .args(&objects));
    println!("cargo:rustc-link-search=native={output}");
    println!("cargo:rustc-link-lib=static=senos_gfx");
    if !senos {
        println!("cargo:rustc-link-lib=dylib=X11");
    }
}

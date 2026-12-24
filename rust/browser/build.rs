//! Generates the hub messages from Ladybird's source and compiles the system's drawing library (gui/) for
//! the machine the browser runs on. Only the C compiler and `ar` are called, so there is no build crate.

use std::env;
use std::process::Command;

const LADYBIRD_SOURCE: &str = "../ladybird-source";
/// The repository root, seen from this crate.
const ROOT: &str = "../..";
const DRAWING: [&str; 3] = ["gui/gfx.c", "gui/gfx_fontdata.c", "gui/icons12.c"];

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("cannot run {command:?}: {error}"));
    assert!(status.success(), "failed: {command:?}");
}

fn main() {
    let output = env::var("OUT_DIR").expect("OUT_DIR");

    println!("cargo:rerun-if-changed=gen_bindings.py");
    println!("cargo:rerun-if-changed={LADYBIRD_SOURCE}/Services/Hub");
    run(Command::new("python3").args(["-B", "gen_bindings.py", LADYBIRD_SOURCE, &output]));

    let compiler = env::var("CC").unwrap_or_else(|_| "cc".into());
    let objects: Vec<String> = DRAWING
        .iter()
        .map(|source| {
            let path = format!("{ROOT}/{source}");
            println!("cargo:rerun-if-changed={path}");
            let name = source.rsplit('/').next().expect("a file name");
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
                // gui/gfx.c includes kernel.h only for the standard types: the host tests' stand-in serves.
                .arg(format!("-I{ROOT}/tests/host/stub"))
                .arg(format!("-I{ROOT}/include")));
            object
        })
        .collect();
    run(Command::new("ar")
        .arg("rcs")
        .arg(format!("{output}/libsenos_gfx.a"))
        .args(&objects));
    println!("cargo:rustc-link-search=native={output}");
    println!("cargo:rustc-link-lib=static=senos_gfx");
    println!("cargo:rustc-link-lib=dylib=X11");
}

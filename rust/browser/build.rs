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

    // For SenOS the library is built by the bare-metal cross compiler: its ELF objects link into the Linux
    // program, and the host's compiler would make objects of the host.
    let senos = env::var_os("CARGO_FEATURE_SENOS").is_some();
    let tool = |name: &str, host: &str, cross: &str| {
        env::var(name).unwrap_or_else(|_| if senos { cross } else { host }.into())
    };
    let compiler = tool("CC", "cc", "aarch64-elf-gcc");
    let cross_flags: &[&str] = if senos {
        &[
            "-ffreestanding",
            "-fno-stack-protector",
            // The cross compiler brings no C library: the headers for third-party code of the tree serve.
            "-isystem",
            "../../include/libc",
        ]
    } else {
        &[]
    };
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
                .args(cross_flags)
                // gui/gfx.c includes kernel.h only for the standard types: the host tests' stand-in serves.
                .arg(format!("-I{ROOT}/tests/host/stub"))
                .arg(format!("-I{ROOT}/include")));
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

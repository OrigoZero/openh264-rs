fn main() {
    #[cfg(feature = "source")]
    source_build::compile();
}

#[cfg(feature = "source")]
mod source_build {
    extern crate core;

    use cc::Build;
    use std::path::Path;
    use walkdir::WalkDir;

    /// Finds all files with an extension, ignoring some.
    ///
    /// TODO: If this gets more complicated, we might want to inline the list of files available in meson.
    fn glob_import<P: AsRef<Path>>(root: P, extenstion: &str, exclude: &str) -> Vec<String> {
        WalkDir::new(root)
            .into_iter()
            .map(|x| x.unwrap())
            .filter(|x| x.path().to_str().unwrap().ends_with(extenstion))
            .map(|x| x.path().to_str().unwrap().to_string())
            .filter(|x| !x.contains(exclude))
            .collect()
    }

    #[derive(Debug, Copy, Clone)]
    enum TargetFamily {
        Unix,
        Windows,
        Wasm,
    }
    #[derive(Debug, Copy, Clone)]
    enum TargetOs {
        Windows,
        Macos,
        Ios,
        Linux,
        Android,
        Freebsd,
        Dragonfly,
        Openbsd,
        Netbsd,
    }
    #[derive(Debug, Copy, Clone)]
    enum TargetArch {
        X86,
        X86_64,
        Arm,
        Aarch64,
        Mips,
        Powerpc,
        Powerpc64,
        Riscv64,
        S390x,
        Wasm32,
    }
    #[derive(Debug, Copy, Clone)]
    enum TargetEnv {
        NoEnv,
        Gnu,
        Msvc,
        Musl,
        Sim,
        Sgx,
    }

    #[derive(Debug, Copy, Clone)]
    struct Target {
        family: TargetFamily,
        os: TargetOs,
        arch: TargetArch,
        env: TargetEnv,
    }

    impl Target {
        fn from_env() -> Self {
            let family = std::env::var("CARGO_CFG_TARGET_FAMILY").unwrap();
            let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
            let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
            let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap();

            let family = match family.as_str() {
                "unix" => TargetFamily::Unix,
                "windows" => TargetFamily::Windows,
                "wasm" => TargetFamily::Wasm,
                _ => panic!("Unknown target family: {family}"),
            };
            let os = match os.as_str() {
                "windows" => TargetOs::Windows,
                "macos" => TargetOs::Macos,
                "ios" => TargetOs::Ios,
                "linux" => TargetOs::Linux,
                "android" => TargetOs::Android,
                "freebsd" => TargetOs::Freebsd,
                "dragonfly" => TargetOs::Dragonfly,
                "openbsd" => TargetOs::Openbsd,
                "netbsd" => TargetOs::Netbsd,
                _ => panic!("Unknown target os: {os}"),
            };
            let arch = match arch.as_str() {
                "x86" => TargetArch::X86,
                "x86_64" => TargetArch::X86_64,
                "arm" => TargetArch::Arm,
                "aarch64" => TargetArch::Aarch64,
                "mips" => TargetArch::Mips,
                "powerpc" => TargetArch::Powerpc,
                "powerpc64" => TargetArch::Powerpc64,
                "riscv64" => TargetArch::Riscv64,
                "s390x" => TargetArch::S390x,
                "wasm32" => TargetArch::Wasm32,
                _ => panic!("Unknown target arch: {arch}"),
            };
            let env = match env.as_str() {
                "" => TargetEnv::NoEnv,
                "gnu" => TargetEnv::Gnu,
                "msvc" => TargetEnv::Msvc,
                "musl" => TargetEnv::Musl,
                "sim" => TargetEnv::Sim,
                "sgx" => TargetEnv::Sgx,
                _ => panic!("Unknown target env: {env}"),
            };

            Self { family, os, arch, env }
        }
    }

    /// The digest of every NASM source, as `scripts/assemble_x86.py` states it in `assembled/SOURCES`:
    /// 64-bit FNV-1a over each source's path under `upstream/codec` and its bytes, in path order, carriage
    /// returns left out.
    fn nasm_source_digest() -> String {
        let root = "upstream/codec";
        let mut names: Vec<String> = glob_import(root, ".asm", "\0")
            .iter()
            .map(|x| x[root.len() + 1..].replace('\\', "/"))
            .collect();
        names.sort();

        let mut value = 0xcbf2_9ce4_8422_2325_u64;
        for name in names {
            let content = std::fs::read(Path::new(root).join(&name)).unwrap();
            let content = content.iter().filter(|x| **x != b'\r');
            for byte in name.as_bytes().iter().chain(&[0]).chain(content).chain(&[0]) {
                value = (value ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        format!("{value:016x}")
    }

    /// Adds the assembled x86 vector code of a sub-library to its build.
    ///
    /// The objects are in the repository, assembled from the NASM sources under `upstream/` by
    /// `scripts/assemble_x86.py`, so no host needs an assembler. A target they do not fit ends the build:
    /// the codec would otherwise run its plain C++ with nothing saying so.
    fn add_x86_vector_code(target: &Target, cc_build: &mut Build, name: &str) {
        let format = match (target.arch, target.family, target.os) {
            (TargetArch::X86_64, _, TargetOs::Windows) => "win64",
            (TargetArch::X86_64, _, TargetOs::Macos | TargetOs::Ios) => "macho64",
            (TargetArch::X86_64, TargetFamily::Unix, _) => "elf64",
            (TargetArch::X86 | TargetArch::X86_64, _, _) => panic!(
                "OpenH264's vector code is assembled for x86-64 Linux, Android, BSD, macOS and Windows, and {target:?} is \
                 none of them. Add its object format to scripts/assemble_x86.py and to this match."
            ),
            _ => return,
        };

        let stated = std::fs::read_to_string("assembled/SOURCES").expect("assembled/SOURCES states the assembled sources");
        let digest = nasm_source_digest();
        assert_eq!(
            stated.trim(),
            digest,
            "the objects in openh264-sys2/assembled were made from other sources than the .asm files under \
             openh264-sys2/upstream. Run scripts/assemble_x86.py and commit what it writes."
        );

        let objects = glob_import(format!("assembled/{format}/{name}"), ".o", "\0");
        assert!(!objects.is_empty(), "assembled/{format}/{name} holds no object");
        cc_build.objects(objects);
        // The function tables of the C++ sources reach the vector code through these.
        cc_build.define("X86_ASM", None);
        cc_build.define("HAVE_AVX2", None);
    }

    /// Builds an OpenH264 sub-library and adds it to the project.
    fn compile_and_add_openh264_static_lib(target: &Target, name: &str, root: &str, suffix: &str, includes: &[&str]) {
        let mut cc_build = cc::Build::new();

        add_x86_vector_code(target, &mut cc_build, name);

        cc_build
            .include("upstream/codec/api/wels/")
            .include("upstream/codec/common/inc/")
            .cpp(true)
            .warnings(false)
            .files(glob_import(root, ".cpp", "DllEntry.cpp")) // Otherwise fails when compiling on Linux
            .pic(true)
            // Upstream sets these two and if we don't we get segmentation faults on Linux and MacOS ... Happy times.
            .flag_if_supported("-fno-strict-aliasing")
            .flag_if_supported("-fembed-bitcode")
            .flag_if_supported("-fno-common")
            .flag_if_supported("-undefined dynamic_lookup");

        // disable stack protectors on mingw:
        // (seems to be the way to go https://github.com/rdp/ffmpeg-windows-build-helpers/issues/380)

        if !matches!(target.os, TargetOs::Windows) || !matches!(target.env, TargetEnv::Gnu) {
            cc_build.flag_if_supported("-fstack-protector-all");
        }

        // cl.exe cannot assemble the NEON sources.
        assert!(
            !matches!((target.os, target.arch), (TargetOs::Windows, TargetArch::Arm | TargetArch::Aarch64)),
            "OpenH264's NEON sources (.S) are not assembled for Windows by this build, and the codec would run \
             its plain C++ with nothing saying so. {target:?}"
        );
        if !matches!(target.os, TargetOs::Windows) {
            match target.arch {
                TargetArch::Arm => {
                    cc_build.define("HAVE_NEON", None);
                    cc_build.include("upstream/codec/common/arm");
                    cc_build.files(glob_import(
                        Path::new(root).join(suffix).join("arm"),
                        ".S",
                        "arm_arch_common_macro.S",
                    ));
                }
                TargetArch::Aarch64 => {
                    cc_build.define("HAVE_NEON_AARCH64", None);
                    cc_build.include("upstream/codec/common/arm64");
                    cc_build.files(glob_import(
                        Path::new(root).join(suffix).join("arm64"),
                        ".S",
                        "arm_arch64_common_macro.S",
                    ));
                }
                _ => {}
            }
        }

        for include in includes {
            cc_build.include(include);
        }

        cc_build.compile(format!("openh264_{name}").as_str());

        println!("cargo:rustc-link-lib=static=openh264_{name}");
    }

    pub fn compile() {
        // `cc` names the environment it reads, and from the first such line on cargo watches what is named alone.
        for source in ["build.rs", "upstream", "assembled"] {
            println!("cargo:rerun-if-changed={source}");
        }

        let target = Target::from_env();

        compile_and_add_openh264_static_lib(&target, "common", "upstream/codec/common", ".", &[]);

        compile_and_add_openh264_static_lib(
            &target,
            "processing",
            "upstream/codec/processing",
            "src",
            &[
                "upstream/codec/processing/src/common/",
                "upstream/codec/processing/interface/",
            ],
        );

        // #[cfg(feature = "decoder")]
        compile_and_add_openh264_static_lib(
            &target,
            "decoder",
            "upstream/codec/decoder",
            "core",
            &["upstream/codec/decoder/core/inc/", "upstream/codec/decoder/plus/inc/"],
        );

        // #[cfg(feature = "encoder")]
        compile_and_add_openh264_static_lib(
            &target,
            "encoder",
            "upstream/codec/encoder",
            "core",
            &[
                "upstream/codec/encoder/core/inc/",
                "upstream/codec/encoder/plus/inc/",
                "upstream/codec/processing/interface/",
            ],
        );
    }
}

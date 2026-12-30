//! The built-in codec runs its vector code on every CPU this crate is built for.

#[test]
#[cfg(feature = "source")]
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
fn the_codec_runs_its_vector_code() {
    let paths = openh264_sys2::vector_paths();

    #[cfg(target_arch = "aarch64")]
    assert_eq!(paths, ["neon"]);

    #[cfg(target_arch = "x86_64")]
    {
        assert!(paths.contains(&"sse2"), "{paths:?}");
        assert_eq!(paths.contains(&"ssse3"), is_x86_feature_detected!("ssse3"), "{paths:?}");
        assert_eq!(paths.contains(&"sse4.1"), is_x86_feature_detected!("sse4.1"), "{paths:?}");
        assert_eq!(paths.contains(&"avx2"), is_x86_feature_detected!("avx2"), "{paths:?}");
    }
}

// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

#[rustversion::nightly]
#[test]
fn macro_expansions() {
    let (mode, args): (_, &[&str]) = match (cfg!(feature = "kernel_mode"), cfg!(feature = "ifr")) {
        (false, false) => ("default", &[]),
        (false, true) => ("ifr", &["--features", "ifr"]),
        (true, false) => ("kernel_mode", &["--features", "kernel_mode"]),
        (true, true) => ("kernel_mode_ifr", &["--all-features"]),
    };

    let input = format!("tests/macrotest/test_cases/{mode}/macro_input.rs");

    if std::env::var("MACROTEST").as_deref() == Ok("overwrite") {
        macrotest::expand_args(input, args);
    } else {
        macrotest::expand_without_refresh_args(input, args);
    }
}

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    lumina_builder::fuzz_parse_and_validate_project(data);
});

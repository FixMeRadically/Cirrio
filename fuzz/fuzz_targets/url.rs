#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(input) = std::str::from_utf8(data) {
        let _ = cirrio::web(input);
        let _ = cirrio::address(input, "DuckDuckGo");
        let _ = cirrio::search(input, "DuckDuckGo");
    }
});

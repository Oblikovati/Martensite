//! The clock of the kernel in wasm32, where no C library clock exists (#686).
#![cfg(target_arch = "wasm32")]
use martensite_tkernel::osd::{OsdErrorAccess as _, Process};
use wasm_bindgen_test::wasm_bindgen_test;

/// Local fields of the browser clock; the kernel reads its own clock between two of them.
fn browser_date() -> [i32; 6] {
    let now = js_sys::Date::new_0();
    [
        now.get_full_year() as i32,
        now.get_month() as i32 + 1,
        now.get_date() as i32,
        now.get_hours() as i32,
        now.get_minutes() as i32,
        now.get_seconds() as i32,
    ]
}

#[wasm_bindgen_test]
fn the_system_date_is_the_local_time_of_the_browser() {
    let before = browser_date();
    let mut process = Process::new();
    let date = process.system_date().unwrap();
    let after = browser_date();
    let read = [
        date.year(),
        date.month(),
        date.day(),
        date.hour(),
        date.minute(),
        date.second(),
    ];
    assert!(
        before <= read && read <= after,
        "{before:?} {read:?} {after:?}"
    );
    assert!(
        !process.failed(),
        "no error is recorded for a clock that was read"
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn entry() -> i32 {
    helper::value()
}

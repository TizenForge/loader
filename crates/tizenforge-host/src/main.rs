use std::os::unix::ffi::OsStringExt;

fn main() -> std::process::ExitCode {
    let mut process_arguments = std::env::args_os();
    let program = process_arguments.next().map(OsStringExt::into_vec).unwrap_or_else(|| b"tfhost".to_vec());
    let arguments: Vec<Vec<u8>> = process_arguments.map(OsStringExt::into_vec).collect();
    let code = tizenforge_host::run_args(&program, &arguments);
    std::process::ExitCode::from(code as u8)
}

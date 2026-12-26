use std::os::unix::ffi::OsStringExt;

fn main() -> std::process::ExitCode {
    let arguments: Vec<Vec<u8>> = std::env::args_os().skip(1).map(OsStringExt::into_vec).collect();
    std::process::ExitCode::from(tizenforge_dotnet_host::run(&arguments) as u8)
}

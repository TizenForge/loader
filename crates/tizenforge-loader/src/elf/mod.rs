// Maps the code of a shared object from the file, so the page cache shares the clean code pages between the
// processes that map the same file. UEP accepts a private file-backed executable mapping on the target firmware.
// A relocation of the code copies only the touched page. The constants always stay a mapping of the file.
mod dl;
mod error;
mod format;
mod load;
mod map;
mod module;
mod relocate;
mod search;
mod shim;
mod symbols;
mod tls;
mod unwind;

pub use load::{load_library, load_program, run_destructors, set_arguments};
pub use search::{add_search_dir, locate};

pub fn init() {
    crate::lock::init();
    error::init();
}

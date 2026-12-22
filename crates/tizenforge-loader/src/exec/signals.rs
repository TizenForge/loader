use crate::ffi::{self, Ptr, SignalAction};
use core::ffi::c_int;
use core::ptr::null_mut;

const SIG_DFL: usize = 0;
const SIG_IGN: usize = 1;
const SIGNALS: core::ops::RangeInclusive<c_int> = 1..=64;

// sigset_t of glibc has 128 bytes.
pub struct SignalSet([u64; 16]);

impl SignalSet {
    pub fn empty() -> SignalSet {
        SignalSet([0; 16])
    }

    pub fn all() -> SignalSet {
        SignalSet([u64::MAX; 16])
    }

    pub fn address(&mut self) -> Ptr {
        self.0.as_mut_ptr().cast()
    }

    // Makes this set the signal mask of the thread. Gives the old mask.
    pub fn block(&mut self) -> Option<SignalSet> {
        let mut old = SignalSet::empty();
        let result = unsafe { ffi::sigprocmask(ffi::SIG_SETMASK, self.address(), old.address()) };
        (result == 0).then_some(old)
    }

    pub fn set_defaults(&mut self) {
        for signal in SIGNALS {
            unsafe {
                if ffi::sigismember(self.address(), signal) == 1 {
                    ffi::signal(signal, SIG_DFL);
                }
            }
        }
    }
}

// A real exec does this. A handler of the parent, for example the SIGTERM handler of .NET, must not run in the program.
pub unsafe fn remove_handlers() {
    let mut action = SignalAction::DEFAULT;
    for signal in SIGNALS {
        if ffi::sigaction(signal, null_mut(), &mut action) == 0 && action.handler > SIG_IGN {
            ffi::signal(signal, SIG_DFL);
        }
    }
}

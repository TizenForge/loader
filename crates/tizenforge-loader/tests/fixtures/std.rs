use std::cell::RefCell;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread;

static DROPPED: AtomicI32 = AtomicI32::new(0);

struct Count(i32);

impl Drop for Count {
    fn drop(&mut self) {
        DROPPED.fetch_add(self.0, Ordering::SeqCst);
    }
}

thread_local!(static COUNT: RefCell<Count> = const { RefCell::new(Count(0)) });

#[no_mangle]
extern "C" fn threads() -> i32 {
    let work = |n| move || (0..n).for_each(|_| COUNT.with(|c| c.borrow_mut().0 += 1));
    let threads: Vec<_> = (1..=4).map(|n| thread::spawn(work(n))).collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    DROPPED.load(Ordering::SeqCst)
}

#[no_mangle]
extern "C" fn panics() -> i32 {
    let caught = std::panic::catch_unwind(|| -> i32 { std::panic::resume_unwind(Box::new(7)) });
    *caught.unwrap_err().downcast::<i32>().unwrap()
}

#[no_mangle]
extern "C" fn arguments() -> i32 {
    std::env::args().count() as i32
}

#[no_mangle]
extern "C" fn command() -> i32 {
    let output = Command::new("child").arg("std").env("CHILD", "rust").current_dir("/").stdin(Stdio::null()).output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    if text == "std rust /  member" { output.status.code().unwrap_or(-1) } else { -2 }
}

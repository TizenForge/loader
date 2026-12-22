# Crash diagnosis

`host.log` in the data folder has no line about a crash. After .NET sets its handlers for `SIGSEGV`, `SIGBUS`, `SIGILL` and `SIGABRT`, the kernel ignores new ones. `sigaction` returns 0, but the old handler stays. This is the behaviour of Tizen 7.

To find the function of a `SIGSEGV`, you need root access:

1. Read the kernel log, for example with `tizenforge exec dmesg`.
2. Find `unhandled page fault` and the line `PC:<address>, LR:<address>` after it. Do not use the later line `PC is at`.
3. Find the library with this address in the `elf:` lines of `host.log`.
4. Subtract the start of the library from the address, and give the result to `addr2line`.

//! The Linux side of `xmem`'s page mappings under Wine (`direct` there
//! loads it): a call that shows pages of a shared mapping at another
//! address, and one that changes the protection of pages the runtime shows.
//! Wine keeps its own account of the address (a committed reservation the
//! runtime made there, read-write); only what it shows, and how, changes.
//! Built by `build.sh` beside this file; needs no library at all.
#![no_std]

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

#[repr(C)]
pub struct Show {
    /// Where the pages are mapped already (a shared mapping).
    from: usize,
    bytes: usize,
    /// Where to show them too; what is mapped there goes.
    at: usize,
    /// `at`, or a negative error number.
    result: isize,
}

const MREMAP: usize = 25;
const MAYMOVE_FIXED: usize = 1 | 2;

/// `mremap` with an old size of 0: a second mapping of the same shared
/// pages, made in one step in place of what is at `at`.
unsafe extern "C" fn show(args: *mut Show) -> u32 {
    // SAFETY: the caller passes a `Show`; the call replaces the mapping at
    // `at`, which the caller owns.
    unsafe {
        let a = &mut *args;
        let result: isize;
        core::arch::asm!(
            "syscall",
            inlateout("rax") MREMAP as isize => result,
            in("rdi") a.from,
            in("rsi") 0usize,
            in("rdx") a.bytes,
            in("r10") MAYMOVE_FIXED,
            in("r8") a.at,
            out("rcx") _,
            out("r11") _,
            options(nostack)
        );
        a.result = result;
    }
    0
}

#[repr(C)]
pub struct Protect {
    at: usize,
    bytes: usize,
    /// Whether writes are let through (else reads only).
    writable: usize,
    /// 0, or a negative error number.
    result: isize,
}

const MPROTECT: usize = 10;
const PROT_READ: usize = 1;
const PROT_WRITE: usize = 2;

/// `mprotect` of pages the runtime shows, without Wine: no lock of Wine's
/// and no change to its account (which stays read-write), for the guards
/// of title memory (`crate::watch` in victory-gpu).
unsafe extern "C" fn protect(args: *mut Show) -> u32 {
    // SAFETY: the caller passes a `Protect` (the table's one signature); the
    // pages are the caller's.
    unsafe {
        let a = &mut *args.cast::<Protect>();
        let result: isize;
        core::arch::asm!(
            "syscall",
            inlateout("rax") MPROTECT as isize => result,
            in("rdi") a.at,
            in("rsi") a.bytes,
            in("rdx") if a.writable != 0 { PROT_READ | PROT_WRITE } else { PROT_READ },
            out("rcx") _,
            out("r11") _,
            options(nostack)
        );
        a.result = result;
    }
    0
}

/// Its name in the file says the library has [`protect`] (the runtime looks
/// for it before calling it: an older library has one call, and Wine does not
/// check the number).
#[unsafe(no_mangle)]
pub static victory_pages_has_protect: usize = 1;

/// Wine's table of a unix library's calls.
#[unsafe(no_mangle)]
pub static __wine_unix_call_funcs: [unsafe extern "C" fn(*mut Show) -> u32; 2] = [show, protect];

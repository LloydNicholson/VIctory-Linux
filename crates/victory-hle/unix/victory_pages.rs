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

// ---------------------------------------------------------------------------
// The guards through a userfaultfd (`VICTORY_UFFD_GUARDS`): pages the runtime
// shows are write-protected by the kernel itself, not by `mprotect`, and a
// write there stops the writing thread until one of the runtime's threads,
// waiting in [`uffd_wait`], has opened the block ([`uffd_protect`]). No
// signal, no Wine: natively ~7.5 us a write fault against ~5 us for a bare
// SIGSEGV and ~40 us through Wine's exception dispatch in the game, ~1.6 us
// to protect a 64 KiB block.

/// Its name in the file says the library has the `uffd_*` calls.
#[unsafe(no_mangle)]
pub static victory_pages_has_uffd: usize = 1;

const READ: usize = 0;
const IOCTL: usize = 16;
const USERFAULTFD: usize = 323;
const O_CLOEXEC: usize = 0o2000000;
const UFFD_USER_MODE_ONLY: usize = 1;
const UFFD_API: u64 = 0xaa;
const UFFDIO_API: usize = 0xc018_aa3f;
const UFFDIO_REGISTER: usize = 0xc020_aa00;
const UFFDIO_WRITEPROTECT: usize = 0xc018_aa06;
const UFFDIO_REGISTER_MODE_WP: u64 = 2;
const UFFDIO_WRITEPROTECT_MODE_WP: u64 = 1;
const UFFD_FEATURE_WP_HUGETLBFS_SHMEM: u64 = 0x1000;
const UFFD_FEATURE_WP_UNPOPULATED: u64 = 0x2000;
const UFFD_EVENT_PAGEFAULT: u8 = 0x12;
const EINTR: isize = -4;

/// The process's userfaultfd, or a negative error number (0: none yet).
static UFFD: core::sync::atomic::AtomicIsize = core::sync::atomic::AtomicIsize::new(0);

/// A system call of up to three arguments.
unsafe fn syscall3(n: usize, a: usize, b: usize, c: usize) -> isize {
    let result: isize;
    // SAFETY: the caller's.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") n as isize => result,
            in("rdi") a,
            in("rsi") b,
            in("rdx") c,
            out("rcx") _,
            out("r11") _,
            options(nostack)
        );
    }
    result
}

/// Arguments of [`uffd_open`] and [`uffd_register`]: a range (unused by the
/// first) and the outcome, 0 or a negative error number.
#[repr(C)]
pub struct Range {
    at: usize,
    bytes: usize,
    result: isize,
}

/// Makes the process's userfaultfd (once): user-mode faults only (no
/// privilege needed), write-protection of shared memory. Blocking reads.
unsafe extern "C" fn uffd_open(args: *mut Show) -> u32 {
    // SAFETY: the caller passes a `Range`.
    let a = unsafe { &mut *args.cast::<Range>() };
    let now = UFFD.load(core::sync::atomic::Ordering::Acquire);
    if now != 0 {
        a.result = if now > 0 { 0 } else { now };
        return 0;
    }
    // SAFETY: plain system calls on our own descriptor.
    let fd = unsafe { syscall3(USERFAULTFD, O_CLOEXEC | UFFD_USER_MODE_ONLY, 0, 0) };
    if fd < 0 {
        UFFD.store(fd, core::sync::atomic::Ordering::Release);
        a.result = fd;
        return 0;
    }
    let mut api: [u64; 3] = [UFFD_API, UFFD_FEATURE_WP_HUGETLBFS_SHMEM | UFFD_FEATURE_WP_UNPOPULATED, 0];
    // SAFETY: as above; `api` is a `struct uffdio_api`.
    let r = unsafe { syscall3(IOCTL, fd as usize, UFFDIO_API, api.as_mut_ptr() as usize) };
    let fd = if r < 0 { r } else { fd };
    UFFD.store(fd, core::sync::atomic::Ordering::Release);
    a.result = if fd < 0 { fd } else { 0 };
    0
}

/// Registers `[at, at + bytes)` (pages the runtime shows) for write
/// protection. A mapping made there later (`show`) is registered anew.
unsafe extern "C" fn uffd_register(args: *mut Show) -> u32 {
    // SAFETY: the caller passes a `Range`.
    let a = unsafe { &mut *args.cast::<Range>() };
    let fd = UFFD.load(core::sync::atomic::Ordering::Acquire);
    if fd <= 0 {
        a.result = if fd < 0 { fd } else { -9 };
        return 0;
    }
    // struct uffdio_register: range { start, len }, mode, ioctls.
    let mut reg: [u64; 4] = [a.at as u64, a.bytes as u64, UFFDIO_REGISTER_MODE_WP, 0];
    // SAFETY: as above.
    a.result = unsafe { syscall3(IOCTL, fd as usize, UFFDIO_REGISTER, reg.as_mut_ptr() as usize) };
    0
}

/// Write-protects `[at, at + bytes)` (registered), or takes the protection
/// off (`writable`), which also wakes the threads stopped on a write there.
unsafe extern "C" fn uffd_protect(args: *mut Show) -> u32 {
    // SAFETY: the caller passes a `Protect`.
    let a = unsafe { &mut *args.cast::<Protect>() };
    let fd = UFFD.load(core::sync::atomic::Ordering::Acquire);
    if fd <= 0 {
        a.result = if fd < 0 { fd } else { -9 };
        return 0;
    }
    // struct uffdio_writeprotect: range { start, len }, mode.
    let mode = if a.writable != 0 { 0 } else { UFFDIO_WRITEPROTECT_MODE_WP };
    let mut wp: [u64; 3] = [a.at as u64, a.bytes as u64, mode];
    // SAFETY: as above.
    a.result = unsafe { syscall3(IOCTL, fd as usize, UFFDIO_WRITEPROTECT, wp.as_mut_ptr() as usize) };
    0
}

/// Arguments of [`uffd_wait`]: the address of the write, and 0 or a negative
/// error number (`EINTR`: nothing came, ask again).
#[repr(C)]
pub struct Wait {
    address: usize,
    result: isize,
}

/// Waits for the next write to a write-protected page: its address. The
/// writing thread stays stopped until the page's protection is taken off.
unsafe extern "C" fn uffd_wait(args: *mut Show) -> u32 {
    // SAFETY: the caller passes a `Wait`.
    let a = unsafe { &mut *args.cast::<Wait>() };
    let fd = UFFD.load(core::sync::atomic::Ordering::Acquire);
    if fd <= 0 {
        a.result = if fd < 0 { fd } else { -9 };
        return 0;
    }
    loop {
        // struct uffd_msg: event (u8) at 0, pagefault.flags at 8, pagefault.address at 16.
        let mut msg = [0u64; 4];
        // SAFETY: as above; 32 bytes of ours.
        let n = unsafe { syscall3(READ, fd as usize, msg.as_mut_ptr() as usize, 32) };
        if n < 0 {
            a.result = n;
            return 0;
        }
        if n == 32 && (msg[0] & 0xff) as u8 == UFFD_EVENT_PAGEFAULT {
            a.address = msg[2] as usize;
            a.result = 0;
            return 0;
        }
        if n != 32 {
            a.result = EINTR;
            return 0;
        }
        // Another event (none is asked for): the next.
    }
}

/// Wine's table of a unix library's calls.
#[unsafe(no_mangle)]
pub static __wine_unix_call_funcs: [unsafe extern "C" fn(*mut Show) -> u32; 6] =
    [show, protect, uffd_open, uffd_register, uffd_protect, uffd_wait];

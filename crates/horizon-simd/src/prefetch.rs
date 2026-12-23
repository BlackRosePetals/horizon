//! Asking the CPU to start loading memory a loop will read a few steps from now. It changes no
//! value; on targets without a prefetch instruction it does nothing.

/// The cache line of every target this is used on.
const LINE: usize = 64;

/// Starts loading every cache line of `value` into the CPU's caches.
#[inline(always)]
pub fn prefetch_read<T: ?Sized>(value: &T) {
    let size = size_of_val(value);
    if size == 0 {
        return;
    }
    let start = core::ptr::from_ref(value).cast::<u8>();
    let mut at = 0;
    while at < size {
        line(start.wrapping_add(at));
        at += LINE;
    }
    // A value that does not start on a line ends on one the steps above may skip.
    line(start.wrapping_add(size - 1));
}

#[inline(always)]
fn line(at: *const u8) {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    crate::x86::prefetch(at);
    #[cfg(all(target_arch = "aarch64", target_endian = "little"))]
    crate::neon::prefetch(at);
    #[cfg(not(any(
        target_arch = "x86",
        target_arch = "x86_64",
        all(target_arch = "aarch64", target_endian = "little")
    )))]
    let _ = at;
}

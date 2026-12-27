//! Adjustments to the C library of Linux: less memory, and programs that run on older systems.
//!
//! glibc 2.43 gave a new version to these functions, and a program that uses them doesn't even
//! start where glibc is older. The linker prefers the ones defined here, that only need the
//! double precision ones, which have been there for ever.

use std::ffi::c_int;

/// Options of `mallopt`, from `malloc.h`.
const M_MMAP_THRESHOLD: c_int = -3;
const M_ARENA_MAX: c_int = -8;

unsafe extern "C" {
    /// Changes how memory is given out. Returns 0 if it can't.
    fn mallopt(option: c_int, value: c_int) -> c_int;
    /// Changes the priority of a thread. Returns 0 if it can.
    fn setpriority(which: c_int, who: u32, priority: c_int) -> c_int;
    /// Gives the free memory back to the system, except some bytes. Returns 0 if there was none.
    fn malloc_trim(keep: usize) -> c_int;
}

/// Makes the memory of songs and covers go back to the system as soon as they aren't needed.
///
/// Without this the library keeps it for later, which adds up to about 40 MB.
pub fn return_memory_soon() {
    // SAFETY: it only changes two numbers of the library, and any value is valid. If it fails
    // everything works the same, with more memory.
    unsafe {
        mallopt(M_MMAP_THRESHOLD, 64 * 1024);
        mallopt(M_ARENA_MAX, 2);
    }
}

/// Gives back the memory that isn't used, after having freed many small things.
pub fn return_memory_now() {
    // SAFETY: it can be called at any moment from any thread.
    unsafe { malloc_trim(0) };
}

/// Gives the lowest priority to this thread, so that long tasks don't disturb.
pub fn work_in_background() {
    const PRIO_PROCESS: c_int = 0;
    // SAFETY: it only changes a number of the system. In Linux, 0 is this thread and not the whole
    // program.
    unsafe { setpriority(PRIO_PROCESS, 0, 19) };
}

/// Arc cosine.
#[unsafe(no_mangle)]
extern "C" fn acosf(value: f32) -> f32 {
    f64::from(value).acos() as f32
}

/// Angle of a point.
#[unsafe(no_mangle)]
extern "C" fn atan2f(y: f32, x: f32) -> f32 {
    f64::from(y).atan2(f64::from(x)) as f32
}

/// Logarithm in base 10.
#[unsafe(no_mangle)]
extern "C" fn log10f(value: f32) -> f32 {
    f64::from(value).log10() as f32
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_3, FRAC_PI_4};
    use std::hint::black_box;

    #[test]
    fn the_replacements_give_the_right_values() {
        assert!((black_box(0.5_f32).acos() - FRAC_PI_3).abs() < 1e-6);
        assert!((black_box(1.0_f32).atan2(black_box(-1.0)) - 3.0 * FRAC_PI_4).abs() < 1e-6);
        assert!((black_box(1000.0_f32).log10() - 3.0).abs() < 1e-6);
        assert!(black_box(0.0_f32).log10().is_infinite());
    }
}

//! What the TV's CPU has beyond the one the app is built for, as the kernel
//! says. The benchmark of dev/tv/opbench includes this file too.

use std::ffi::c_ulong;

const AT_HWCAP2: c_ulong = 26;
const HWCAP2_AES: c_ulong = 1 << 0;

unsafe extern "C" {
    fn getauxval(kind: c_ulong) -> c_ulong;
}

/// Whether it has the AES instructions of ARMv8, as the B1's Cortex-A73
/// does in AArch32.
pub fn has_aes_instructions() -> bool {
    // SAFETY: getauxval only reads the auxiliary vector (glibc 2.16).
    let capabilities = unsafe { getauxval(AT_HWCAP2) };
    capabilities & HWCAP2_AES != 0
}

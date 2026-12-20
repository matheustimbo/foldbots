//! The jail's system call filter: the kernel keyring is out of reach.
//!
//! Keys are found by serial number, not by namespace, so a process inside can read the caller's
//! session keyring it inherits and link the caller's user keyring, whose permissions give the
//! owner's uid everything, and two jails can pass data through either. Nothing short of a filter
//! closes that without privilege. This one makes `add_key`, `request_key` and `keyctl` fail with
//! `ENOSYS`, as on a kernel without keys, and allows every other call. Bubblewrap reads it from
//! the jail's standard input (`--seccomp 0`) and loads it before the first program inside runs.
//!
//! Numbers come from the kernel's UAPI headers: `asm/unistd_64.h`, `asm/unistd_32.h`,
//! `asm/unistd_x32.h`, `asm-generic/unistd.h`, `linux/audit.h`, `linux/seccomp.h` and
//! `linux/bpf_common.h`.

/// `BPF_LD | BPF_W | BPF_ABS`: load a word of `struct seccomp_data`.
const LOAD: u16 = 0x20;
/// `BPF_JMP | BPF_JEQ | BPF_K`.
const JUMP_IF_EQUAL: u16 = 0x15;
/// `BPF_JMP | BPF_JGE | BPF_K`.
const JUMP_IF_AT_LEAST: u16 = 0x35;
/// `BPF_RET | BPF_K`.
const RETURN: u16 = 0x06;

/// Offsets in `struct seccomp_data`.
const NR: u32 = 0;
const ARCH: u32 = 4;

const ALLOW: u32 = 0x7fff_0000;
const KILL_PROCESS: u32 = 0x8000_0000;
/// `SECCOMP_RET_ERRNO | ENOSYS`.
const NO_SUCH_CALL: u32 = 0x0005_0000 | 38;

/// One way into the kernel: its audit architecture and the numbers of `add_key`, `request_key`
/// and `keyctl` there.
struct Abi {
    arch: u32,
    keyring: [u32; 3],
    /// Calls with `__X32_SYSCALL_BIT` set reach the x32 table, whose keyring calls are these
    /// numbers plus that bit. The filter refuses every such call.
    x32_bit: bool,
}

const X32_BIT: u32 = 0x4000_0000;

#[cfg(target_arch = "x86_64")]
const ABIS: &[Abi] = &[
    Abi {
        // AUDIT_ARCH_X86_64: EM_X86_64 (62) | __AUDIT_ARCH_64BIT | __AUDIT_ARCH_LE.
        arch: 62 | 0x8000_0000 | 0x4000_0000,
        keyring: [248, 249, 250],
        x32_bit: true,
    },
    Abi {
        // AUDIT_ARCH_I386: EM_386 (3) | __AUDIT_ARCH_LE. 32-bit calls through `int 0x80`.
        arch: 3 | 0x4000_0000,
        keyring: [286, 287, 288],
        x32_bit: false,
    },
];

#[cfg(target_arch = "aarch64")]
const ABIS: &[Abi] = &[Abi {
    // AUDIT_ARCH_AARCH64: EM_AARCH64 (183) | __AUDIT_ARCH_64BIT | __AUDIT_ARCH_LE.
    arch: 183 | 0x8000_0000 | 0x4000_0000,
    keyring: [217, 218, 219],
    x32_bit: false,
}];

/// On any other architecture the filter kills every call, so the jail fails rather than run
/// without it.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const ABIS: &[Abi] = &[];

/// One `struct sock_filter`.
#[derive(Clone, Copy)]
struct Insn {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

fn insn(code: u16, k: u32) -> Insn {
    Insn {
        code,
        jt: 0,
        jf: 0,
        k,
    }
}

/// The filter as the bytes bubblewrap reads: `struct sock_filter` in native byte order.
pub(crate) fn program() -> Vec<u8> {
    instructions()
        .iter()
        .flat_map(|i| {
            let mut bytes = Vec::with_capacity(8);
            bytes.extend(i.code.to_ne_bytes());
            bytes.extend([i.jt, i.jf]);
            bytes.extend(i.k.to_ne_bytes());
            bytes
        })
        .collect()
}

/// Loads the architecture and jumps to its block, or kills the process on an unknown one. Each
/// block loads the call's number and jumps to the shared refusal at the end for a keyring call.
fn instructions() -> Vec<Insn> {
    let block_len = |abi: &Abi| 5 + usize::from(abi.x32_bit);
    let first_block = 2 + ABIS.len();
    let refusal = first_block + ABIS.iter().map(block_len).sum::<usize>();
    let jump = |from: usize, to: usize| u8::try_from(to - from - 1).unwrap_or(u8::MAX);

    let mut program = vec![insn(LOAD, ARCH)];
    let mut start = first_block;
    for abi in ABIS {
        let at = program.len();
        program.push(Insn {
            jt: jump(at, start),
            ..insn(JUMP_IF_EQUAL, abi.arch)
        });
        start += block_len(abi);
    }
    program.push(insn(RETURN, KILL_PROCESS));
    for abi in ABIS {
        program.push(insn(LOAD, NR));
        if abi.x32_bit {
            let at = program.len();
            program.push(Insn {
                jt: jump(at, refusal),
                ..insn(JUMP_IF_AT_LEAST, X32_BIT)
            });
        }
        for number in abi.keyring {
            let at = program.len();
            program.push(Insn {
                jt: jump(at, refusal),
                ..insn(JUMP_IF_EQUAL, number)
            });
        }
        program.push(insn(RETURN, ALLOW));
    }
    program.push(insn(RETURN, NO_SUCH_CALL));
    program
}

#[cfg(test)]
mod tests {
    use super::{ALLOW, KILL_PROCESS, NO_SUCH_CALL, program};

    /// Runs the filter the way the kernel does, on one call.
    fn verdict(arch: u32, nr: u32) -> u32 {
        let bytes = program();
        assert_eq!(bytes.len() % 8, 0, "whole instructions");
        let insns: Vec<(u16, u8, u8, u32)> = bytes
            .chunks(8)
            .map(|c| {
                (
                    u16::from_ne_bytes([c[0], c[1]]),
                    c[2],
                    c[3],
                    u32::from_ne_bytes([c[4], c[5], c[6], c[7]]),
                )
            })
            .collect();
        let (mut pc, mut acc) = (0, 0);
        loop {
            let (code, jt, jf, k) = insns[pc];
            pc += 1;
            match code {
                0x20 => acc = if k == 0 { nr } else { arch },
                0x15 => pc += usize::from(if acc == k { jt } else { jf }),
                0x35 => pc += usize::from(if acc >= k { jt } else { jf }),
                0x06 => return k,
                other => panic!("unknown instruction {other:#x}"),
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn keyring_calls_fail_and_every_other_call_passes() {
        let (x86_64, i386) = (0xc000_003e, 0x4000_0003);
        for nr in [
            248,
            249,
            250,
            0x4000_0000 + 248,
            0x4000_0000 + 250,
            0x4000_0001,
        ] {
            assert_eq!(verdict(x86_64, nr), NO_SUCH_CALL, "x86_64 {nr:#x}");
        }
        for nr in [286, 287, 288] {
            assert_eq!(verdict(i386, nr), NO_SUCH_CALL, "i386 {nr}");
        }
        // read, openat, clone3 and the calls beside the keyring ones.
        for nr in [0, 257, 435, 247, 251] {
            assert_eq!(verdict(x86_64, nr), ALLOW, "x86_64 {nr}");
        }
        for nr in [3, 248, 250, 289] {
            assert_eq!(verdict(i386, nr), ALLOW, "i386 {nr}");
        }
        // AUDIT_ARCH_AARCH64: a foreign architecture is killed, not allowed.
        assert_eq!(verdict(0xc000_00b7, 0), KILL_PROCESS);
    }
}

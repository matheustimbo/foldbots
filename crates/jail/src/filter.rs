//! The jail's system call filter: the kernel keyring is out of reach.
//!
//! Keys are found by serial number, not by namespace, so a process inside can read the caller's
//! session keyring it inherits and link the caller's user keyring, whose permissions give the
//! owner's uid everything, and two jails can pass data through either. Nothing short of a filter
//! closes that without privilege. This one makes `add_key`, `request_key` and `keyctl` fail with
//! `ENOSYS`, as on a kernel without keys.
//!
//! Two socket families reach keys without those calls, so `socket` refuses them with
//! `EAFNOSUPPORT`, as a kernel without them does. `AF_ALG` takes a cipher key by serial number
//! (`ALG_SET_KEY_BY_KEY_SERIAL`, `crypto/af_alg.c`) from the caller's keyrings, and `AF_RXRPC`
//! looks a key or keyring up by name in them (`RXRPC_SECURITY_KEY` and `RXRPC_SECURITY_KEYRING`,
//! `net/rxrpc/key.c` and `server_key.c`), which for a missing key runs the host's
//! `/sbin/request-key` as root. 32-bit x86's `socketcall` hides the family in memory a filter
//! cannot read, so its `SYS_SOCKET` fails with `ENOSYS`; the direct `socket` call is filtered
//! like the others. The filter allows every other call.
//!
//! Bubblewrap reads it from descriptor 3 (`--seccomp 3`) and loads it before the first program
//! inside runs.
//!
//! Numbers come from the kernel's UAPI headers: `asm/unistd_64.h`, `asm/unistd_32.h`,
//! `asm/unistd_x32.h`, `asm-generic/unistd.h`, `linux/audit.h`, `linux/seccomp.h`,
//! `linux/bpf_common.h`, `linux/net.h`, `linux/socket.h` and `asm-generic/errno.h`.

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
/// The low 32 bits of `args[0]`, on a little-endian machine, which every architecture here is.
/// The kernel reads `socket`'s family and `socketcall`'s call as an `int`, those 32 bits.
const ARG0: u32 = 16;

const ALLOW: u32 = 0x7fff_0000;
const KILL_PROCESS: u32 = 0x8000_0000;
/// `SECCOMP_RET_ERRNO | ENOSYS`.
const NO_SUCH_CALL: u32 = 0x0005_0000 | 38;
/// `SECCOMP_RET_ERRNO | EAFNOSUPPORT`.
const NO_SUCH_FAMILY: u32 = 0x0005_0000 | 97;

/// `AF_RXRPC` and `AF_ALG`.
const REFUSED_FAMILIES: [u32; 2] = [33, 38];
/// `SYS_SOCKET`, `socketcall`'s first argument for `socket`.
const SYS_SOCKET: u32 = 1;

/// One way into the kernel: its audit architecture and the numbers of the calls the filter
/// looks at there.
struct Abi {
    arch: u32,
    /// `add_key`, `request_key` and `keyctl`.
    keyring: [u32; 3],
    /// Calls with `__X32_SYSCALL_BIT` set reach the x32 table, whose keyring calls are these
    /// numbers plus that bit. The filter refuses every such call.
    x32_bit: bool,
    socket: u32,
    socketcall: Option<u32>,
}

const X32_BIT: u32 = 0x4000_0000;

#[cfg(target_arch = "x86_64")]
const ABIS: &[Abi] = &[
    Abi {
        // AUDIT_ARCH_X86_64: EM_X86_64 (62) | __AUDIT_ARCH_64BIT | __AUDIT_ARCH_LE.
        arch: 62 | 0x8000_0000 | 0x4000_0000,
        keyring: [248, 249, 250],
        x32_bit: true,
        socket: 41,
        socketcall: None,
    },
    Abi {
        // AUDIT_ARCH_I386: EM_386 (3) | __AUDIT_ARCH_LE. 32-bit calls through `int 0x80`.
        arch: 3 | 0x4000_0000,
        keyring: [286, 287, 288],
        x32_bit: false,
        socket: 359,
        socketcall: Some(102),
    },
];

#[cfg(target_arch = "aarch64")]
const ABIS: &[Abi] = &[Abi {
    // AUDIT_ARCH_AARCH64: EM_AARCH64 (183) | __AUDIT_ARCH_64BIT | __AUDIT_ARCH_LE.
    arch: 183 | 0x8000_0000 | 0x4000_0000,
    keyring: [217, 218, 219],
    x32_bit: false,
    socket: 198,
    socketcall: None,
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

/// The filter as the bytes bubblewrap reads: `struct sock_filter` in native byte order.
pub(crate) fn program() -> Vec<u8> {
    encode(&instructions(ABIS))
}

fn encode(instructions: &[Insn]) -> Vec<u8> {
    instructions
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

/// Where a jump lands.
#[derive(Clone, Copy, PartialEq)]
enum Label {
    Abi(usize),
    Socket,
    Socketcall,
    NoSuchCall,
    NoSuchFamily,
}

/// Instructions whose forward jumps name a label, resolved once every label is placed.
#[derive(Default)]
struct Assembler {
    code: Vec<(Insn, Option<Label>)>,
    labels: Vec<(Label, usize)>,
}

impl Assembler {
    fn place(&mut self, label: Label) {
        self.labels.push((label, self.code.len()));
    }

    fn op(&mut self, code: u16, k: u32) {
        let insn = Insn {
            code,
            jt: 0,
            jf: 0,
            k,
        };
        self.code.push((insn, None));
    }

    /// Jumps to `to` when the condition holds, and falls through when it does not.
    fn jump(&mut self, code: u16, k: u32, to: Label) {
        self.op(code, k);
        if let Some(last) = self.code.last_mut() {
            last.1 = Some(to);
        }
    }

    /// The program. A label never placed, or one behind its jump, jumps as far as a jump can,
    /// out of the program, which the kernel refuses to load.
    fn finish(self) -> Vec<Insn> {
        let labels = self.labels;
        self.code
            .into_iter()
            .enumerate()
            .map(|(at, (mut insn, to))| {
                if let Some(to) = to {
                    let target = labels.iter().find(|(l, _)| *l == to).map(|(_, a)| *a);
                    let offset = target.and_then(|t| t.checked_sub(at + 1));
                    insn.jt = offset.and_then(|o| u8::try_from(o).ok()).unwrap_or(u8::MAX);
                }
                insn
            })
            .collect()
    }
}

/// Loads the architecture and jumps to its block, or kills the process on an unknown one. Each
/// block loads the call's number, refuses a keyring call, and sends `socket` and `socketcall` to
/// the checks of their first argument, shared by every block.
fn instructions(abis: &[Abi]) -> Vec<Insn> {
    let mut asm = Assembler::default();
    if abis.is_empty() {
        asm.op(RETURN, KILL_PROCESS);
        return asm.finish();
    }
    asm.op(LOAD, ARCH);
    for (i, abi) in abis.iter().enumerate() {
        asm.jump(JUMP_IF_EQUAL, abi.arch, Label::Abi(i));
    }
    asm.op(RETURN, KILL_PROCESS);
    for (i, abi) in abis.iter().enumerate() {
        asm.place(Label::Abi(i));
        asm.op(LOAD, NR);
        if abi.x32_bit {
            asm.jump(JUMP_IF_AT_LEAST, X32_BIT, Label::NoSuchCall);
        }
        for number in abi.keyring {
            asm.jump(JUMP_IF_EQUAL, number, Label::NoSuchCall);
        }
        asm.jump(JUMP_IF_EQUAL, abi.socket, Label::Socket);
        if let Some(socketcall) = abi.socketcall {
            asm.jump(JUMP_IF_EQUAL, socketcall, Label::Socketcall);
        }
        asm.op(RETURN, ALLOW);
    }
    asm.place(Label::Socket);
    asm.op(LOAD, ARG0);
    for family in REFUSED_FAMILIES {
        asm.jump(JUMP_IF_EQUAL, family, Label::NoSuchFamily);
    }
    asm.op(RETURN, ALLOW);
    if abis.iter().any(|abi| abi.socketcall.is_some()) {
        asm.place(Label::Socketcall);
        asm.op(LOAD, ARG0);
        asm.jump(JUMP_IF_EQUAL, SYS_SOCKET, Label::NoSuchCall);
        asm.op(RETURN, ALLOW);
    }
    asm.place(Label::NoSuchFamily);
    asm.op(RETURN, NO_SUCH_FAMILY);
    asm.place(Label::NoSuchCall);
    asm.op(RETURN, NO_SUCH_CALL);
    asm.finish()
}

#[cfg(test)]
mod tests {
    use super::{encode, instructions, program};

    /// `SECCOMP_RET_ALLOW`, `SECCOMP_RET_KILL_PROCESS`, and `SECCOMP_RET_ERRNO` with `ENOSYS`
    /// and with `EAFNOSUPPORT`, from `linux/seccomp.h` and `asm-generic/errno.h`.
    const ALLOW: u32 = 0x7fff_0000;
    const KILL_PROCESS: u32 = 0x8000_0000;
    const NO_SUCH_CALL: u32 = 0x0005_0026;
    const NO_SUCH_FAMILY: u32 = 0x0005_0061;

    fn decode() -> Vec<(u16, u8, u8, u32)> {
        decode_bytes(&program())
    }

    fn decode_bytes(bytes: &[u8]) -> Vec<(u16, u8, u8, u32)> {
        assert_eq!(bytes.len() % 8, 0, "whole instructions");
        bytes
            .chunks(8)
            .map(|c| {
                (
                    u16::from_ne_bytes([c[0], c[1]]),
                    c[2],
                    c[3],
                    u32::from_ne_bytes([c[4], c[5], c[6], c[7]]),
                )
            })
            .collect()
    }

    /// Runs the filter the way the kernel does, on one call and the low 32 bits of its first
    /// argument.
    fn verdict(arch: u32, nr: u32, arg0: u32) -> u32 {
        let insns = decode();
        let (mut pc, mut acc) = (0, 0);
        loop {
            let (code, jt, jf, k) = insns[pc];
            pc += 1;
            match code {
                0x20 => {
                    acc = match k {
                        0 => nr,
                        4 => arch,
                        16 => arg0,
                        other => panic!("a load at {other}"),
                    }
                }
                0x15 => pc += usize::from(if acc == k { jt } else { jf }),
                0x35 => pc += usize::from(if acc >= k { jt } else { jf }),
                0x06 => return k,
                other => panic!("unknown instruction {other:#x}"),
            }
        }
    }

    #[test]
    fn with_no_known_architecture_every_call_is_killed() {
        assert_eq!(
            decode_bytes(&encode(&instructions(&[]))),
            vec![(0x06, 0, 0, KILL_PROCESS)]
        );
    }

    #[test]
    fn every_jump_lands_inside_the_program_and_it_ends_in_returns() {
        let insns = decode();
        for (at, &(code, jt, jf, _)) in insns.iter().enumerate() {
            if code == 0x15 || code == 0x35 {
                for offset in [jt, jf] {
                    assert!(at + 1 + usize::from(offset) < insns.len(), "jump at {at}");
                }
            }
        }
        assert_eq!(insns.last().map(|i| i.0), Some(0x06));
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
            0x4000_0000 + 41,
        ] {
            assert_eq!(verdict(x86_64, nr, 0), NO_SUCH_CALL, "x86_64 {nr:#x}");
        }
        for nr in [286, 287, 288] {
            assert_eq!(verdict(i386, nr, 0), NO_SUCH_CALL, "i386 {nr}");
        }
        // read, openat, clone3 and the calls beside the keyring ones.
        for nr in [0, 257, 435, 247, 251] {
            assert_eq!(verdict(x86_64, nr, 38), ALLOW, "x86_64 {nr}");
        }
        for nr in [3, 248, 250, 289] {
            assert_eq!(verdict(i386, nr, 38), ALLOW, "i386 {nr}");
        }
        // AUDIT_ARCH_AARCH64: a foreign architecture is killed, not allowed.
        assert_eq!(verdict(0xc000_00b7, 0, 0), KILL_PROCESS);
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn sockets_of_the_families_that_reach_keys_fail_and_others_pass() {
        let (x86_64, i386) = (0xc000_003e, 0x4000_0003);
        // AF_RXRPC and AF_ALG, through `socket` on each table.
        for family in [33, 38] {
            assert_eq!(
                verdict(x86_64, 41, family),
                NO_SUCH_FAMILY,
                "x86_64 {family}"
            );
            assert_eq!(verdict(i386, 359, family), NO_SUCH_FAMILY, "i386 {family}");
        }
        // AF_UNIX, AF_INET, AF_INET6, AF_NETLINK, and the families beside the refused ones.
        for family in [1, 2, 10, 16, 32, 34, 37, 39] {
            assert_eq!(verdict(x86_64, 41, family), ALLOW, "x86_64 {family}");
            assert_eq!(verdict(i386, 359, family), ALLOW, "i386 {family}");
        }
        // i386 `socketcall`: `SYS_SOCKET` fails, as it hides the family; `SYS_CONNECT` passes.
        assert_eq!(verdict(i386, 102, 1), NO_SUCH_CALL);
        assert_eq!(verdict(i386, 102, 3), ALLOW);
        // The same numbers mean other calls on the other table: x86_64's 102 is `getuid`, and
        // i386's 41 is `dup`.
        assert_eq!(verdict(x86_64, 102, 1), ALLOW);
        assert_eq!(verdict(i386, 41, 38), ALLOW);
    }
}

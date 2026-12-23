//! The jail's system call filter: the kernel keyring is out of reach, and the core limit stays.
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
//! like the others.
//!
//! A filter runs at system call entry only, and the requests of an `io_uring` ring never pass
//! one: `IORING_OP_SOCKET` makes an `AF_ALG` socket that `socket` refuses (measured). So no rule
//! on an operation holds while a ring can be made, and `io_uring_setup`, `io_uring_enter` and
//! `io_uring_register` fail with `ENOSYS`, as on a kernel built without `io_uring`. A ring made
//! outside could come in only over the exit's Unix socket, from the host, which is trusted.
//!
//! `ioctl` with `FS_IOC_ADD_ENCRYPTION_KEY` fails with `ENOTTY`, as on a filesystem without
//! encryption: it takes a key by serial number from the caller's keyrings (`key_id`,
//! `fs/crypto/keyring.c`) without privilege. Its siblings, `FS_IOC_REMOVE_ENCRYPTION_KEY`,
//! `FS_IOC_REMOVE_ENCRYPTION_KEY_ALL_USERS` and `FS_IOC_GET_ENCRYPTION_KEY_STATUS`, take a key
//! specifier, a descriptor or identifier of a key already on the filesystem, never a serial, so
//! they pass. The filter compares the low 32 bits of the request, which the kernel reads as an
//! `unsigned int`.
//!
//! `setrlimit` and `prlimit64` that would set `RLIMIT_CORE` return 0 and the kernel does nothing.
//! The jail starts with that limit at 1 byte, the one value at which a crash is not handed to a
//! crash handler that is a program, or at 0 where the host allows no more
//! ([`crate::lower_core_limit`]). Any process may lower its own to 0. An error would end programs that turn their cores off and check, gpg among them, and what
//! they ask for already holds. `prlimit64` with no new limit only reads, and passes; with both a
//! new and an old one, the old one is not written.
//!
//! The filter allows every other call. The same rules hold on x86_64, on 32-bit x86 calls
//! (`int 0x80`), and on aarch64; every x32 call fails with `ENOSYS`, and a call from any other
//! architecture kills the process.
//!
//! Bubblewrap reads it from descriptor 3 (`--seccomp 3`) and loads it before the first program
//! inside runs.
//!
//! Numbers come from the kernel's UAPI headers: `asm/unistd_64.h`, `asm/unistd_32.h`,
//! `asm/unistd_x32.h`, `asm-generic/unistd.h`, `linux/audit.h`, `linux/seccomp.h`,
//! `linux/bpf_common.h`, `linux/net.h`, `linux/socket.h`, `linux/fscrypt.h`,
//! `asm-generic/errno-base.h` and `asm-generic/errno.h`.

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
/// The low 32 bits of `args[0]` and `args[1]`, on a little-endian machine, which every
/// architecture here is. The kernel reads `socket`'s family and `socketcall`'s call as an
/// `int`, and `ioctl`'s request and a limit's resource as an `unsigned int`: those 32 bits.
const ARG0: u32 = 16;
const ARG1: u32 = 24;
/// Both halves of `args[2]`, `prlimit64`'s pointer to the new limit.
const ARG2_LOW: u32 = 32;
const ARG2_HIGH: u32 = 36;

const ALLOW: u32 = 0x7fff_0000;
const KILL_PROCESS: u32 = 0x8000_0000;
/// `SECCOMP_RET_ERRNO | ENOSYS`.
const NO_SUCH_CALL: u32 = 0x0005_0000 | 38;
/// `SECCOMP_RET_ERRNO | EAFNOSUPPORT`.
const NO_SUCH_FAMILY: u32 = 0x0005_0000 | 97;
/// `SECCOMP_RET_ERRNO | ENOTTY`.
const NO_SUCH_IOCTL: u32 = 0x0005_0000 | 25;
/// `SECCOMP_RET_ERRNO` with no error: the call returns 0, and the kernel does not run it.
const DONE_NOTHING: u32 = 0x0005_0000;

/// `AF_RXRPC` and `AF_ALG`.
const REFUSED_FAMILIES: [u32; 2] = [33, 38];
/// `SYS_SOCKET`, `socketcall`'s first argument for `socket`.
const SYS_SOCKET: u32 = 1;
/// `FS_IOC_ADD_ENCRYPTION_KEY`, `_IOWR('f', 23, struct fscrypt_add_key_arg)`: the same on every
/// architecture here, since the struct is 80 bytes on each.
const ADD_ENCRYPTION_KEY: u32 = 0xc050_6617;
/// `RLIMIT_CORE`, the same on every architecture here (`asm-generic/resource.h`).
const CORE_LIMIT: u32 = 4;

/// One way into the kernel: its audit architecture and the numbers of the calls the filter
/// looks at there.
struct Abi {
    arch: u32,
    /// `add_key`, `request_key` and `keyctl`, then `io_uring_setup`, `io_uring_enter` and
    /// `io_uring_register`.
    refused: [u32; 6],
    /// Calls with `__X32_SYSCALL_BIT` set reach the x32 table. The filter refuses every such
    /// call.
    x32_bit: bool,
    socket: u32,
    socketcall: Option<u32>,
    ioctl: u32,
    setrlimit: u32,
    prlimit64: u32,
}

const X32_BIT: u32 = 0x4000_0000;

#[cfg(target_arch = "x86_64")]
const ABIS: &[Abi] = &[
    Abi {
        // AUDIT_ARCH_X86_64: EM_X86_64 (62) | __AUDIT_ARCH_64BIT | __AUDIT_ARCH_LE.
        arch: 62 | 0x8000_0000 | 0x4000_0000,
        refused: [248, 249, 250, 425, 426, 427],
        x32_bit: true,
        socket: 41,
        socketcall: None,
        ioctl: 16,
        setrlimit: 160,
        prlimit64: 302,
    },
    Abi {
        // AUDIT_ARCH_I386: EM_386 (3) | __AUDIT_ARCH_LE. 32-bit calls through `int 0x80`.
        arch: 3 | 0x4000_0000,
        refused: [286, 287, 288, 425, 426, 427],
        x32_bit: false,
        socket: 359,
        socketcall: Some(102),
        ioctl: 54,
        setrlimit: 75,
        prlimit64: 340,
    },
];

/// AUDIT_ARCH_AARCH64: EM_AARCH64 (183) | __AUDIT_ARCH_64BIT | __AUDIT_ARCH_LE. Built on every
/// machine for the tests, which run it through their interpreter.
#[cfg(any(target_arch = "aarch64", test))]
const AARCH64: Abi = Abi {
    arch: 183 | 0x8000_0000 | 0x4000_0000,
    refused: [217, 218, 219, 425, 426, 427],
    x32_bit: false,
    socket: 198,
    socketcall: None,
    ioctl: 29,
    setrlimit: 164,
    prlimit64: 261,
};

#[cfg(target_arch = "aarch64")]
const ABIS: &[Abi] = &[AARCH64];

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
    Ioctl,
    Setrlimit,
    Prlimit,
    PrlimitCore,
    PrlimitCoreLowZero,
    Allow,
    DoneNothing,
    NoSuchCall,
    NoSuchFamily,
    NoSuchIoctl,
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
/// block loads the call's number, refuses a keyring or `io_uring` call, and sends `socket` and
/// `socketcall` to the checks of their first argument, `ioctl` to the check of its second, and
/// `setrlimit` and `prlimit64` to theirs of the resource, shared by every block.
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
        for number in abi.refused {
            asm.jump(JUMP_IF_EQUAL, number, Label::NoSuchCall);
        }
        asm.jump(JUMP_IF_EQUAL, abi.socket, Label::Socket);
        if let Some(socketcall) = abi.socketcall {
            asm.jump(JUMP_IF_EQUAL, socketcall, Label::Socketcall);
        }
        asm.jump(JUMP_IF_EQUAL, abi.ioctl, Label::Ioctl);
        asm.jump(JUMP_IF_EQUAL, abi.setrlimit, Label::Setrlimit);
        asm.jump(JUMP_IF_EQUAL, abi.prlimit64, Label::Prlimit);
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
    asm.place(Label::Ioctl);
    asm.op(LOAD, ARG1);
    asm.jump(JUMP_IF_EQUAL, ADD_ENCRYPTION_KEY, Label::NoSuchIoctl);
    asm.op(RETURN, ALLOW);
    asm.place(Label::Setrlimit);
    asm.op(LOAD, ARG0);
    asm.jump(JUMP_IF_EQUAL, CORE_LIMIT, Label::DoneNothing);
    asm.op(RETURN, ALLOW);
    asm.place(Label::Prlimit);
    asm.op(LOAD, ARG1);
    asm.jump(JUMP_IF_EQUAL, CORE_LIMIT, Label::PrlimitCore);
    asm.op(RETURN, ALLOW);
    // A null pointer to the new limit, in both halves, is a read.
    asm.place(Label::PrlimitCore);
    asm.op(LOAD, ARG2_LOW);
    asm.jump(JUMP_IF_EQUAL, 0, Label::PrlimitCoreLowZero);
    asm.op(RETURN, DONE_NOTHING);
    asm.place(Label::PrlimitCoreLowZero);
    asm.op(LOAD, ARG2_HIGH);
    asm.jump(JUMP_IF_EQUAL, 0, Label::Allow);
    asm.place(Label::DoneNothing);
    asm.op(RETURN, DONE_NOTHING);
    asm.place(Label::Allow);
    asm.op(RETURN, ALLOW);
    asm.place(Label::NoSuchFamily);
    asm.op(RETURN, NO_SUCH_FAMILY);
    asm.place(Label::NoSuchIoctl);
    asm.op(RETURN, NO_SUCH_IOCTL);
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
        run(&decode(), arch, nr, [arg0, 0])
    }

    /// The same, on any program and the low 32 bits of the first two arguments.
    fn run(insns: &[(u16, u8, u8, u32)], arch: u32, nr: u32, [a, b]: [u32; 2]) -> u32 {
        run_whole(insns, arch, nr, [a.into(), b.into(), 0])
    }

    /// The same, on the first three arguments whole.
    fn run_whole(insns: &[(u16, u8, u8, u32)], arch: u32, nr: u32, args: [u64; 3]) -> u32 {
        let half = |at: usize, high: bool| (args[at] >> if high { 32 } else { 0 }) as u32;
        let (mut pc, mut acc) = (0, 0);
        loop {
            let (code, jt, jf, k) = insns[pc];
            pc += 1;
            match code {
                0x20 => {
                    acc = match k {
                        0 => nr,
                        4 => arch,
                        16 => half(0, false),
                        24 => half(1, false),
                        32 => half(2, false),
                        36 => half(2, true),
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

    /// `SECCOMP_RET_ERRNO` with `ENOTTY` (25).
    const NO_SUCH_IOCTL: u32 = 0x0005_0019;
    /// `FS_IOC_ADD_ENCRYPTION_KEY`, and its siblings that take a key specifier, not a serial:
    /// `FS_IOC_REMOVE_ENCRYPTION_KEY` and `FS_IOC_GET_ENCRYPTION_KEY_STATUS`. `TCGETS` and
    /// `FICLONE` for calls every program makes. The same on 64-bit and 32-bit x86
    /// (`linux/fscrypt.h`, `linux/fs.h`, `asm-generic/ioctls.h`, printed with gcc and `-m32`).
    const ADD_KEY: u32 = 0xc050_6617;
    const OTHER_IOCTLS: [u32; 4] = [0xc040_6618, 0xc080_661a, 0x5401, 0x4004_9409];

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn io_uring_calls_fail_on_every_table() {
        let (x86_64, i386) = (0xc000_003e, 0x4000_0003);
        // io_uring_setup, io_uring_enter, io_uring_register: 425 to 427 on both tables.
        for nr in [425, 426, 427] {
            assert_eq!(verdict(x86_64, nr, 0), NO_SUCH_CALL, "x86_64 {nr}");
            assert_eq!(verdict(i386, nr, 0), NO_SUCH_CALL, "i386 {nr}");
            assert_eq!(
                verdict(x86_64, 0x4000_0000 + nr, 0),
                NO_SUCH_CALL,
                "x32 {nr}"
            );
        }
        // pidfd_send_signal and open_tree, beside them.
        for nr in [424, 428] {
            assert_eq!(verdict(x86_64, nr, 0), ALLOW, "x86_64 {nr}");
            assert_eq!(verdict(i386, nr, 0), ALLOW, "i386 {nr}");
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn the_fscrypt_add_key_ioctl_fails_and_other_ioctls_pass() {
        let (x86_64, i386) = (0xc000_003e, 0x4000_0003);
        let program = decode();
        // ioctl is 16 on x86_64 and 54 on i386; the request is its second argument.
        for (arch, nr) in [(x86_64, 16), (i386, 54)] {
            assert_eq!(run(&program, arch, nr, [3, ADD_KEY]), NO_SUCH_IOCTL);
            for request in OTHER_IOCTLS {
                assert_eq!(run(&program, arch, nr, [3, request]), ALLOW, "{request:#x}");
            }
            // The value as the descriptor, not the request.
            assert_eq!(run(&program, arch, nr, [ADD_KEY, 0x5401]), ALLOW);
        }
        // x86_64's 54 is setsockopt and i386's 16 is lchown.
        assert_eq!(run(&program, x86_64, 54, [3, ADD_KEY]), ALLOW);
        assert_eq!(run(&program, i386, 16, [3, ADD_KEY]), ALLOW);
    }

    /// `SECCOMP_RET_ERRNO` with no error: the call returns 0 and the kernel does nothing.
    const DONE_NOTHING: u32 = 0x0005_0000;
    /// `RLIMIT_CORE`, then the limits beside it, `RLIMIT_NOFILE` and `RLIMIT_CPU`.
    const CORE: u64 = 4;
    const OTHER_LIMITS: [u64; 4] = [3, 5, 7, 0];

    /// `setrlimit` and `prlimit64` of `RLIMIT_CORE` change nothing, on the numbers of one table;
    /// reading it and setting any other limit pass.
    fn the_core_limit_stays(insns: &[(u16, u8, u8, u32)], arch: u32, set: u32, prlimit: u32) {
        let at = |nr, args| run_whole(insns, arch, nr, args);
        assert_eq!(at(set, [CORE, 0x1000, 0]), DONE_NOTHING, "{arch:#x}");
        // The kernel reads the resource as an `unsigned int`.
        assert_eq!(at(set, [CORE | 1 << 32, 0x1000, 0]), DONE_NOTHING);
        for new in [0x1000, 0x7f00_0000_0000, 0xffff_f000] {
            assert_eq!(at(prlimit, [0, CORE, new]), DONE_NOTHING, "{new:#x}");
            assert_eq!(at(prlimit, [7, CORE, new]), DONE_NOTHING, "{new:#x}");
        }
        assert_eq!(at(prlimit, [0, CORE, 0]), ALLOW, "a read");
        for other in OTHER_LIMITS {
            assert_eq!(at(set, [other, 0x1000, 0]), ALLOW, "{other}");
            assert_eq!(at(prlimit, [CORE, other, 0x1000]), ALLOW, "{other}");
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn the_core_limit_cannot_be_changed_on_either_table() {
        let program = decode();
        the_core_limit_stays(&program, 0xc000_003e, 160, 302);
        the_core_limit_stays(&program, 0x4000_0003, 75, 340);
        // x86_64's 75 is fdatasync and i386's 160 is sched_get_priority_min.
        assert_eq!(run_whole(&program, 0xc000_003e, 75, [CORE, 0, 0]), ALLOW);
        assert_eq!(run_whole(&program, 0x4000_0003, 160, [CORE, 0, 0]), ALLOW);
    }

    /// aarch64's block, run through the interpreter on any machine: the generic table's
    /// numbers (`asm-generic/unistd.h`).
    #[test]
    fn the_aarch64_block_refuses_the_same_calls() {
        let program = decode_bytes(&encode(&instructions(&[super::AARCH64])));
        let aarch64 = 0xc000_00b7;
        // add_key, request_key, keyctl, io_uring_setup, io_uring_enter, io_uring_register.
        for nr in [217, 218, 219, 425, 426, 427] {
            assert_eq!(run(&program, aarch64, nr, [0, 0]), NO_SUCH_CALL, "{nr}");
        }
        // socket (198) with AF_RXRPC and AF_ALG, then AF_INET.
        for family in [33, 38] {
            assert_eq!(run(&program, aarch64, 198, [family, 0]), NO_SUCH_FAMILY);
        }
        assert_eq!(run(&program, aarch64, 198, [2, 0]), ALLOW);
        // ioctl (29).
        assert_eq!(run(&program, aarch64, 29, [3, ADD_KEY]), NO_SUCH_IOCTL);
        for request in OTHER_IOCTLS {
            assert_eq!(run(&program, aarch64, 29, [3, request]), ALLOW);
        }
        // read (63), openat (56), and the calls beside the refused ones.
        for nr in [63, 56, 216, 220, 424, 428] {
            assert_eq!(run(&program, aarch64, nr, [38, ADD_KEY]), ALLOW, "{nr}");
        }
        // setrlimit (164) and prlimit64 (261).
        the_core_limit_stays(&program, aarch64, 164, 261);
        // x86_64's audit architecture against this block alone is killed.
        assert_eq!(run(&program, 0xc000_003e, 0, [0, 0]), KILL_PROCESS);
    }
}

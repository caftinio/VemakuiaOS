// Tests moved from src/seccomp.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn default_blocklist_compiles_with_valid_jumps() {
    let prog = SeccompFilterBuilder::default_dangerous()
        .compile_bpf()
        .expect("compile_bpf");
    let len = prog.len();
    assert!(len > DEFAULT_BLOCKED_SYSCALLS.len() + 6);
    for (i, insn) in prog.iter().enumerate() {
        if (insn.code & 0x07) == BPF_JMP {
            assert!(i + 1 + usize::from(insn.jt) < len, "jt out of bounds at {i}");
            assert!(i + 1 + usize::from(insn.jf) < len, "jf out of bounds at {i}");
        }
    }
}

#[test]
fn lookup_syscall_names() {
    assert!(syscall_nr_by_name("io_uring_setup").is_some());
    assert!(syscall_nr_by_name("ptrace").is_some());
    assert!(syscall_nr_by_name("nonexistent_syscall").is_none());
}

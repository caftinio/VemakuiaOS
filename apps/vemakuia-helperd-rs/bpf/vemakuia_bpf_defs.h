/* SPDX-License-Identifier: GPL-2.0 */
#ifndef VEMAKUIA_BPF_DEFS_H
#define VEMAKUIA_BPF_DEFS_H

#define SEC(NAME) __attribute__((section(NAME), used))

#define __uint(name, val) int (*name)[val]
#define __type(name, val) typeof(val) *name

#ifndef __always_inline
#define __always_inline inline __attribute__((always_inline))
#endif

#define BPF_ANY 0
#define BPF_NOEXIST 1
#define BPF_EXIST 2
#define BPF_F_NO_PREALLOC (1U << 0)
#define BPF_LOCAL_STORAGE_GET_F_CREATE (1ULL << 0)

#ifndef NULL
#define NULL ((void *)0)
#endif

#ifndef true
#define true 1
#define false 0
#endif

/* Standard BPF helper definitions (self-contained, no libbpf-dev headers required) */
static void *(* const bpf_map_lookup_elem)(void *map, const void *key) = (void *)1;
static long (* const bpf_map_update_elem)(void *map, const void *key, const void *value, __u64 flags) = (void *)2;
static long (* const bpf_map_delete_elem)(void *map, const void *key) = (void *)3;
static __u64 (* const bpf_ktime_get_ns)(void) = (void *)5;
static __u32 (* const bpf_get_smp_processor_id)(void) = (void *)8;
static __u64 (* const bpf_get_current_pid_tgid)(void) = (void *)14;
static void *(* const bpf_task_storage_get)(void *map, struct task_struct *task, void *value, __u64 flags) = (void *)156;
static long (* const bpf_strncmp)(const char *s1, __u32 s1_sz, const char *s2) = (void *)182;
static long (* const bpf_probe_read_kernel)(void *dst, __u32 size, const void *unsafe_ptr) = (void *)113;
static long (* const bpf_probe_read_kernel_str)(void *dst, __u32 size, const void *unsafe_ptr) = (void *)115;
static void *(* const bpf_ringbuf_reserve)(void *ringbuf, __u64 size, __u64 flags) = (void *)131;
static void (* const bpf_ringbuf_submit)(void *data, __u64 flags) = (void *)132;

/* Context unpacking macros for BPF struct_ops trampoline ABI (u64 *ctx) */
#define ___vemakuia_cat(a, b) a##b
#define ___vemakuia_apply(fn, n) ___vemakuia_cat(fn, n)
#define ___vemakuia_nth(_, _1, _2, _3, _4, _5, _6, _7, _8, N, ...) N
#define ___vemakuia_narg(...) ___vemakuia_nth(_, ##__VA_ARGS__, 8, 7, 6, 5, 4, 3, 2, 1, 0)

#define ___vemakuia_cast0()           ctx
#define ___vemakuia_cast1(x)          ___vemakuia_cast0(), ctx[0]
#define ___vemakuia_cast2(x, args...) ___vemakuia_cast1(args), ctx[1]
#define ___vemakuia_cast3(x, args...) ___vemakuia_cast2(args), ctx[2]
#define ___vemakuia_cast4(x, args...) ___vemakuia_cast3(args), ctx[3]
#define ___vemakuia_cast5(x, args...) ___vemakuia_cast4(args), ctx[4]
#define ___vemakuia_cast6(x, args...) ___vemakuia_cast5(args), ctx[5]
#define ___vemakuia_cast7(x, args...) ___vemakuia_cast6(args), ctx[6]
#define ___vemakuia_cast8(x, args...) ___vemakuia_cast7(args), ctx[7]
#define ___vemakuia_cast(args...)     ___vemakuia_apply(___vemakuia_cast, ___vemakuia_narg(args))(args)

#define VEMAKUIA_BPF_PROG(name, args...)                                           \
    name(unsigned long long *ctx);                                             \
    static __always_inline typeof(name(0))                                     \
    ____##name(unsigned long long *ctx, ##args);                               \
    typeof(name(0)) name(unsigned long long *ctx)                              \
    {                                                                          \
        _Pragma("GCC diagnostic push")                                         \
        _Pragma("GCC diagnostic ignored \"-Wint-conversion\"")                  \
        _Pragma("GCC diagnostic ignored \"-Wunused-parameter\"")               \
        return ____##name(___vemakuia_cast(args));                                 \
        _Pragma("GCC diagnostic pop")                                          \
    }                                                                          \
    static __always_inline typeof(name(0))                                     \
    ____##name(unsigned long long *ctx, ##args)

#define BPF_STRUCT_OPS(name, args...)                                          \
    SEC("struct_ops/" #name)                                                   \
    VEMAKUIA_BPF_PROG(name, ##args)

#define BPF_STRUCT_OPS_SLEEPABLE(name, args...)                                \
    SEC("struct_ops.s/" #name)                                                 \
    VEMAKUIA_BPF_PROG(name, ##args)

/* CO-RE relocatable enum value lookup (handles kernel 6.14/6.17 vs 7.0/7.3+ flag shifts) */
#define vemakuia_enum(type, val) \
    ((__u64)__builtin_preserve_enum_value(*(typeof(type) *)val, 1))
#define vemakuia_enum_exists(type, val) \
    __builtin_preserve_enum_value(*(typeof(type) *)val, 0)

/* Linux 7.3+ SCX_ENQ_IMMED CO-RE flavor (resolves to 0 on <=7.2 kernels without reloc failure) */
enum scx_enq_flags___v73 {
    SCX_ENQ_IMMED___v73 = 1ULL << 33,
};

static __always_inline __u64 vemakuia_immed_flag(void)
{
    if (vemakuia_enum_exists(enum scx_enq_flags___v73, SCX_ENQ_IMMED___v73))
        return vemakuia_enum(enum scx_enq_flags___v73, SCX_ENQ_IMMED___v73);
    return 0ULL;
}

/* True when a __weak __ksym kfunc resolved on the running kernel (dead branch otherwise). */
#define bpf_ksym_exists(sym) ({                                                \
    _Static_assert(!__builtin_constant_p(!!sym), #sym " should be marked as __weak"); \
    !!sym;                                                                     \
})

/* Wraparound-safe 64-bit timestamp/vtime comparison */
static __inline bool vtime_before(__u64 a, __u64 b) {
    return (__s64)(a - b) < 0;
}

#endif /* VEMAKUIA_BPF_DEFS_H */

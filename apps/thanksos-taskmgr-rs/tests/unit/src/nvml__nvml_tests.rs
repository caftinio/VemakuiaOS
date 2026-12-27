// Tests moved from src/nvml.rs (module `nvml_tests`). Compiled only in test builds.
#[test]
fn test_drm_scan_reads_pcie_link_of_nvidia_rs_card() {
    let root = std::env::temp_dir().join(format!("thanksos-tm-pcie-{}", std::process::id()));
    let dev = root.join("sys/class/drm/card0/device");
    std::fs::create_dir_all(&dev).unwrap();
    std::fs::write(dev.join("vendor"), "0x10de\n").unwrap();
    std::fs::write(dev.join("uevent"), "DRIVER=nvidia_rs\nPCI_SLOT_NAME=0000:2b:00.0\n").unwrap();
    std::fs::write(dev.join("boot_vga"), "1\n").unwrap();
    std::fs::write(dev.join("current_link_speed"), "16.0 GT/s PCIe\n").unwrap();
    std::fs::write(dev.join("current_link_width"), "16\n").unwrap();
    let cards = super::DrmScanner::with_sysroot(root.clone()).sample_drm_cards(1.0, false, 1 << 20);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(cards.len(), 1);
    assert_eq!((cards[0].pcie_gen, cards[0].pcie_width), (4, 16));
    assert_ne!(cards[0].has & super::GPU_HAS_PCIE, 0);
}

use super::*;

#[test]
fn test_query_nvml_vec_retries_on_insufficient_size() {
    let mut calls = 0usize;
    let out: Vec<u32> = query_nvml_vec(2, 256, |buf, n| {
        calls += 1;
        if buf.len() < 10 {
            *n = 10;
            return NVML_ERROR_INSUFFICIENT_SIZE;
        }
        for (i, slot) in buf.iter_mut().take(10).enumerate() {
            *slot = (i as u32) + 100;
        }
        *n = 10;
        NVML_SUCCESS
    });
    assert_eq!(calls, 2);
    assert_eq!(out.len(), 10);
    assert_eq!(out[0], 100);
    assert_eq!(out[9], 109);
}

#[test]
fn test_nvml_compute_procs_and_nvenc_engine_overwrite_and_merge_reprefix() {
    let mut procs = HashMap::new();
    let gfx = vec![NvmlProcInfo {
        pid: 100,
        used_gpu_memory: 512 * 1024 * 1024,
        ..Default::default()
    }];
    let compute = vec![NvmlProcInfo {
        pid: 200,
        used_gpu_memory: 2048 * 1024 * 1024,
        ..Default::default()
    }];
    let utils = vec![
        NvmlProcUtil {
            pid: 100,
            time_stamp: 1000,
            sm_util: 3,
            enc_util: 42,
            dec_util: 0,
            mem_util: 10,
        },
        // Subsequent idle sample in same batch must NOT clobber active Video Encode
        NvmlProcUtil {
            pid: 100,
            time_stamp: 2000,
            sm_util: 0,
            enc_util: 0,
            dec_util: 0,
            mem_util: 0,
        },
        NvmlProcUtil {
            pid: 200,
            time_stamp: 2000,
            sm_util: 77,
            enc_util: 0,
            dec_util: 0,
            mem_util: 40,
        },
        NvmlProcUtil {
            pid: 300,
            time_stamp: 2500,
            sm_util: 1,
            enc_util: 0,
            dec_util: 25,
            mem_util: 5,
        },
    ];
    let mut last_ts = 0;
    apply_nvml_proc_samples(0, &mut procs, &gfx, &compute, &utils, &mut last_ts);
    assert_eq!(last_ts, 2500);
    assert_eq!(procs[&100].sm_pct, 42);
    assert_eq!(procs[&100].engine, "GPU 0 - Video Encode");
    assert_eq!(procs[&200].sm_pct, 77);
    assert_eq!(procs[&200].vram_kb, 2048 * 1024);
    assert_eq!(procs[&200].engine, "GPU 0 - Compute");
    assert_eq!(procs[&300].sm_pct, 25);
    assert_eq!(procs[&300].engine, "GPU 0 - Video Decode");

    // Hybrid laptop: Intel iGPU = GPU 0, NVIDIA dGPU = GPU 1 -> merge_gpus re-prefixes dGPU procs!
    let igpu = GpuSample {
        available: true,
        driver: "i915".into(),
        slot: "0000:00:02.0".into(),
        is_igpu: true,
        ..Default::default()
    };
    let nv_drm = GpuSample {
        available: true,
        driver: "nvidia".into(),
        slot: "0000:01:00.0".into(),
        ..Default::default()
    };
    let nv_nvml = GpuSample {
        available: true,
        driver: "595.0".into(),
        slot: "0000:01:00.0".into(),
        is_nvml: true,
        procs,
        ..Default::default()
    };
    let merged = merge_gpus(vec![igpu, nv_drm], vec![nv_nvml]);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[1].index, 1);
    assert_eq!(merged[1].procs[&100].engine, "GPU 1 - Video Encode");

    // Rust GPU kernel driver (`nvidia_rs`) must merge with NVML by PCI slot into 1 GPU.
    let nv_rs_drm = GpuSample {
        available: true,
        driver: "nvidia_rs".into(),
        slot: "0000:2b:00.0".into(),
        boot_vga: true,
        ..Default::default()
    };
    let nv_rs_nvml = GpuSample {
        available: true,
        driver: "620.73.04".into(),
        slot: "0000:2b:00.0".into(),
        name: "NVIDIA GeForce RTX 4070 Ti".into(),
        is_nvml: true,
        ..Default::default()
    };
    let merged_rs = merge_gpus(vec![nv_rs_drm], vec![nv_rs_nvml]);
    assert_eq!(merged_rs.len(), 1);
    assert_eq!(merged_rs[0].index, 0);
    assert!(merged_rs[0].is_nvml);
    assert!(merged_rs[0].boot_vga);

    // The sysfs link wins over NVML, which reports width 0 under `nvidia_rs`.
    let link_drm = GpuSample {
        driver: "nvidia_rs".into(),
        slot: "0000:2b:00.0".into(),
        pcie_gen: 4,
        pcie_width: 16,
        has: GPU_HAS_PCIE,
        ..Default::default()
    };
    let link_nvml = GpuSample {
        slot: "0000:2b:00.0".into(),
        is_nvml: true,
        pcie_gen: 4,
        has: GPU_HAS_PCIE,
        ..Default::default()
    };
    let linked = merge_gpus(vec![link_drm], vec![link_nvml]);
    assert_eq!((linked[0].pcie_gen, linked[0].pcie_width), (4, 16));
    assert_eq!(merged[1].procs[&200].engine, "GPU 1 - Compute");
    assert_eq!(merged[1].procs[&300].engine, "GPU 1 - Video Decode");
}

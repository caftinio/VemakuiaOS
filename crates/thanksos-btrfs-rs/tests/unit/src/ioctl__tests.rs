// Tests moved from src/ioctl.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn numbers_match_the_encoder() {
    assert_eq!(SNAP_CREATE_V2, ioc(IOC_WRITE, BTRFS_IOCTL_MAGIC, 23, size_of::<VolArgsV2>()));
    assert_eq!(SNAP_DESTROY_V2, ioc(IOC_WRITE, BTRFS_IOCTL_MAGIC, 63, size_of::<VolArgsV2>()));
    assert_eq!(TREE_SEARCH, ioc(IOC_READ | IOC_WRITE, BTRFS_IOCTL_MAGIC, 17, size_of::<SearchArgs>()));
    assert_eq!(INO_LOOKUP, ioc(IOC_READ | IOC_WRITE, BTRFS_IOCTL_MAGIC, 18, size_of::<InoLookupArgs>()));
    assert_eq!(SUBVOL_GETFLAGS, ioc(IOC_READ, BTRFS_IOCTL_MAGIC, 25, size_of::<u64>()));
    assert_eq!(SUBVOL_SETFLAGS, ioc(IOC_WRITE, BTRFS_IOCTL_MAGIC, 26, size_of::<u64>()));
    assert_eq!(GET_SUBVOL_INFO, ioc(IOC_READ, BTRFS_IOCTL_MAGIC, 60, size_of::<SubvolInfo>()));
    assert_eq!(FS_INFO, ioc(IOC_READ, BTRFS_IOCTL_MAGIC, 31, size_of::<FsInfo>()));
}

#[test]
fn struct_sizes_and_union_member() {
    assert_eq!(size_of::<VolArgsV2>(), 4096);
    assert_eq!(size_of::<InoLookupArgs>(), 4096);
    assert_eq!(size_of::<SearchKey>(), 104);
    assert_eq!(size_of::<SearchHeader>(), 32);
    assert_eq!(size_of::<SearchArgs>(), 4096);
    assert_eq!(size_of::<SubvolInfo>(), 504);
    assert_eq!(size_of::<FsInfo>(), 1024);
    let mut a = VolArgsV2::zeroed();
    a.set_subvolid(0x0102_0304_0506_0708);
    assert_eq!(u64::from_ne_bytes(a.name[..8].try_into().unwrap()), 0x0102_0304_0506_0708);
    assert!(a.name[8..].iter().all(|b| *b == 0));
}

#[test]
fn tree_search_parser_extracts_root_item_with_and_without_backref() {
    let mut root_item = vec![0u8; 439];
    let gen: u64 = 12345;
    root_item[ROOT_ITEM_OFF_GENERATION..ROOT_ITEM_OFF_GENERATION + 8].copy_from_slice(&gen.to_le_bytes());
    root_item[ROOT_ITEM_OFF_FLAGS..ROOT_ITEM_OFF_FLAGS + 8].copy_from_slice(&ROOT_SUBVOL_RDONLY.to_le_bytes());
    root_item[ROOT_ITEM_OFF_GENERATION_V2..ROOT_ITEM_OFF_GENERATION_V2 + 8].copy_from_slice(&gen.to_le_bytes());
    let uuid = [0xaa; 16];
    let parent_uuid = [0xbb; 16];
    root_item[ROOT_ITEM_OFF_UUID..ROOT_ITEM_OFF_UUID + 16].copy_from_slice(&uuid);
    root_item[ROOT_ITEM_OFF_PARENT_UUID..ROOT_ITEM_OFF_PARENT_UUID + 16].copy_from_slice(&parent_uuid);

    let hdr1 = SearchHeader { transid: gen, objectid: 300, offset: gen, type_: ROOT_ITEM_KEY, len: root_item.len() as u32 };
    let hdr2 = SearchHeader { transid: gen, objectid: 300, offset: 258, type_: ROOT_BACKREF_KEY, len: 18 };
    let mut buf = Vec::new();
    // SAFETY: `hdr1` is a plain POD struct of 32 bytes.
    buf.extend_from_slice(unsafe { std::slice::from_raw_parts(&hdr1 as *const SearchHeader as *const u8, size_of::<SearchHeader>()) });
    buf.extend_from_slice(&root_item);
    // SAFETY: `hdr2` is a plain POD struct of 32 bytes.
    buf.extend_from_slice(unsafe { std::slice::from_raw_parts(&hdr2 as *const SearchHeader as *const u8, size_of::<SearchHeader>()) });
    buf.extend_from_slice(&[0u8; 18]);

    let mut acc = TreeSearchRootAccum::default();
    assert_eq!(parse_tree_search_root_page(300, 2, &buf, &mut acc), 2);
    assert!(acc.found_root_item);
    assert_eq!(acc.parent_id, 258);
    assert_eq!(acc.generation, gen);
    assert_eq!(acc.flags, ROOT_SUBVOL_RDONLY);
    assert_eq!(acc.uuid, uuid);
    assert_eq!(acc.parent_uuid, parent_uuid);

    // Even when ROOT_BACKREF_KEY is absent (which causes GET_SUBVOL_INFO to return ENOENT),
    // ROOT_ITEM_KEY alone still populates treeid/uuid/parent_uuid/generation/readonly.
    let mut acc_no_backref = TreeSearchRootAccum::default();
    assert_eq!(parse_tree_search_root_page(300, 1, &buf, &mut acc_no_backref), 1);
    assert!(acc_no_backref.found_root_item);
    assert_eq!(acc_no_backref.parent_id, 0);
    assert_eq!(acc_no_backref.uuid, uuid);
    assert_eq!(acc_no_backref.flags, ROOT_SUBVOL_RDONLY);
}

#[test]
fn readonly_bits_follow_the_uapi_headers() {
    // btrfs.h: #define BTRFS_SUBVOL_RDONLY (1ULL << 1)
    assert_eq!(SUBVOL_RDONLY, 2);
    // btrfs_tree.h: #define BTRFS_ROOT_SUBVOL_RDONLY (1ULL << 0)
    assert_eq!(ROOT_SUBVOL_RDONLY, 1);
    assert_eq!(SUBVOL_RDONLY & ROOT_SUBVOL_RDONLY, 0, "two different flag spaces, two different bits");
}

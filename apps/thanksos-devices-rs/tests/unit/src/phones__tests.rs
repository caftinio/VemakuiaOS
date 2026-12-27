// Tests moved from src/phones.rs (module `tests`). Compiled only in test builds.
    use super::*;

    #[test]
    fn test_parse_gio_volumes_filters_afc_docs() {
        let sample = "\
Volume(0): Phone Co Phone
  Type: GProxyVolume (GProxyVolumeMonitorMTP)
  ids:
   unix-device: '/dev/bus/usb/001/009'
  activation_root=mtp://Phone_Co_Phone_PC0001/
Mount(0): Phone Co Phone -> mtp://Phone_Co_Phone_PC0001/
Volume(1): Documents on Fruit Co Phone
  Type: GProxyVolume (GProxyVolumeMonitorAfc)
  activation_root=afc://00008110-001A2B3C0E12401E:3/
Volume(2): Fruit Co Phone
  Type: GProxyVolume (GProxyVolumeMonitorAfc)
  activation_root=afc://00008110-001A2B3C0E12401E/
Volume(3): Snap Co Camera
  Type: GProxyVolume (GProxyVolumeMonitorGPhoto2)
  ids:
   unix-device: '/dev/bus/usb/001/015'
  activation_root=gphoto2://[usb:001,015]/
";
        let devs = parse(sample);
        assert_eq!(devs.len(), 3);
        assert_eq!(devs[0].kind, "mtp");
        assert!(devs[0].mounted);
        assert_eq!(devs[0].serial, "PC0001");
        assert_eq!(devs[1].kind, "afc");
        assert_eq!(norm_serial(&devs[1].serial), "00008110001a2b3c0e12401e");
        assert_eq!(devs[2].kind, "gphoto2");
    }

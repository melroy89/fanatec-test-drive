use drive_wheel::usb;
#[test]
fn captured_gain_requires_both_coefficients_completions_and_stops() {
    let p =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/csl-dd-gain.usbmon");
    let e = usb::verify(&p, 7, 3, &[0, 1, 2, 1, 0]).unwrap();
    assert_eq!(e.transfers, 18);
    assert!(usb::verify(&p, 7, 3, &[4]).is_err());
    assert!(usb::verify(&p, 7, 4, &[0, 1, 2, 1, 0]).is_err());
}
#[test]
fn kernel_ioctl_size_matches_native_ff_effect() {
    assert_eq!(
        (linux_raw_sys::ioctl::EVIOCSFF >> 16) & 0x3fff,
        std::mem::size_of::<libc::ff_effect>() as u32
    );
    assert!(
        2 * std::mem::size_of::<libc::ff_condition_effect>()
            <= std::mem::size_of::<libc::ff_effect>() - std::mem::offset_of!(libc::ff_effect, u)
    );
}
#[test]
fn archived_sign_and_high_precision_vectors() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    usb::verify_signs(
        &dir.join("pr187-coefficient-signs.usbmon"),
        7,
        13,
        &[4],
        &[[0, 0], [0, 1], [1, 0], [1, 1]],
    )
    .unwrap();
    usb::verify(
        &dir.join("patched8-coefficient-scaling.usbmon"),
        7,
        13,
        &[0, 13, 26, 64],
    )
    .unwrap();
}

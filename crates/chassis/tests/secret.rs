#[test]
fn seal_then_open_returns_the_original_bytes() {
    let key = [9u8; 32];
    let sealed = chassis::seal(&key, b"password-material").unwrap();
    assert_ne!(&sealed[..], b"password-material");
    assert_eq!(chassis::open(&key, &sealed).unwrap(), b"password-material");
    let mut wrong = key;
    wrong[0] ^= 1;
    assert!(chassis::open(&wrong, &sealed).is_err());
}

#[test]
fn password_verify_uses_argon2() {
    let hash = chassis::hash_password("correct horse").unwrap();
    assert!(
        hash.starts_with("$argon2"),
        "hash should be an argon2 encoding, got {hash}"
    );
    assert!(chassis::verify_password("correct horse", &hash).unwrap());
    assert!(!chassis::verify_password("wrong horse", &hash).unwrap());
}

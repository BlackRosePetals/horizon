use super::*;

#[test]
fn an_older_server_reads_the_side_before_the_lines() {
    let mut w = Writer::new();
    w.i64(0x0102_0304_0506_0708);
    for line in ["Hi", "", "x", ""] {
        w.string(line);
    }
    w.varint(1); // the front
    let out = sign_update(&w.data).unwrap();
    let mut expected = Writer::new();
    expected.i64(0x0102_0304_0506_0708);
    expected.bool(true);
    for line in ["Hi", "", "x", ""] {
        expected.string(line);
    }
    assert_eq!(out, expected.data);
    w.data.pop();
    w.varint(0); // the back
    assert_eq!(sign_update(&w.data).unwrap()[8], 0);
}

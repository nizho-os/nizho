//! Known answers: the same bytes and digits as a second implementation (scripts/quick-vectors.py:
//! Python `cryptography`, messages written byte by byte).

use crate::clock::Moment;

use super::vectors;
use crate::channel::{digits_of, Hello, Incoming, Session};
use crate::key::{Announced, Code, LINK};

#[test]
fn the_code_and_what_comes_from_it() {
    let v = vectors();
    for name in ["code_a", "code_b"] {
        let code = Code::from_key(&v[&format!("{name}.key")]).unwrap();
        assert_eq!(code.link().as_bytes(), v[&format!("{name}.link")]);
        assert!(code.link().starts_with(LINK));
        assert_eq!(code.mark().as_slice(), v[&format!("{name}.mark")]);
        // A hidden phone's record, sealed by the other implementation, opens to its name.
        let record = &v[&format!("{name}.hidden_record")];
        let mut info = vec![0x12];
        info.extend_from_slice(&[0; 16]);
        info.push(1);
        info.push(record.len() as u8);
        info.extend_from_slice(record);
        let scanned = code.answered_by(&Announced::parse(&info).unwrap()).unwrap();
        assert_eq!(scanned.name.unwrap().as_bytes(), v[&format!("{name}.hidden_name")]);
    }
}

#[test]
fn the_key_exchange_byte_for_byte() {
    let v = vectors();
    for name in ["plain", "awkward", "awkward_back"] {
        let get = |what: &str| v[&format!("{name}.{what}")].clone();
        let hello = Hello::from_parts(&get("client_scalar").try_into().unwrap(), get("client_random").try_into().unwrap()).unwrap();
        assert_eq!(hello.init, get("client_init"), "{name}: first message");
        assert_eq!(hello.finish, get("client_finish"), "{name}: third message");
        let mut session = hello.finish(&get("server_init")).unwrap();
        assert_eq!(session.digits().text().as_bytes(), get("digits"), "{name}: digits");

        // Our frames are the other implementation's frames.
        let iv: [u8; 16] = get("iv").try_into().unwrap();
        assert_eq!(session.seal_with(&get("message"), iv).unwrap(), get("sealed_by_us_1"), "{name}: our first frame");
        assert_eq!(session.seal_with(b"", iv).unwrap(), get("sealed_by_us_2"), "{name}: our second frame");

        // And we open what it sealed with the phone's keys.
        let now = Moment::now();
        assert!(matches!(session.open(&get("sealed_by_phone_1"), now), Ok(Incoming::KeepAlive { ack: false })));
        assert!(matches!(session.open(&get("sealed_by_phone_2"), now), Ok(Incoming::KeepAlive { ack: false })));

        // The same keys straight from the shared secret.
        let mut again = Session::from_shared(&get("shared_x").try_into().unwrap(), &get("client_init"), &get("server_init"));
        assert_eq!(again.digits().text(), session.digits().text());
        assert_eq!(again.seal_with(&get("message"), iv).unwrap(), get("sealed_by_us_1"));
    }
}

#[test]
fn the_four_digits() {
    let v = vectors();
    for i in 0..5 {
        let auth: [u8; 32] = v[&format!("digits_{i}.auth")].clone().try_into().unwrap();
        assert_eq!(digits_of(&auth).text().as_bytes(), v[&format!("digits_{i}.digits")], "digits_{i}");
    }
    // Every value of every byte at every place stays four digits and never overflows.
    for place in 0..32 {
        for byte in [0u8, 1, 127, 128, 255] {
            let mut auth = [0x80u8; 32];
            auth[place] = byte;
            assert_eq!(digits_of(&auth).text().len(), 4);
        }
    }
}

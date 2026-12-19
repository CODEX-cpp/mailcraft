// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! GHSA-mm4v-vcpc-w9r8: a Public key file the owner imports is the owner's word for the address
//! they gave, or the one address it names, and for no other. A file naming several addresses, a
//! correspondent's and the owner's own among them, never becomes the key mail to them is
//! encrypted to over their own, nor the owner's own copy, and the composer says it wasn't checked.
//! Every key and address is synthetic, made for these tests alone.

use mailcraft_charset::base64::STANDARD;
use mailcraft_model::digital_signature::SignatureFormat;
use mailcraft_model::public_keys::{KeySource, PublicKey};
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::encrypting::{Will, will_encrypt};

const NOW: i64 = 1_900_000_000;
const OWNER: &str = "ada@mail.example";
const MAYA: &str = "maya@lumen.example";
const CY: &str = "cy@example.net";
const MAYA_CERT: &[u8] = include_bytes!("../../../smime/testdata/maya.enc.der");
const OWNER_CERT: &[u8] = include_bytes!("../../../smime/testdata/owner.enc.der");
const MAYA_ASC: &[u8] = include_bytes!("../../../openpgp/testdata/maya.enc.asc");
const OWNER_ASC: &[u8] = include_bytes!("../../../openpgp/testdata/owner.enc.asc");
/// A self-signed certificate (CN=Cy; RSA-2048, for mail) whose alternative names are
/// cy@example.net, maya@lumen.example and ada@mail.example. Its private key was never kept.
const CY_CERT_B64: &str = "MIIDLDCCAhSgAwIBAgIBITANBgkqhkiG9w0BAQsFADANMQswCQYDVQQDDAJDeTAeFw0yNjEyMTkwMjA4MThaFw0zNjEyMTYwMjA4MThaMA0xCzAJBgNVBAMMAkN5MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAs2BNgyoJNArZANTnmFTpZZfMQswIBKgjsyH0LggqPHGKQTR7FJitUIGM/JaAiHSWH/pkTruMLrknw4SIWkm5ufCoQwmkdoT4AgpNUwiZSwZPg8zkx6sSSTnrHT5mMM4ctDMhHERLd73zn++TkUZLIC5eZRERtwAMVtckR9/YrDutVlj2WjswrnpJqtTd+3HYd5NSCq78N6iFkywSOwjAgNmfCiYzoGoTHz1QlujMxIqdH/xWrnLO1/sgVquNhEfynUSN5zlDw1h/TQslcmhOXoAS4jSaNmjpnicQgbql4JYB7IItSkslITYF6hhtu1K9raR0EX25b9YnkHGvuknrrwIDAQABo4GWMIGTMB0GA1UdDgQWBBRBnYgMpHdz21vc9E0MQxnLbAwVazAMBgNVHRMBAf8EAjAAMA4GA1UdDwEB/wQEAwIFoDATBgNVHSUEDDAKBggrBgEFBQcDBDA/BgNVHREEODA2gQ5jeUBleGFtcGxlLm5ldIESbWF5YUBsdW1lbi5leGFtcGxlgRBhZGFAbWFpbC5leGFtcGxlMA0GCSqGSIb3DQEBCwUAA4IBAQAXIJ5eCq5s7sVL6IiG/TD9kPyLmvWh3IltO/UFKDgA6KAMLBkaD+hhSZZG4nI/NM1LfgQ98nKv2WUkeRkfsq7KTlS3swS31gWiUu1oqIOsXpB/4wgo+HznU2caHsLtHbDAytk2phrCe8wiIkkDneB0saPFSRCbtUsoZp4EpjtLSkXRCvq7eGvHzED7dWtPLbuqf05isH/rc51bbzkvVIw4S9M+ZsCE01BUA8eBwnrykWtcuUWHH8SiPJjAakVf9dkgv02jNd2swTCsREMEFR8B7YML4Ks59Etg9eugdJyMojeFWf7/xDFLhkiwNkeP90lwVTPEpeRCtAXmqjx4bTFN";
/// An OpenPGP key (Ed25519 with an X25519 subkey for encrypting) with three User IDs of its
/// own: Maya <maya@lumen.example>, Cy <cy@example.net> and Ada <ada@mail.example>. Made with
/// GnuPG for these tests; its secret key was never kept.
const CY_ASC: &str = "-----BEGIN PGP PUBLIC KEY BLOCK-----

mDMEayZRVBYJKwYBBAHaRw8BAQdAonoq8yI8Vh6zOqZQy4cpVTQrOr6ixqdLSXpt
BzpGtKu0GU1heWEgPG1heWFAbHVtZW4uZXhhbXBsZT6ImQQTFgoAQRYhBJP3pj9o
V+q21ZK7kBR+9hFUSMgsBQJrJlFVAhsDBQkSuFzsBQsJCAcCAiICBhUKCQgLAgQW
AgMBAh4HAheAAAoJEBR+9hFUSMgsRRABAP/V76Q1Q3EKa+w43zOxkiX78jaEdLvC
qb5XjmXUzbHwAP9Q+fVTZ1U/adVDkQ7sJ56KZ6XYhtYrAcYybPICdzeADrQTQ3kg
PGN5QGV4YW1wbGUubmV0PoiZBBMWCgBBFiEEk/emP2hX6rbVkruQFH72EVRIyCwF
AmsmUVQCGwMFCRK4XOwFCwkIBwICIgIGFQoJCAsCBBYCAwECHgcCF4AACgkQFH72
EVRIyCy09AEAoLTPllB+Iy14BDQvPxw5SNgzcxWWJ5o6c/ugJ+/ro50A/2HWxjN8
nlEkFly389qkDpNtHNX/5Mh6HIektW8kMJACtBZBZGEgPGFkYUBtYWlsLmV4YW1w
bGU+iJkEExYKAEEWIQST96Y/aFfqttWSu5AUfvYRVEjILAUCayZRVQIbAwUJErhc
7AULCQgHAgIiAgYVCgkICwIEFgIDAQIeBwIXgAAKCRAUfvYRVEjILJenAP48flaB
U9wfjMu3pRL2GaDbukN1C90yoflL+u+zccqVRwEAhQvSI2dh47698QU1lN7F0+N/
+SCwctJsZUEe1hhWEgO4OARrJlFVEgorBgEEAZdVAQUBAQdAiOykS0b5mF3MZX1h
rVeR7teed5VX5sjYUDtSkA/mrFMDAQgHiH4EGBYKACYWIQST96Y/aFfqttWSu5AU
fvYRVEjILAUCayZRVQIbDAUJErhc6wAKCRAUfvYRVEjILIHwAP9xovr6Hj+fGrKw
9XnDQxDteN42hi2/lARR5zadpmyDSwEAx9xGIWt1a0UMVeLrlhhDSizeLUXSFUYj
dJlsX2IrnwE=
=cwRS
-----END PGP PUBLIC KEY BLOCK-----
";

fn cy_cert() -> Vec<u8> {
    STANDARD.decode(CY_CERT_B64).unwrap()
}

/// An IMAP account of the owner's, at ten thousand seconds before [`NOW`]; its id.
fn session() -> (Session, u64) {
    let mut s = Session::empty();
    s.clock.now = Some(NOW - 10_000);
    let a = s
        .run("account.add", &json!({"email": OWNER, "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    (s, a)
}

fn import(s: &mut Session, bytes: &[u8]) -> Value {
    s.run("keys.import", &json!({"name": "key", "data": STANDARD.encode(bytes)})).unwrap()
}

/// Maya's certificate, as one collected from her Digitally signed mail is kept.
fn collect_maya_cert(s: &mut Session) {
    let maya = PublicKey {
        format: SignatureFormat::Smime,
        data: std::sync::Arc::new(MAYA_CERT.to_vec()),
        fingerprint: "BB".repeat(32),
        not_after: 0,
        seen: NOW - 5_000,
        verified: false,
        source: KeySource::Collected,
    };
    assert!(s.mailbox.public_keys.add(MAYA, maya));
}

/// Maya's OpenPGP key, as one that came with her mail is kept.
fn collect_maya_pgp(s: &mut Session) {
    let key = mailcraft_openpgp::PublicKey::parse(MAYA_ASC).unwrap().into_iter().next().unwrap();
    let kept = crate::digital_signature::kept_pgp_key(&key, NOW - 5_000).unwrap();
    assert_eq!(kept.source, KeySource::Collected);
    assert!(s.mailbox.public_keys.add(MAYA, kept));
}

/// A message to `to` with Encrypt on, and what Send would do with it.
fn encrypted_to(s: &mut Session, account: u64, to: &str) -> Will {
    s.clock.now = Some(NOW);
    s.run("mail.new", &json!({"to": to, "subject": "Rota", "body": "for you alone", "account": account})).unwrap();
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    will_encrypt(s, s.compose.as_ref().unwrap())
}

fn key_of<'a>(will: &'a Will, address: &str) -> &'a [u8] {
    let Will::Encrypted { to, .. } = will else { panic!("not encrypted: {will:?}") };
    to.recipients.iter().find(|r| r.address == address).map(|r| r.key.as_slice()).unwrap_or_else(|| panic!("no key for {address}"))
}

fn own_key(will: &Will) -> &[u8] {
    let Will::Encrypted { to, .. } = will else { panic!("not encrypted: {will:?}") };
    let own: Vec<&[u8]> = to.recipients.iter().filter(|r| r.own).map(|r| r.key.as_slice()).collect();
    assert_eq!(own.len(), 1, "one own copy");
    own[0]
}

fn unverified(will: &Will) -> &[String] {
    let Will::Encrypted { unverified, .. } = will else { panic!("not encrypted: {will:?}") };
    unverified
}

/// A certificate naming a correspondent and the owner, imported with no address chosen (as the
/// window imports one): mail to Maya keeps her own key, the owner's own copy keeps the owner's
/// certificate, and the queued message holds neither as the file's.
#[test]
fn a_certificate_naming_several_addresses_takes_none_of_them_over() {
    let (mut s, a) = session();
    // The owner's own certificate, imported by them: one address, so their word for it.
    let own = import(&mut s, OWNER_CERT);
    assert_eq!(own["imported"][0]["address"], OWNER);
    assert_eq!(own["imported"][0]["confirmed"], true);
    collect_maya_cert(&mut s);

    let answer = import(&mut s, &cy_cert());
    let kept: Vec<(&str, bool)> =
        answer["imported"].as_array().unwrap().iter().map(|e| (e["address"].as_str().unwrap(), e["confirmed"].as_bool().unwrap())).collect();
    assert_eq!(kept, vec![(CY, false), (MAYA, false), (OWNER, false)], "kept, none as the owner's word");
    let cy = cy_cert();
    for address in [CY, MAYA, OWNER] {
        let k = s.mailbox.public_keys.of(address).iter().find(|k| k.data.as_slice() == cy.as_slice()).unwrap();
        assert_eq!(k.source, KeySource::Unconfirmed, "{address}");
        assert!(!k.is_owners(), "{address}");
    }
    let listed = s.run("keys.list", &json!({"address": MAYA})).unwrap();
    assert!(listed["keys"].as_array().unwrap().iter().any(|k| k["source"] == "unconfirmed"));

    let will = encrypted_to(&mut s, a, MAYA);
    assert_eq!(key_of(&will, MAYA), MAYA_CERT, "Maya's mail goes to Maya's own certificate");
    assert_eq!(own_key(&will), OWNER_CERT, "the owner's own copy is the owner's certificate");
    assert_eq!(unverified(&will), [MAYA.to_string()], "Maya's key came with mail, and the composer says so");
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    let plan = s.mailbox.message(id).unwrap().encrypt_with.clone().unwrap();
    assert!(plan.recipients.iter().all(|r| r.key.as_slice() != cy.as_slice()), "the file's key is in no queued plan");
}

/// The same file, when the owner had no certificate of their own kept: the owner's own copy is
/// left for the host to find (never the file's), and mail to the address only the file named is
/// encrypted to it with the unverified note.
#[test]
fn an_unconfirmed_key_is_never_the_owners_own_and_is_said_unchecked() {
    let (mut s, a) = session();
    import(&mut s, &cy_cert());
    let will = encrypted_to(&mut s, a, CY);
    let Will::Encrypted { to, unverified, .. } = &will else { panic!("not encrypted: {will:?}") };
    assert!(!to.recipients.iter().any(|r| r.own), "no own copy from the file");
    assert!(to.own_wanted(), "the host finds the owner's own key");
    assert_eq!(key_of(&will, CY), cy_cert().as_slice());
    assert_eq!(unverified, &[CY.to_string()]);
}

/// The OpenPGP form of the same: a key whose User IDs name Maya and the owner besides its own.
#[test]
fn an_openpgp_key_with_several_user_ids_takes_none_of_them_over() {
    let (mut s, a) = session();
    let own = import(&mut s, OWNER_ASC);
    assert_eq!(own["imported"][0]["confirmed"], true);
    collect_maya_pgp(&mut s);
    let own_fp = s.mailbox.public_keys.of(OWNER)[0].fingerprint.clone();
    let maya_fp = s.mailbox.public_keys.of(MAYA)[0].fingerprint.clone();

    let answer = import(&mut s, CY_ASC.as_bytes());
    let entries = answer["imported"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|e| e["confirmed"] == false && e["format"] == "openpgp"), "{answer}");
    let cy_fp = entries[0]["fingerprint"].as_str().unwrap().to_string();
    for address in [CY, MAYA, OWNER] {
        let k = s.mailbox.public_keys.of(address).iter().find(|k| k.fingerprint == cy_fp).unwrap();
        assert_eq!(k.source, KeySource::Unconfirmed, "{address}");
    }

    let will = encrypted_to(&mut s, a, MAYA);
    let Will::Encrypted { to, unverified, .. } = &will else { panic!("not encrypted: {will:?}") };
    assert_eq!(to.format, SignatureFormat::OpenPgp);
    let maya = to.recipients.iter().find(|r| r.address == MAYA).unwrap();
    assert_eq!(maya.fingerprint, maya_fp, "Maya's mail goes to Maya's own key");
    let own: Vec<&str> = to.recipients.iter().filter(|r| r.own).map(|r| r.fingerprint.as_str()).collect();
    assert_eq!(own, vec![own_fp.as_str()], "the owner's own copy is the owner's key");
    assert!(to.recipients.iter().all(|r| r.fingerprint != cy_fp));
    assert_eq!(unverified, &[MAYA.to_string()]);
}

/// What still is the owner's word: a file naming one address, and the address the owner gave for
/// a file naming several. Both are used before a collected key, without the unverified note.
#[test]
fn a_key_for_one_address_or_the_address_given_is_the_owners() {
    // One address: Maya's own certificate.
    let (mut s, a) = session();
    let v = import(&mut s, MAYA_CERT);
    assert_eq!(v["imported"].as_array().unwrap().len(), 1);
    assert_eq!(v["imported"][0]["address"], MAYA);
    assert_eq!(v["imported"][0]["confirmed"], true);
    assert_eq!(s.mailbox.public_keys.of(MAYA)[0].source, KeySource::Imported);
    let will = encrypted_to(&mut s, a, MAYA);
    assert_eq!(key_of(&will, MAYA), MAYA_CERT);
    assert!(unverified(&will).is_empty(), "the owner's own import needs no note");

    // Several addresses, and the owner said whose: theirs alone, the others not kept.
    let (mut s, a) = session();
    collect_maya_cert(&mut s);
    let v = s.run("keys.import", &json!({"data": CY_CERT_B64, "address": CY})).unwrap();
    assert_eq!(v["imported"].as_array().unwrap().len(), 1);
    assert_eq!(v["imported"][0]["address"], CY);
    assert_eq!(v["imported"][0]["confirmed"], true);
    assert_eq!(s.mailbox.public_keys.of(CY)[0].source, KeySource::Imported);
    assert_eq!(s.mailbox.public_keys.of(MAYA).len(), 1, "nothing kept for Maya");
    assert!(s.mailbox.public_keys.of(OWNER).is_empty(), "nothing kept for the owner");
    let will = encrypted_to(&mut s, a, CY);
    assert_eq!(key_of(&will, CY), cy_cert().as_slice());
    assert!(unverified(&will).is_empty());
}

/// A key kept unconfirmed becomes the owner's when they import it again for that address, and a
/// key that was the owner's for an address stays so when a file naming several brings it again.
#[test]
fn the_owners_word_for_an_address_stands_either_way_round() {
    let (mut s, _) = session();
    import(&mut s, &cy_cert());
    s.run("keys.import", &json!({"data": CY_CERT_B64, "address": MAYA})).unwrap();
    assert_eq!(s.mailbox.public_keys.of(MAYA)[0].source, KeySource::Imported);
    assert_eq!(s.mailbox.public_keys.of(CY)[0].source, KeySource::Unconfirmed);

    let (mut s, _) = session();
    s.run("keys.import", &json!({"data": CY_CERT_B64, "address": CY})).unwrap();
    let v = import(&mut s, &cy_cert());
    let cy = v["imported"].as_array().unwrap().iter().find(|e| e["address"] == CY).unwrap();
    assert_eq!(cy["confirmed"], true);
    assert_eq!(s.mailbox.public_keys.of(CY)[0].source, KeySource::Imported);
    assert_eq!(s.mailbox.public_keys.of(MAYA)[0].source, KeySource::Unconfirmed);
}

/// An unconfirmed key is no more than one that came with mail when two keys differ for one
/// address with nothing of the owner's: Send stops for the owner to choose, and the choice is
/// theirs.
#[test]
fn two_unconfirmed_keys_for_one_address_are_the_owners_to_choose_between() {
    let (mut s, a) = session();
    import(&mut s, &cy_cert());
    let other = PublicKey {
        format: SignatureFormat::Smime,
        data: std::sync::Arc::new(MAYA_CERT.to_vec()),
        fingerprint: "CC".repeat(32),
        not_after: 0,
        seen: NOW - 1,
        verified: false,
        source: KeySource::Unconfirmed,
    };
    assert!(s.mailbox.public_keys.add(MAYA, other));
    let will = encrypted_to(&mut s, a, MAYA);
    assert!(matches!(will, Will::Conflict { .. }), "{will:?}");
}

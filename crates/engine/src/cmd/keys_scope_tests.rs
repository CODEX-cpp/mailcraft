// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A Public key file the owner imports is the owner's word for the address they gave, or the one
//! address it names when that isn't the owner's own, and for no other. A file naming several
//! addresses, a correspondent's and the owner's own among them, never becomes the key mail to them is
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

/// Three self-signed certificates of one maker (CN=Cy; P-256, for mail), each naming one address:
/// cy@example.net, maya@lumen.example and ada@mail.example. Their private keys were never kept.
const THREE_PEM: &str = "-----BEGIN CERTIFICATE-----
MIIBiDCCAS6gAwIBAgIUPcwtkWv/KoXDOwb0IIPLwmSm6kkwCgYIKoZIzj0EAwIw
DTELMAkGA1UEAwwCQ3kwHhcNMjYxMjIzMjAyMzM0WhcNMzYxMjIwMjAyMzM0WjAN
MQswCQYDVQQDDAJDeTBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABNPxFsMpoHlH
HtcdzML0gZ87PQ9Tn4yV1mo8hglMJvXJo2zp7gBGwgyEuBT/fXd18x+mATtofVea
+6FHgxhaFDCjbDBqMB0GA1UdDgQWBBTbhX0nTMhSGIClBCo8rOi/pefBSzAMBgNV
HRMBAf8EAjAAMAsGA1UdDwQEAwIDiDATBgNVHSUEDDAKBggrBgEFBQcDBDAZBgNV
HREEEjAQgQ5jeUBleGFtcGxlLm5ldDAKBggqhkjOPQQDAgNIADBFAiEAsXlAtn5U
ILiBF+QktmDqkb9i6yXBwMgMSEmmU+Sn0l8CIChqvpyTI4mf/is5VDVDsEw0XGHU
gK7pFH1zFdS4ka7q
-----END CERTIFICATE-----
-----BEGIN CERTIFICATE-----
MIIBizCCATKgAwIBAgIUAwcmk3RiIr5bc1BKGSyvSgcLXj0wCgYIKoZIzj0EAwIw
DTELMAkGA1UEAwwCQ3kwHhcNMjYxMjIzMjAyMzM0WhcNMzYxMjIwMjAyMzM0WjAN
MQswCQYDVQQDDAJDeTBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABPJTjRILIDWF
8kGaERbDkLj0yngI6jb5pZaiQ6PzsL4OrE9taHQZJl6U28w1aY0QHq/Ra4quLtQt
r8KfvRDiIyujcDBuMB0GA1UdDgQWBBTM0Il/zWwvT0ZPgMzQSInII77OHDAMBgNV
HRMBAf8EAjAAMAsGA1UdDwQEAwIDiDATBgNVHSUEDDAKBggrBgEFBQcDBDAdBgNV
HREEFjAUgRJtYXlhQGx1bWVuLmV4YW1wbGUwCgYIKoZIzj0EAwIDRwAwRAIgAsFF
7c4Ft88ae4f3SP3A745pKhV1dyoMvhETGGpHLZMCIFHQ0xHWUj4UnVLzeJiWRglp
BLLt8H9JtGDTdVCgFk9C
-----END CERTIFICATE-----
-----BEGIN CERTIFICATE-----
MIIBijCCATCgAwIBAgIUD11SUnurLYFv/uKJp7F3ySegZMQwCgYIKoZIzj0EAwIw
DTELMAkGA1UEAwwCQ3kwHhcNMjYxMjIzMjAyMzM0WhcNMzYxMjIwMjAyMzM0WjAN
MQswCQYDVQQDDAJDeTBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABOgz9+8TYA+c
upBPVwd/9dezvfcGv6LEY1IAp9JWQ4R8AbCdnSspmZeClHNNU0pWZqOZOnF/Y9if
1XLiaDHlhOKjbjBsMB0GA1UdDgQWBBRO90GsxZJ6Mm2uKLx82YTR4/zcfzAMBgNV
HRMBAf8EAjAAMAsGA1UdDwQEAwIDiDATBgNVHSUEDDAKBggrBgEFBQcDBDAbBgNV
HREEFDASgRBhZGFAbWFpbC5leGFtcGxlMAoGCCqGSM49BAMCA0gAMEUCIFcOdebN
NrIUUS7Hkx5rh1QbSMl7DSnzoYfJauQjFy4JAiEAwIeZ3tE4wrwYLFCpchCtKsBY
aHLIJyBAtot6MLvt/Zc=
-----END CERTIFICATE-----
";
/// Three OpenPGP keys of one maker (Ed25519 with an X25519 subkey for encrypting), each with one
/// User ID: Cy <cy@example.net>, Maya <maya@lumen.example> and Ada <ada@mail.example>. Made with
/// GnuPG for these tests; their secret keys were never kept.
const THREE_ASC: &str = "-----BEGIN PGP PUBLIC KEY BLOCK-----

mDMEaywtxhYJKwYBBAHaRw8BAQdACaDdlpypf62mPdxJNQSokgQWz0fihAF8NPHX
/XZJhmm0E0N5IDxjeUBleGFtcGxlLm5ldD6ImQQTFgoAQRYhBIRibyYTQEJl7pU3
VRbMC691n4yzBQJrLC3GAhsDBQkSzAMABQsJCAcCAiICBhUKCQgLAgQWAgMBAh4H
AheAAAoJEBbMC691n4yzQmsA/ios/rvc0mQ8HZnBkfEe/ksnk6LP84LwGtUigC13
j4dgAQDB6B8K9qjxV3/+4Xg2UzexMd8fSnU+9GkxGa9ahFioCbg4BGssLcYSCisG
AQQBl1UBBQEBB0B2Re2gpAEM6FctemEIF4nvMHaC/KP8CfpZM9TzHTIkUQMBCAeI
fgQYFgoAJhYhBIRibyYTQEJl7pU3VRbMC691n4yzBQJrLC3GAhsMBQkSzAMAAAoJ
EBbMC691n4yzNUgA/iXpWOMlhBsC7I3a7UyX6mq1ngBiv/atz5uBSz/0miF3AQDj
ah454XE6TaFgYYfwJmuvll+1hsQhD+ehCwOWzcRIDpgzBGssLcYWCSsGAQQB2kcP
AQEHQDdLuQUCWl4Lx05yAzwaynL2D8DoXow6f5YEKDZToP0gtBlNYXlhIDxtYXlh
QGx1bWVuLmV4YW1wbGU+iJkEExYKAEEWIQR3tKUjFXiZrFG1+qwj+ChG54M+cwUC
aywtxgIbAwUJEswDAAULCQgHAgIiAgYVCgkICwIEFgIDAQIeBwIXgAAKCRAj+ChG
54M+czGeAPwKArDT4hzDnXyCIAhn+H9FmTkgPK1a57skZqHwN83uAwEA5q8TmFDO
x9AlwZM8DBDxhdz2A3Dmva6nKf86mQU1/wO4OARrLC3GEgorBgEEAZdVAQUBAQdA
paclk7v7G6mqxxKGOCGREYXpTxYMRNwZ/rZHgS+dlRcDAQgHiH4EGBYKACYWIQR3
tKUjFXiZrFG1+qwj+ChG54M+cwUCaywtxgIbDAUJEswDAAAKCRAj+ChG54M+c7/n
AQChmmyYm4Zy2pAzTSx5rX3nj5KK0DWxD1IIrBHYSdAl+AD/aKPf/IyG8cYlDM4T
yf3BKbRA2KiQfaOotF0riVGd/AiYMwRrLC3GFgkrBgEEAdpHDwEBB0CwYPUayDYt
eALsvc5vipNSCb0sa8EgqzmJBOO+ag0ZzrQWQWRhIDxhZGFAbWFpbC5leGFtcGxl
PoiZBBMWCgBBFiEEnm1rc2lwy4o61xWLBXKNuPTrHEsFAmssLcYCGwMFCRLMAwAF
CwkIBwICIgIGFQoJCAsCBBYCAwECHgcCF4AACgkQBXKNuPTrHEvO9gEAuJNrn6u9
tFWeQj16ZjVM5ywsHjbOzLs7BNL8YAd5FNEBAMtkb9sNWzXrKzGTKdHGeQvazmbj
LsFZXRxHWT8GlH0CuDgEaywtxhIKKwYBBAGXVQEFAQEHQHJWm4129pyrm+Tk/rAu
skXdcWI7TbEwejDq9wEbDeIEAwEIB4h+BBgWCgAmFiEEnm1rc2lwy4o61xWLBXKN
uPTrHEsFAmssLcYCGwwFCRLMAwAACgkQBXKNuPTrHEu9KgEA+QAaJW6HGat0iFTn
D6GCtYGc7l+g3NuYtf74ZUHLHa8A/jtiU/nfEOEz/RO5hKLqssFwoBnPecOlLz0o
8juKR/QD
=Oovy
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

/// The owner's own key, imported with their word for whose it is.
fn import_own(s: &mut Session, bytes: &[u8]) {
    let v = s.run("keys.import", &json!({"name": "key", "data": STANDARD.encode(bytes), "address": OWNER})).unwrap();
    assert_eq!(v["imported"].as_array().unwrap().len(), 1);
    assert_eq!((&v["imported"][0]["address"], &v["imported"][0]["confirmed"]), (&json!(OWNER), &json!(true)));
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
    import_own(&mut s, OWNER_CERT);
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
    import_own(&mut s, OWNER_ASC);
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

/// A file of several keys, each naming one address, is no more the owner's word than one key naming
/// them all: what is decided is decided for the file. In both formats.
#[test]
fn a_file_of_keys_for_one_address_each_takes_none_of_them_over() {
    for (format, file, own) in [(SignatureFormat::Smime, THREE_PEM, OWNER_CERT), (SignatureFormat::OpenPgp, THREE_ASC, OWNER_ASC)] {
        let (mut s, a) = session();
        import_own(&mut s, own);
        match format {
            SignatureFormat::Smime => collect_maya_cert(&mut s),
            SignatureFormat::OpenPgp => collect_maya_pgp(&mut s),
        }
        let (own_fp, maya_fp) = (s.mailbox.public_keys.of(OWNER)[0].fingerprint.clone(), s.mailbox.public_keys.of(MAYA)[0].fingerprint.clone());

        let answer = import(&mut s, file.as_bytes());
        let entries = answer["imported"].as_array().unwrap();
        assert_eq!(entries.len(), 3, "{answer}");
        assert!(entries.iter().all(|e| e["confirmed"] == false), "{answer}");
        for e in entries {
            let (address, fingerprint) = (e["address"].as_str().unwrap(), e["fingerprint"].as_str().unwrap());
            let k = s.mailbox.public_keys.of(address).iter().find(|k| k.fingerprint == fingerprint).unwrap();
            assert_eq!(k.source, KeySource::Unconfirmed, "{format:?} {address}");
        }

        let will = encrypted_to(&mut s, a, MAYA);
        let Will::Encrypted { to, .. } = &will else { panic!("not encrypted: {will:?}") };
        assert_eq!(to.format, format);
        let used: Vec<(&str, &str, bool)> = to.recipients.iter().map(|r| (r.address.as_str(), r.fingerprint.as_str(), r.own)).collect();
        assert_eq!(used, vec![(MAYA, maya_fp.as_str(), false), (OWNER, own_fp.as_str(), true)], "{format:?}: the keys kept before the file");
        assert_eq!(unverified(&will), [MAYA.to_string()], "{format:?}");
        let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
        let plan = s.mailbox.message(id).unwrap().encrypt_with.clone().unwrap();
        assert!(
            plan.recipients.iter().all(|r| entries.iter().all(|e| e["fingerprint"] != r.fingerprint.as_str())),
            "{format:?}: no key of the file is in a queued plan"
        );
    }
}

/// A key that names the owner's own address alone waits for their word: nothing but the owner makes
/// a key the one their own copies go to. The word given (`address`), it is, and over the one before.
#[test]
fn a_key_for_the_owners_own_address_alone_waits_for_their_word() {
    for (theirs, strangers) in [(OWNER_CERT, last_of(THREE_PEM, "CERTIFICATE")), (OWNER_ASC, Vec::new())] {
        let (mut s, a) = session();
        let answer = import(&mut s, theirs);
        assert_eq!(answer["imported"][0]["address"], OWNER);
        assert_eq!(answer["imported"][0]["confirmed"], false, "{answer}");
        assert_eq!(s.mailbox.public_keys.of(OWNER)[0].source, KeySource::Unconfirmed);
        import(&mut s, if theirs == OWNER_CERT { MAYA_CERT } else { MAYA_ASC });
        let will = encrypted_to(&mut s, a, MAYA);
        let Will::Encrypted { to, .. } = &will else { panic!("not encrypted: {will:?}") };
        assert!(to.own_wanted() && !to.recipients.iter().any(|r| r.own), "the host finds the owner's own key");

        import_own(&mut s, theirs);
        let own_fp = s.mailbox.public_keys.of(OWNER)[0].fingerprint.clone();
        let own_copy = |s: &Session| {
            let will = will_encrypt(s, s.compose.as_ref().unwrap());
            let Will::Encrypted { to, .. } = will else { panic!("not encrypted: {will:?}") };
            to.recipients.into_iter().filter(|r| r.own).map(|r| r.fingerprint).collect::<Vec<_>>()
        };
        assert_eq!(own_copy(&s), vec![own_fp.clone()]);
        // A stranger's certificate for the owner's address, imported later: theirs stays.
        if !strangers.is_empty() {
            s.clock.now = Some(NOW + 60);
            assert_eq!(import(&mut s, &strangers)["imported"][0]["confirmed"], false);
            assert_eq!(s.mailbox.public_keys.of(OWNER).len(), 2);
            assert_eq!(own_copy(&s), vec![own_fp]);
        }
    }
}

/// What the owner is asked about an agent's import says of every key and address what the import
/// then does: whether it is trusted, and which becomes the owner's own encryption key. Every kind of
/// file, with each address given and with none, on an empty store and on one where the owner has
/// vouched for some of the keys.
#[test]
fn the_question_says_of_every_key_what_the_import_does() {
    let files: [&[u8]; 8] = [MAYA_CERT, OWNER_CERT, &cy_cert(), THREE_PEM.as_bytes(), MAYA_ASC, OWNER_ASC, CY_ASC.as_bytes(), THREE_ASC.as_bytes()];
    let (mut trusted, mut own, mut not) = (0, 0, 0);
    for (n, file) in files.iter().enumerate() {
        for only in [None, Some(CY), Some(MAYA), Some(OWNER)] {
            for vouched in [None, Some(MAYA), Some(OWNER)] {
                let (mut s, _) = session();
                let mut params = json!({"data": STANDARD.encode(file)});
                if let Some(a) = vouched {
                    let mut earlier = params.clone();
                    earlier["address"] = json!(a);
                    if s.run("keys.import", &earlier).is_err() {
                        continue;
                    }
                }
                if let Some(a) = only {
                    params["address"] = json!(a);
                }
                let asked = crate::agent::describe(&s, "keys.import", &params);
                let Ok(answer) = s.run("keys.import", &params) else {
                    assert!(asked.contains("none of its keys is for an address"), "file {n}: {asked}");
                    continue;
                };
                let entries = answer["imported"].as_array().unwrap();
                for e in entries {
                    let address = e["address"].as_str().unwrap();
                    let digits = crate::digital_signature::fingerprint_digits(e["fingerprint"].as_str().unwrap());
                    let trust = match (e["confirmed"].as_bool().unwrap(), address == OWNER) {
                        (true, true) => "trusted, and becomes your own encryption key",
                        (true, false) => "trusted",
                        (false, _) => "not trusted",
                    };
                    let said =
                        format!("\u{201c}{address}\u{201d} ({} key …{}, {trust})", e["format"].as_str().unwrap(), &digits[digits.len() - 16..]);
                    assert!(asked.contains(&said), "file {n}, {only:?}, {vouched:?}: {said:?} isn't in {asked:?}");
                    match trust {
                        "trusted" => trusted += 1,
                        "not trusted" => not += 1,
                        _ => own += 1,
                    }
                }
                assert_eq!(asked.matches(" key …").count(), entries.len(), "every key and address, each once: {asked}");
            }
        }
    }
    assert!(trusted > 0 && own > 0 && not > 0, "{trusted} {own} {not}");
}

/// The certificates of one address in a file (a renewed one with the one before), not the owner's,
/// are still the owner's word: the file names nobody else.
#[test]
fn a_file_of_keys_for_one_address_alone_is_the_owners_word() {
    let (mut s, _) = session();
    let start = THREE_PEM.match_indices("-----BEGIN").nth(1).unwrap().0;
    let end = THREE_PEM.match_indices("-----BEGIN").nth(2).unwrap().0;
    let v = import(&mut s, format!("{}{}", pem(MAYA_CERT), &THREE_PEM[start..end]).as_bytes());
    let entries = v["imported"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{v}");
    assert!(entries.iter().all(|e| e["address"] == MAYA && e["confirmed"] == true), "{v}");
}

/// The last PEM block of `file`, whose label is `label`.
fn last_of(file: &str, label: &str) -> Vec<u8> {
    let begin = format!("-----BEGIN {label}-----");
    file.as_bytes()[file.rfind(&begin).unwrap()..].to_vec()
}

/// A key a file named without the owner's word, which then comes with that person's own mail, is as
/// good as any other that did: a stranger's key under their name stops Send for the owner to
/// choose, and doesn't take its place.
#[test]
fn an_unconfirmed_key_that_comes_with_mail_is_a_collected_one() {
    let (mut s, a) = session();
    import(&mut s, &[THREE_PEM.as_bytes(), b"\n", pem(MAYA_CERT).as_bytes()].concat());
    let kept = |s: &Session| s.mailbox.public_keys.of(MAYA).iter().find(|k| k.data.as_slice() == MAYA_CERT).cloned().unwrap();
    assert_eq!(kept(&s).source, KeySource::Unconfirmed);
    let came = PublicKey { source: KeySource::Collected, seen: NOW - 3, ..kept(&s) };
    s.mailbox.public_keys.add(MAYA, came);
    assert_eq!(kept(&s).source, KeySource::Collected);
    // The file's word for it again takes nothing back.
    import(&mut s, &[THREE_PEM.as_bytes(), b"\n", pem(MAYA_CERT).as_bytes()].concat());
    assert_eq!(kept(&s).source, KeySource::Collected);
    let will = encrypted_to(&mut s, a, MAYA);
    assert_eq!(key_of(&will, MAYA), MAYA_CERT, "not the file's other key for her");
}

/// An alias is an address of the owner's as the account's own is: a key nobody vouched for, from a
/// file or from mail, is never used for it.
#[test]
fn a_key_for_an_alias_of_the_owners_waits_for_their_word() {
    for source in [KeySource::Unconfirmed, KeySource::Collected] {
        let (mut s, a) = session();
        s.run("account.edit", &json!({"id": a, "senders": [{"email": MAYA, "alias": true}]})).unwrap();
        assert!(s.mailbox.is_owners(MAYA) && !s.mailbox.is_own_address(MAYA));
        import(&mut s, MAYA_CERT);
        let imported = s.mailbox.public_keys.of(MAYA)[0].clone();
        assert_eq!(imported.source, KeySource::Unconfirmed, "one address, and the owner's");
        s.mailbox.public_keys.remove(MAYA, &imported.fingerprint);
        s.mailbox.public_keys.add(MAYA, PublicKey { source, ..imported });
        assert!(matches!(encrypted_to(&mut s, a, MAYA), Will::Missing { .. }), "{source:?}");
    }
}

/// An agent's import that makes a key the owner's own is asked about in the window each time,
/// whatever it was allowed in advance; any other import is a change of settings as before.
#[test]
fn an_agent_never_sets_the_owners_own_key_without_their_yes() {
    use crate::agent::{Access, Class, Verdict, check, classify};
    let (s, _) = session();
    let own = |address: &str| json!({"data": CY_CERT_B64, "address": address});
    for address in [OWNER.to_string(), format!(" {} ", OWNER.to_uppercase())] {
        assert_eq!(classify(&s, "keys.import", &own(&address)), Access::Asked(Class::Settings), "{address}");
        assert!(matches!(check(&s, "keys.import", &own(&address), &Class::ALL), Verdict::Ask(Class::Settings, _)), "{address}");
    }
    for other in [own(MAYA), json!({"data": CY_CERT_B64})] {
        assert_eq!(classify(&s, "keys.import", &other), Access::Owner(Class::Settings));
        assert_eq!(check(&s, "keys.import", &other, &[Class::Settings]), Verdict::Run);
    }
}

/// `der` as a PEM certificate.
fn pem(der: &[u8]) -> String {
    format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", STANDARD.encode(der))
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! GHSA-mm4v-vcpc-w9r8: File › Options › Security's Import Public key says which addresses a key
//! was kept for, and apart, those of a key naming several that the owner didn't confirm. The
//! certificates are synthetic, made for these tests alone.

use crate::files::base64_lite::decode;
use mailcraft_model::public_keys::KeySource;
use serde_json::json;

use crate::people_view::testing;
use crate::security::{self, PURPOSE_PUBLIC};

/// A self-signed certificate for mail whose alternative names are cy@example.net,
/// maya@lumen.example and ada@mail.example.
const CY_CERT_B64: &str = "MIIDLDCCAhSgAwIBAgIBITANBgkqhkiG9w0BAQsFADANMQswCQYDVQQDDAJDeTAeFw0yNjEyMTkwMjA4MThaFw0zNjEyMTYwMjA4MThaMA0xCzAJBgNVBAMMAkN5MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAs2BNgyoJNArZANTnmFTpZZfMQswIBKgjsyH0LggqPHGKQTR7FJitUIGM/JaAiHSWH/pkTruMLrknw4SIWkm5ufCoQwmkdoT4AgpNUwiZSwZPg8zkx6sSSTnrHT5mMM4ctDMhHERLd73zn++TkUZLIC5eZRERtwAMVtckR9/YrDutVlj2WjswrnpJqtTd+3HYd5NSCq78N6iFkywSOwjAgNmfCiYzoGoTHz1QlujMxIqdH/xWrnLO1/sgVquNhEfynUSN5zlDw1h/TQslcmhOXoAS4jSaNmjpnicQgbql4JYB7IItSkslITYF6hhtu1K9raR0EX25b9YnkHGvuknrrwIDAQABo4GWMIGTMB0GA1UdDgQWBBRBnYgMpHdz21vc9E0MQxnLbAwVazAMBgNVHRMBAf8EAjAAMA4GA1UdDwEB/wQEAwIFoDATBgNVHSUEDDAKBggrBgEFBQcDBDA/BgNVHREEODA2gQ5jeUBleGFtcGxlLm5ldIESbWF5YUBsdW1lbi5leGFtcGxlgRBhZGFAbWFpbC5leGFtcGxlMA0GCSqGSIb3DQEBCwUAA4IBAQAXIJ5eCq5s7sVL6IiG/TD9kPyLmvWh3IltO/UFKDgA6KAMLBkaD+hhSZZG4nI/NM1LfgQ98nKv2WUkeRkfsq7KTlS3swS31gWiUu1oqIOsXpB/4wgo+HznU2caHsLtHbDAytk2phrCe8wiIkkDneB0saPFSRCbtUsoZp4EpjtLSkXRCvq7eGvHzED7dWtPLbuqf05isH/rc51bbzkvVIw4S9M+ZsCE01BUA8eBwnrykWtcuUWHH8SiPJjAakVf9dkgv02jNd2swTCsREMEFR8B7YML4Ks59Etg9eugdJyMojeFWf7/xDFLhkiwNkeP90lwVTPEpeRCtAXmqjx4bTFN";
const MAYA_CERT: &[u8] = include_bytes!("../../smime/testdata/maya.enc.der");

#[test]
fn importing_a_key_file_names_the_addresses_it_was_kept_for() {
    let mut w = testing::window("view.mail");
    security::picked(w.state_mut(), PURPOSE_PUBLIC, "/home/someone/cy.cer", Ok(decode(CY_CERT_B64).unwrap()));
    let (ok, said) = w.state().security.said.clone().unwrap();
    assert!(ok, "{said}");
    for address in ["cy@example.net", "maya@lumen.example", "ada@mail.example"] {
        assert!(said.contains(address), "{said}");
        let kept = w.state().session.mailbox.public_keys.of(address);
        assert_eq!(kept.len(), 1, "{address}");
        assert_eq!(kept[0].source, KeySource::Unconfirmed, "{address}");
    }
    assert!(said.contains("not confirmed by you"), "{said}");
    assert!(!said.contains("Public keys were imported"), "none of them is the owner's word: {said}");

    security::picked(w.state_mut(), PURPOSE_PUBLIC, "maya.cer", Ok(MAYA_CERT.to_vec()));
    let (ok, said) = w.state().security.said.clone().unwrap();
    assert!(ok);
    assert_eq!(said, "1 Public key was imported, for maya@lumen.example.");
}

#[test]
fn the_import_is_said_from_what_the_engine_answers() {
    let one = json!({"imported": [{"address": "maya@lumen.example", "confirmed": true}]});
    assert_eq!(security::imported_said(&one), "1 Public key was imported, for maya@lumen.example.");
    let mixed = json!({"imported": [
        {"address": "maya@lumen.example", "confirmed": true},
        {"address": "cy@example.net", "confirmed": false},
        {"address": "ada@mail.example"},
    ]});
    let said = security::imported_said(&mixed);
    assert!(
        said.starts_with(
            "1 Public key was imported, for maya@lumen.example. A key that names several addresses was kept for cy@example.net, ada@mail.example"
        ),
        "{said}"
    );
    let many: Vec<_> = (0..12).map(|i| json!({"address": format!("p{i}@example.org"), "confirmed": false})).collect();
    let said = security::imported_said(&json!({"imported": many}));
    assert!(said.contains("p7@example.org and 4 more"), "{said}");
    assert!(!said.contains("p8@example.org"), "{said}");
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Messages signed by GnuPG 2.4.9 for the tests of what a Digital signature covers, with keys made
//! for them and thrown away (`gpg --clearsign`, `--emit-version`, `--armor --detach-sign`):
//! invented people and text. No private key is in the repository.

/// Gina's Ed25519 key and Rhea's RSA one, and their fingerprints.
pub(crate) const GINA_ASC: &str = r#"-----BEGIN PGP PUBLIC KEY BLOCK-----

mDMEavOwABYJKwYBBAHaRw8BAQdAJYVvbRqVPT4PgQ83nGdiB7RGl4fLQZekBJ4d
OWh73EO0F0dpbmEgPGdpbmFAZXhhbXBsZS5vcmc+iJAEExYKADgWIQSzCcyVGt67
IVyRO+psJD3YjA5tKwUCavOwAAIbAwULCQgHAgYVCgkICwIEFgIDAQIeAQIXgAAK
CRBsJD3YjA5tK4xJAPoCczPC/FBUp+eiMoo5s6lmR6oGM4G9Uw76XoZu1C9iEgD/
VvshNt4iemZ82XzQZUjf13tyGymh69ok5WmfaO5iNgU=
=q7Et
-----END PGP PUBLIC KEY BLOCK-----
"#;
pub(crate) const GINA_FPR: &str = "B309CC951ADEBB215C913BEA6C243DD88C0E6D2B";
pub(crate) const RHEA_ASC: &str = r#"-----BEGIN PGP PUBLIC KEY BLOCK-----

mQENBGrzsAABCAC/MFRPqs0nuhI9VPl1ux4rREbzz55NclMjNBnp2krkD5BcF73I
WVYDekD8qdDPyhjOLE8oB7wRmQnFGzIo00S7rWojVfUXS/lXvRL1yYDJVPYFGLCU
ocmH34+453yLtJznYyaIpJvArEcKX1moBY/mMdWHKODhZGOVh8JSc83FwPo9ppQc
OZtHzaduzWqJuPIN/szHe4Qp9d9c5rbIps45IDGhlkQLpq4V6BIWiYwXu3Dz86AA
sWvhELwzMu8dPHDyIGSmUwuoeGi5jZW5nNGJJk4S34x4H5dh/Oml45QVmPS+bDsq
Evw09iOQITbiKLhEuVM9Vk5nDYG+AYh7ml3ZABEBAAG0F1JoZWEgPHJoZWFAZXhh
bXBsZS5vcmc+iQFOBBMBCgA4FiEEWJBWBFHDgJQE5ZiOQpGf/yO+ZicFAmrzsAAC
GwMFCwkIBwIGFQoJCAsCBBYCAwECHgECF4AACgkQQpGf/yO+ZifHfAf/TkvS0Dhw
yLecIhxjT0eiaLXfQhHzn0MlbzNpn9J7clxZ2VpgDl8sQFkFMm6wO7m/V3irnlWG
85759XkZRhYHS4o01nDA7yTwoK29nTj5Wtv6Ebk+IqvI+/UT3CiR09leyuL2X1CL
PN/Sx5fr75myEGC/KeB0WGYJ+wMANRJ+YNyWPgOTnAsmp12mvDARPcOxmjKARH4i
Nv02I/CZ9koO4Xvsl0y20RgehkqD7V6N1ZbrF8N+S6M2nJe4yQypT9XGOb0MScaU
fcYKcbs2Tb64SqLnW6jpLLqSkE+FvU+YhNLjm91GH/4J0S3LVkR4aXUkNOa0RXhM
dyt+RBLJMVML5A==
=ahGa
-----END PGP PUBLIC KEY BLOCK-----
"#;
pub(crate) const RHEA_FPR: &str = "5890560451C3809404E5988E42919FFF23BE6627";
/// A text with lines GnuPG escapes and characters that aren't ASCII, signed inline by Gina, and by
/// Rhea with a `Version:` line. (Each ends its last line in white space, which isn't signed.)
pub(crate) const GINA_CLEAR: &str = r#"-----BEGIN PGP SIGNED MESSAGE-----
Hash: SHA512

Hello Bob,

- - the café costs 10 €
- -- 
- From Gina, with love   

-----BEGIN PGP SIGNATURE-----

iIcEARYKAC8WIQSzCcyVGt67IVyRO+psJD3YjA5tKwUCavOwABEcZ2luYUBleGFt
cGxlLm9yZwAKCRBsJD3YjA5tK1K2AP9OapXpXNcAMOrGvodC6Jq0RfSw0EOQpjus
MmNG36A5TAD9Ghc/nLM3GY1PiaYY4vu0Ul3I5Ws3NEjYny0qhgrnsgo=
=KDyc
-----END PGP SIGNATURE-----
"#;
pub(crate) const RHEA_CLEAR: &str = r#"-----BEGIN PGP SIGNED MESSAGE-----
Hash: SHA512

Hello Bob,

- - the café costs 10 €
- -- 
- From Gina, with love   

-----BEGIN PGP SIGNATURE-----
Version: GnuPG v2

iQFFBAEBCgAvFiEEWJBWBFHDgJQE5ZiOQpGf/yO+ZicFAmrzsAARHHJoZWFAZXhh
bXBsZS5vcmcACgkQQpGf/yO+ZiewdAf/XEhQRq1dsy1bkfx0aP7lROwoICjDnEsd
Fse7JLoBqALSoQmvKtNq3/R8lRDthL1GNAzJVsPAjMCUsanLigunPmKT+JQ8MzPc
/E39ACEVJIG0d+VLxuPpi5HICyqcnKKAWQrTUtfFrgZn/KcDXCyLiki7zj6RwIPb
FnAuYRkkqV+Y6rGFR0BHrkEecxCsXcZBRQQavHjGu554GAck+y/QnkMMof0Ktffp
n1bwFnWVK4V9phDdk6UX1+zdDQAlbEGzcHzWD1dmhsjFMs8YxQwaHpbBWIFeXFAQ
FA/0zaqrmVmlmOYqDw9oWU5Qjf2qvBPJrvCZEHqvjsKg3xBbBJIXdg==
=GFUO
-----END PGP SIGNATURE-----
"#;
/// A text and Gina's signature of it, binary, in base64: what an encryption held.
pub(crate) const INSIDE: &str = "Pay 10 € to the café.\n";
pub(crate) const INSIDE_SIGNATURE: &str = "iIcEABYKAC8WIQSzCcyVGt67IVyRO+psJD3YjA5tKwUCavOwABEcZ2luYUBleGFtcGxlLm9yZwAKCRBsJD3YjA5tKzLGAPwMLUQOB/QFq8gA3H4VcfM/8P93bPzdOP3QeJpEsItsoAD/aoFybiOIuH4iqo3l1MZp2gcmombndwbWkbaTlk4POQ8=";
/// A PGP/MIME message of Gina's: text and HTML, a picture the HTML shows, and a file.
pub(crate) const INVOICE: &str = r#"From: Gina <gina@example.org>
To: bob@example.org
Subject: Invoice
Message-ID: <invoice@example.org>
MIME-Version: 1.0
Content-Type: multipart/signed; micalg=pgp-sha512;
 protocol="application/pgp-signature"; boundary="=-s"

This is an OpenPGP/MIME signed message (RFC 4880 and 3156)
--=-s
Content-Type: multipart/mixed; boundary="=-m"

--=-m
Content-Type: multipart/related; boundary="=-r"

--=-r
Content-Type: multipart/alternative; boundary="=-a"

--=-a
Content-Type: text/plain; charset=utf-8

Pay 10 EUR to the shop.
--=-a
Content-Type: text/html; charset=utf-8

<p>Pay 10 EUR to the shop.</p><img src="cid:logo@example.org">
--=-a--
--=-r
Content-Type: image/png; name="logo.png"
Content-Transfer-Encoding: base64
Content-ID: <logo@example.org>
Content-Disposition: inline; filename="logo.png"

iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==
--=-r--
--=-m
Content-Type: application/pdf; name="invoice.pdf"
Content-Transfer-Encoding: base64
Content-Disposition: attachment; filename="invoice.pdf"

JVBERi0xLjQgcGF5IHRoZSBzaG9wIDEwIEVVUgo=
--=-m--

--=-s
Content-Type: application/pgp-signature; name="OpenPGP_signature.asc"
Content-Description: OpenPGP digital signature
Content-Disposition: attachment; filename="OpenPGP_signature"

-----BEGIN PGP SIGNATURE-----

iIcEABYKAC8WIQSzCcyVGt67IVyRO+psJD3YjA5tKwUCavOwABEcZ2luYUBleGFt
cGxlLm9yZwAKCRBsJD3YjA5tK2Y8AP96CbbNwgXe643IGTF0aZAa0VAKpE4zGG3p
xRH6csCpRgD+MJo19m0R6Xf20XXnX0YGr1Xh4n8xs3jN4LTdDkHPxAI=
=b6Y0
-----END PGP SIGNATURE-----

--=-s--
"#;

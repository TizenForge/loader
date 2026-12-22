# Package signing

## Certificates

`tizenforge-sign` and the `sign` attribute of the package from `lib.nativeApp` sign with the folder in `TV_SIGN_DIR`, which holds `author.p12`, `distributor.p12` and the file `password`. The one password unlocks both certificates. Without `TV_SIGN_DIR`, they sign with the public development certificates in `nix/sign/certificates`:

- `author.p12` is the sample author certificate of [vitalets/docker-tizen-webos-sdk](https://github.com/vitalets/docker-tizen-webos-sdk), with the password `developer`. Samsung issued it, and it expired in July 2021.
- `distributor.p12` is the Tizen Public Distributor Signer of Tizen Studio, with the password `tizenpkcs12passfordsigner`.

Everybody has the private keys of these certificates, so any package with the same package ID can replace an app that they signed. The S90C of this project installs packages with these certificates. A TV without root was not tested, and it can refuse them.

Apps2Samsung signs each package again with the certificate of its user.

To make your own certificates, you need an author certificate and a distributor certificate from Samsung. Make them with the [Certificate Manager of Tizen Studio](https://developer.samsung.com/smarttv/develop/getting-started/setting-up-sdk/creating-certificates.html) or with [Apps2Samsung](https://github.com/Apps2Samsung/Apps2Samsung). Both need a Samsung account.

- The distributor certificate lists the DUIDs of your TVs, at most 50. The TV refuses a package if its DUID is not in the list. `sdb shell 0 getduid` shows the DUID of a TV in Developer Mode.
- A self-signed distributor certificate does not work.
- Keep a backup of the author certificate and its password. The TV refuses an update from another author with the error `118,-12`.
- For a new TV, make only a new distributor certificate.

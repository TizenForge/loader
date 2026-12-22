# tizenforge-sign signs a package for a TV with TV_SIGN_DIR, or with the public development certificates.
{
  runCommand,
  makeWrapper,
  python3,
  openssl,
}:
runCommand "tizenforge-sign"
  {
    nativeBuildInputs = [ makeWrapper ];
    meta.mainProgram = "tizenforge-sign";
  }
  ''
    mkdir -p $out/share/tizenforge-sign $out/bin
    cp -r ${./certificates} $out/share/tizenforge-sign/certificates
    cp ${./tizen_sign.py} $out/share/tizenforge-sign/tizen_sign.py
    cp ${./sign.py} $out/share/tizenforge-sign/sign.py
    cp ${./LICENSE-tizen-sign} $out/share/tizenforge-sign/LICENSE-tizen-sign
    makeWrapper ${python3}/bin/python3 $out/bin/tizenforge-sign \
      --add-flags "-I $out/share/tizenforge-sign/sign.py" \
      --prefix PATH : ${openssl}/bin
  ''

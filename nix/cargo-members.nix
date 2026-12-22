# Map Cargo package names to directories. Accept explicit members and directory/*.
{ lib }:
root:
let
  manifest = lib.importTOML (root + "/Cargo.toml");
  expand =
    member:
    if lib.hasSuffix "/*" member then
      let
        parent = lib.removeSuffix "/*" member;
        dirs = lib.filterAttrs (_: type: type == "directory") (builtins.readDir (root + "/${parent}"));
      in
      map (name: "${parent}/${name}") (lib.attrNames dirs)
    else
      [ member ];
  excluded = lib.concatMap expand (manifest.workspace.exclude or [ ]);
  folders = lib.unique (
    lib.optional (manifest ? package) "." ++ lib.concatMap expand (manifest.workspace.members or [ ])
  );
  member = dir: !(lib.elem dir excluded) && builtins.pathExists (root + "/${dir}/Cargo.toml");
  entry = dir: lib.nameValuePair (lib.importTOML (root + "/${dir}/Cargo.toml")).package.name dir;
in
lib.listToAttrs (map entry (lib.filter member folders))

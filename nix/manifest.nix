{ lib }:
{
  packageId,
  version,
  apps,
  privileges,
  appType ? "dotnet",
  apiVersion ? "4",
  profile ? "tv-samsung",
}:
let
  xml = lib.replaceStrings [ "&" "<" ">" "\"" ] [ "&amp;" "&lt;" "&gt;" "&quot;" ];
  indent = depth: map (line: lib.strings.replicate depth "    " + line);
  privilegeUrl = p: if lib.hasInfix "://" p then p else "http://tizen.org/privilege/${p}";
  appLines =
    app:
    let
      element = if app.service then "service-application" else "ui-application";
      attributes =
        if app.service then
          ''taskmanage="false" nodisplay="true" on-boot="${lib.boolToString app.onBoot}" auto-restart="${lib.boolToString app.autoRestart}"''
        else
          ''taskmanage="${
            lib.boolToString (if app.taskmanage == null then !app.nodisplay else app.taskmanage)
          }" nodisplay="${lib.boolToString app.nodisplay}" splash-screen-display="${lib.boolToString app.splashScreen}" launch_mode="single"'';
    in
    [
      ''<${element} appid="${xml app.appId}" exec="${xml app.exec}" type="${xml appType}" multiple="false"''
    ]
    ++ indent 4 [ "${attributes}>" ]
    ++ indent 1 (
      [ "<label>${xml app.name}</label>" ]
      ++ lib.optional (app.icon != null) "<icon>${app.icon}</icon>"
      ++ [ ''<metadata key="tizenforge.loader.library" value="${xml app.libraryName}"/>'' ]
      ++ lib.optional (
        app.context != null && app.context != "owner"
      ) ''<metadata key="tizenforge.loader.context" value="${xml app.context}"/>''
      # Without this key, the TV shows "No Network Connection" in place of the app while the network is down.
      ++ lib.mapAttrsToList (key: value: ''<metadata key="${xml key}" value="${xml value}"/>'') (
        {
          "http://samsung.com/tv/metadata/use.network" = "false";
        }
        # vd_appinstall ignores on-boot, but it keeps metadata, so Startup reads this key.
        // lib.optionalAttrs (app.service && app.onBoot) {
          "http://tizenforge.github.io/metadata/on-boot" = "true";
        }
        // app.metadata
      )
    )
    ++ [ "</${element}>" ];
  privilegeLines = lib.optionals (privileges != [ ]) (
    [ "<privileges>" ]
    ++ indent 1 (map (p: "<privilege>${xml (privilegeUrl p)}</privilege>") privileges)
    ++ [ "</privileges>" ]
  );
in
builtins.toFile "tizen-manifest.xml" (
  lib.concatMapStrings (line: line + "\n") (
    [
      ''<?xml version="1.0" encoding="UTF-8"?>''
      ''<manifest xmlns="http://tizen.org/ns/packages" api-version="${xml apiVersion}" package="${packageId}" version="${version}">''
    ]
    ++ indent 1 ([ ''<profile name="${xml profile}"/>'' ] ++ lib.concatMap appLines apps ++ privilegeLines)
    ++ [ "</manifest>" ]
  )
)

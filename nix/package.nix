{
  lib,
  craneLib,
}:
let
  root = ../.;

  sources = craneLib.fileset.commonCargoSources root;

  args = {
    src = lib.fileset.toSource {
      inherit root;
      fileset = sources;
    };
    strictDeps = true;
  };

  cargoVendorDir = craneLib.vendorCargoDeps args;

  locked = builtins.readFile ../Cargo.lock;
  workspace = builtins.filter (package: !(package ? source)) (builtins.fromTOML locked).package;
  entry = name: version: ''
    name = "${name}"
    version = "${version}"
  '';
  unversionedLock =
    let
      versioned = map (package: entry package.name package.version) workspace;
      unversioned = map (package: entry package.name "0.0.0") workspace;
    in
    assert lib.assertMsg (lib.all (lib.flip lib.hasInfix locked) versioned)
      "Cargo.lock lays out phoebe's own entry differently than expected";
    builtins.toFile "Cargo.lock" (builtins.replaceStrings versioned unversioned locked);

  # its name, version and vendored sources are given, so crane never reads
  # this generated source while evaluating
  cargoArtifacts = craneLib.buildDepsOnly (
    removeAttrs args [ "src" ]
    // {
      inherit cargoVendorDir;
      pname = "phoebe";
      version = "0.0.0";
      dummySrc = craneLib.mkDummySrc (
        args
        // {
          src = lib.fileset.toSource {
            inherit root;
            fileset = lib.fileset.difference sources ../Cargo.lock;
          };
          cargoLock = unversionedLock;
          cleanCargoTomlFilter =
            path:
            craneLib.filters.cargoTomlDefault path
            &&
              path != [
                "package"
                "version"
              ];
        }
      );
    }
  );

  # the tests also read the web app's contract and types, the skill, and the
  # stores' recorded answers, which building phoebe never needs
  checkArgs = args // {
    inherit cargoArtifacts;
    src = lib.fileset.toSource {
      inherit root;
      fileset = lib.fileset.unions [
        sources
        ../contract/web.json
        ../contract/push.json
        ../contract/problems.json
        ../skills
        ../web/src/lib/wire/types.ts
        ../src/web/live/test/recorded
      ];
    };
  };
in
craneLib.buildPackage (
  args
  // {
    inherit cargoArtifacts;

    doCheck = false;

    postInstall = ''
      mkdir -p $out/share/phoebe
      cp -r --no-preserve=mode ${../skills} $out/share/phoebe/skills
    '';

    passthru.checks = {
      test = craneLib.cargoTest checkArgs;
      clippy = craneLib.cargoClippy (
        args
        // {
          inherit cargoArtifacts;
          cargoClippyExtraArgs = "--all-targets -- --deny warnings";
        }
      );
      fmt = craneLib.cargoFmt { inherit (args) src; };
    };

    meta = {
      description = "Observability for a Nix fleet: every machine and service, their metrics, logs and alerts";
      homepage = "https://github.com/GustavoWidman/phoebe";
      license = lib.licenses.mit;
      mainProgram = "phoebe";
    };
  }
)

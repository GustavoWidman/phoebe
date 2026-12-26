{
  pkgs,
  lib,
  self,
  nix-darwin,
}:
{
  rules = import ./rules-check.nix { inherit pkgs lib self; };

  nix-fmt =
    pkgs.runCommandLocal "phoebe-nix-fmt"
      {
        src = lib.fileset.toSource {
          root = ../.;
          fileset = lib.fileset.fileFilter (file: file.hasExt "nix" && file.name != ".bun.nix") ../.;
        };
        nativeBuildInputs = [ pkgs.nixfmt ];
      }
      ''
        find $src -name '*.nix' -exec nixfmt --check {} +
        touch $out
      '';

  # the workflows and their scripts: actionlint for what is wrong, zizmor for what is unsafe
  workflows =
    pkgs.runCommandLocal "phoebe-workflows"
      {
        src = lib.fileset.toSource {
          root = ../.;
          fileset = ../.github;
        };
        nativeBuildInputs = with pkgs; [
          actionlint
          shellcheck
          zizmor
        ];
      }
      ''
        cd $src
        actionlint .github/workflows/*.yml
        grep -rlZ '^#!/usr/bin/env bash' .github/scripts | xargs -0 shellcheck
        zizmor --offline --no-progress --min-severity medium .github
        touch $out
      '';
}
// lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
  nixos = pkgs.testers.runNixOSTest (import ./test.nix { inherit self; });
}
// lib.optionalAttrs pkgs.stdenv.hostPlatform.isDarwin {
  darwin-module = import ./darwin-check.nix { inherit pkgs self nix-darwin; };
}

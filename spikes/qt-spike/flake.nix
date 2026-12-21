# SPDX-License-Identifier: GPL-3.0-or-later
# Spike-only dev shell (M7 S0): the root flake's nixpkgs pin plus the Qt 6 packages that
# Q1 would add to the root dev shell. Not part of the workspace.
{
  description = "Lento Qt 6 spike (S0)";
  inputs.nixpkgs.url = "nixpkgs/f4a03c008967841f2a0b3cb7c436fc6fc31671f6";
  outputs = { self, nixpkgs }:
    let
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      qtPkgs = with pkgs; [
        qt6.qtbase qt6.qtdeclarative qt6.qtwayland qt6.qtsvg
        kdePackages.qqc2-desktop-style kdePackages.qqc2-breeze-style kdePackages.breeze
        kdePackages.kirigami kdePackages.qt6ct kdePackages.kiconthemes kdePackages.sonnet
        kdePackages.kcolorscheme kdePackages.frameworkintegration kdePackages.plasma-integration
      ];
    in {
      devShells.x86_64-linux.default = pkgs.mkShell {
        packages = with pkgs; [
          rustc cargo clippy rustfmt pkg-config mold
          xvfb-run at-spi2-core python3 imagemagick
        ] ++ qtPkgs;
        QMAKE = "${pkgs.qt6.qtbase}/bin/qmake";
        # Qt in nixpkgs finds plugins and QML modules only through these paths (wrapQtAppsHook
        # does this for packages); the dev shell sets them by hand.
        QT_PLUGIN_PATH = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/qt-6/plugins") qtPkgs;
        QML_IMPORT_PATH = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/qt-6/qml") qtPkgs;
        QML2_IMPORT_PATH = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/qt-6/qml") qtPkgs;
        CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS = "-C link-arg=-fuse-ld=mold";
      };
    };
}

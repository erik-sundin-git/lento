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
        kdePackages.kirigami.unwrapped kdePackages.qt6ct kdePackages.kiconthemes kdePackages.sonnet
        kdePackages.kcolorscheme kdePackages.kguiaddons kdePackages.frameworkintegration kdePackages.plasma-integration
      ];
      # qmake in qt6.qtbase only reports qtbase's own prefix, so cxx-qt-build cannot find the
      # .prl files of Quick/QuickControls2 (qtdeclarative). qt6.env merges the modules into
      # one prefix with its own qmake.
      qtEnv = pkgs.qt6.env "qt-spike-qt" (with pkgs.qt6; [ qtbase qtdeclarative qtwayland qtsvg ]);
    in {
      devShells.x86_64-linux.default = pkgs.mkShell {
        packages = with pkgs; [
          rustc cargo clippy rustfmt pkg-config mold
          xvfb-run at-spi2-core python3 imagemagick mesa vulkan-loader sccache
        ] ++ qtPkgs ++ [ qtEnv ];
        # Qt in nixpkgs finds plugins and QML modules only through these paths (wrapQtAppsHook
        # does this for packages); the dev shell sets them by hand.
        QT_PLUGIN_PATH = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/qt-6/plugins") qtPkgs;
        QML_IMPORT_PATH = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/qt-6/qml") qtPkgs;
        QML2_IMPORT_PATH = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/qt-6/qml") qtPkgs;
        # qtbase's setup hook exports QMAKE itself, so override it after the hooks ran.
        shellHook = ''
          export QMAKE=${qtEnv}/bin/qmake
          # Software renderers for snapshots (S5): lavapipe (Vulkan) and llvmpipe (EGL/GL).
          export LAVAPIPE_ICD=$(echo ${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.*.json)
          # (kdePackages.kirigami is a wrapper with no lib/; its QML lives in .unwrapped.)
          # One pinned font for host/vps-identical snapshots.
          export FONTCONFIG_FILE=${pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; }}
          export MESA_EGL_VENDOR=${pkgs.mesa}/share/glvnd/egl_vendor.d/50_mesa.json
        '';
        CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS = "-C link-arg=-fuse-ld=mold";
      };
    };
}

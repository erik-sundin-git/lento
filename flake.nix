{
  description = "lento - clean-room music slow-downer (GUI + CLI)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
      # Libraries loaded at runtime by cpal and Qt's platform plugins (dlopen'd, so they must be on LD_LIBRARY_PATH).
      # Qt 6 for `apps/gui` (ADR 0012). Build inputs only: the KDE style packages (kirigami, qqc2
      # styles, kguiaddons) stay out, they add ~100 `-isystem` dirs to every C++ compile.
      qtPkgsOf = pkgs: with pkgs.qt6; [ qtbase qtdeclarative qtwayland qtsvg ];
      # qtbase's qmake reports only qtbase's prefix, so cxx-qt-build would not find the .prl
      # files of Quick/QuickControls2; qt6.env merges the modules under one qmake (also
      # gives qmllint).
      qtEnvOf = pkgs: pkgs.qt6.env "lento-qt" (qtPkgsOf pkgs);
      runtimeLibsOf = pkgs: with pkgs; [
        alsa-lib pipewire libjack2 dbus
        libxkbcommon wayland vulkan-loader libGL
        libx11 libxcursor libxi libxrandr
      ];
    in {
      # `nix build` / `nix run .#lento-gui`: the CLI and the Qt 6 GUI, wrapped with the runtime libs.
      packages = forAll (pkgs:
        let
          lento = pkgs.rustPlatform.buildRustPackage {
            pname = "lento";
            version = "master"; # store name `lento-master`; `cargo xtask release` writes the release version, set it back to "master" after the tag
            src = pkgs.lib.cleanSourceWith {
              src = ./.;
              filter = path: type:
                let rel = pkgs.lib.removePrefix (toString ./. + "/") (toString path);
                in !(builtins.elem rel [ "spikes" "docs" "dist" "target" ".git" ".claude" ]);
            };
            cargoLock.lockFile = ./Cargo.lock;
            cargoBuildFlags = [ "-p" "lento-cli" "-p" "lento-gui" "--features" "lento-cli/mp3" ]; # MP3 export on in the package (ADR 0007)
            doCheck = false; # `cargo xtask check` is the test gate
            nativeBuildInputs = [ pkgs.pkg-config pkgs.cmake pkgs.rustPlatform.bindgenHook pkgs.qt6.wrapQtAppsHook pkgs.mold ];
            dontUseCmakeConfigure = true; # cmake is only for a -sys crate build script
            buildInputs = [ pkgs.rubberband pkgs.alsa-lib pkgs.pipewire pkgs.libjack2 ] ++ qtPkgsOf pkgs;
            # cxx-qt-build finds the merged Qt modules through this qmake (see qtEnvOf).
            # qtbase's setup hook exports its own QMAKE, so set ours right before the build.
            preBuild = ''
              export QMAKE=${qtEnvOf pkgs}/bin/qmake
              # The cxx-qt initialiser archives are linked with --whole-archive, which rustc's
              # default gold linker drops (undefined `cxx_qt_init_*`); mold links them.
              export RUSTFLAGS="''${RUSTFLAGS:-} -C link-arg=-fuse-ld=mold"
            '';
            # wrapQtAppsHook wraps every binary in bin/ (Qt plugin and QML paths) with these too.
            preFixup = ''
              qtWrapperArgs+=(
                --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (runtimeLibsOf pkgs)}
                --set-default ORT_DYLIB_PATH ${pkgs.onnxruntime}/lib/libonnxruntime.so
              )
            '';
            postInstall = ''
              install -Dm644 packaging/linux/io.github.erik_sundin_git.Lento.desktop $out/share/applications/io.github.erik_sundin_git.Lento.desktop
              install -Dm644 packaging/linux/io.github.erik_sundin_git.Lento.metainfo.xml $out/share/metainfo/io.github.erik_sundin_git.Lento.metainfo.xml
              install -Dm644 packaging/icons/lento.svg $out/share/icons/hicolor/scalable/apps/io.github.erik_sundin_git.Lento.svg
              install -Dm644 LICENSE $out/share/licenses/lento/LICENSE
              cp -r packaging/licenses/. $out/share/licenses/lento/
            '';
            meta = {
              description = "Music slow-downer: change speed without changing pitch, loops, practice tools";
              license = pkgs.lib.licenses.gpl3Plus;
              mainProgram = "lento";
              platforms = pkgs.lib.platforms.linux;
            };
          };
          # `lento-watch` (scripts/watch): live build/test progress of host checks, vps runs and CI.
          lento-watch = pkgs.stdenvNoCC.mkDerivation {
            pname = "lento-watch";
            version = "0.1.0";
            src = ./scripts;
            nativeBuildInputs = [ pkgs.makeWrapper ];
            installPhase = ''
              install -Dm755 watch $out/bin/lento-watch
              wrapProgram $out/bin/lento-watch \
                --prefix PATH : ${pkgs.lib.makeBinPath (with pkgs; [ bash coreutils findutils gnused gnugrep gawk openssh gh libnotify ncurses ])} \
                --set-default GH_REPO erik-sundin-git/lento
            '';
            meta = {
              description = "Live build/test progress for Lento development (host, vps, CI)";
              license = pkgs.lib.licenses.gpl3Plus;
              mainProgram = "lento-watch";
            };
          };
        in {
          inherit lento lento-watch;
          default = lento;
        });

      apps = forAll (pkgs: {
        lento-gui = { type = "app"; program = "${self.packages.${pkgs.system}.lento}/bin/lento-gui"; };
        lento = { type = "app"; program = "${self.packages.${pkgs.system}.lento}/bin/lento"; };
        watch = { type = "app"; program = "${self.packages.${pkgs.system}.lento-watch}/bin/lento-watch"; };
      });

      devShells = forAll (pkgs:
        let
          runtimeLibs = runtimeLibsOf pkgs;
          qtPkgs = qtPkgsOf pkgs;
          qtEnv = qtEnvOf pkgs;
        in {
          default = pkgs.mkShell {
            packages = with pkgs; [
              # Build/test progress view (`lento-watch`, from scripts/watch).
              self.packages.${pkgs.system}.lento-watch
              # Rust toolchain
              rustc cargo clippy rustfmt rust-analyzer cargo-deny cargo-cyclonedx
              # Flatpak packaging (`cargo xtask flatpak-sources`, M6-04).
              flatpak-builder flatpak-builder-tools
              # Native build
              pkg-config clang llvmPackages.libclang cmake
              # Audio / DSP
              rubberband
              # Stem separation runtime, loaded with dlopen by `ort` (ADR 0008).
              onnxruntime
              # Tooling
              git git-lfs reuse jq
              # Test-fixture generation only (spikes, xtask fixtures). Never linked.
              ffmpeg fdk-aac-encoder
              # Software Vulkan (lavapipe) for the headless Qt goldens. Not forced:
              # set VK_DRIVER_FILES=$LAVAPIPE_ICD to use only it.
              mesa
              # Release 0.1 packaging: dist tarball (patchelf) and .desktop validation.
              desktop-file-utils appstream patchelf
              # Faster dev/test builds: the mold linker and the nextest runner (owner, 2026-12-02).
              mold cargo-nextest
              # Compiler cache shared by every worktree: dependencies compile once (owner, 2026-12-02).
              sccache
              # Qt GUI (ADR 0012) and its headless tests: Xvfb, software GL/Vulkan (mesa above).
              xvfb-run
            ] ++ qtPkgs ++ [ qtEnv ] ++ runtimeLibs;

            # Qt in nixpkgs finds plugins and QML modules only through these paths
            # (wrapQtAppsHook does this for packages).
            QT_PLUGIN_PATH = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/qt-6/plugins") qtPkgs;
            QML_IMPORT_PATH = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/qt-6/qml") qtPkgs;
            QML2_IMPORT_PATH = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/qt-6/qml") qtPkgs;

            shellHook = ''
              export LAVAPIPE_ICD=$(echo ${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.*.json)
              # qtbase's setup hook exports QMAKE itself, so override it after the hooks ran.
              export QMAKE=${qtEnv}/bin/qmake
              # Qt tests only (apps/gui sets them on its child processes, not shell-wide): one
              # pinned font and mesa's EGL for host/vps-identical renders (spike S5).
              export LENTO_QT_TEST_FONTCONFIG=${pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; }}
              export LENTO_QT_TEST_EGL_VENDOR=${pkgs.mesa}/share/glvnd/egl_vendor.d/50_mesa.json
              # Agent worktrees and CI start cold: incremental output cannot be cached by sccache,
              # so turn it off there; the owner's long-lived checkout keeps fast incremental rebuilds.
              case "$PWD" in */.claude/worktrees/*) export CARGO_INCREMENTAL=0 ;; esac
            '';

            LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;
            RUST_BACKTRACE = "1";
            # `ort` load-dynamic: the system onnxruntime (ADR 0008); no download at build time.
            ORT_DYLIB_PATH = "${pkgs.onnxruntime}/lib/libonnxruntime.so";
            # Link with mold in the dev shell only; `nix build` keeps the default linker.
            CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS = "-C link-arg=-fuse-ld=mold";
            RUSTC_WRAPPER = "sccache";
          };
        });
    };
}

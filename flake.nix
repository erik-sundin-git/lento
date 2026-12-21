{
  description = "lento - clean-room music slow-downer (GUI + CLI)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
      # Libraries loaded at runtime by winit/wgpu/cpal (dlopen'd, so they must be on LD_LIBRARY_PATH).
      runtimeLibsOf = pkgs: with pkgs; [
        alsa-lib pipewire libjack2 dbus
        libxkbcommon wayland vulkan-loader libGL
        libx11 libxcursor libxi libxrandr
      ];
    in {
      # `nix build` / `nix run .#lento-gui` (release 0.1; binaries wrapped with the GUI runtime libs).
      packages = forAll (pkgs:
        let
          lento = pkgs.rustPlatform.buildRustPackage {
            pname = "lento";
            version = "1.0.0-rc3";
            src = pkgs.lib.cleanSourceWith {
              src = ./.;
              filter = path: type:
                let rel = pkgs.lib.removePrefix (toString ./. + "/") (toString path);
                in !(builtins.elem rel [ "spikes" "docs" "dist" "target" ".git" ".claude" ]);
            };
            cargoLock.lockFile = ./Cargo.lock;
            cargoBuildFlags = [ "-p" "lento-cli" "-p" "lento-gui" "--features" "lento-cli/mp3" ]; # MP3 export on in the package (ADR 0007)
            doCheck = false; # `cargo xtask check` is the test gate
            nativeBuildInputs = [ pkgs.pkg-config pkgs.cmake pkgs.rustPlatform.bindgenHook pkgs.makeWrapper ];
            dontUseCmakeConfigure = true; # cmake is only for a -sys crate build script
            buildInputs = [ pkgs.rubberband pkgs.alsa-lib pkgs.pipewire pkgs.libjack2 ];
            postInstall = ''
              for b in lento lento-gui; do
                wrapProgram $out/bin/$b \
                  --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (runtimeLibsOf pkgs)} \
                  --set-default ORT_DYLIB_PATH ${pkgs.onnxruntime}/lib/libonnxruntime.so
              done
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
              # Software Vulkan (lavapipe) for headless egui_kittest snapshots. Not forced:
              # set VK_DRIVER_FILES=$LAVAPIPE_ICD to use only it (ADR 0004).
              mesa
              # Release 0.1 packaging: dist tarball (patchelf) and .desktop validation.
              desktop-file-utils appstream patchelf
              # Faster dev/test builds: the mold linker and the nextest runner (owner, 2026-12-02).
              mold cargo-nextest
              # Compiler cache shared by every worktree: dependencies compile once (owner, 2026-12-02).
              sccache
            ] ++ runtimeLibs;

            shellHook = ''
              export LAVAPIPE_ICD=$(echo ${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.*.json)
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

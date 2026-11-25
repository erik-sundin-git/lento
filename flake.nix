{
  description = "slowdown - clean-room music slow-downer (GUI + CLI)";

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
      # `nix build` / `nix run .#slowdown-gui` (release 0.1; binaries wrapped with the GUI runtime libs).
      packages = forAll (pkgs:
        let
          slowdown = pkgs.rustPlatform.buildRustPackage {
            pname = "slowdown";
            version = "0.1.0";
            src = pkgs.lib.cleanSourceWith {
              src = ./.;
              filter = path: type:
                let rel = pkgs.lib.removePrefix (toString ./. + "/") (toString path);
                in !(builtins.elem rel [ "spikes" "docs" "dist" "target" ".git" ".claude" ]);
            };
            cargoLock.lockFile = ./Cargo.lock;
            cargoBuildFlags = [ "-p" "slowdown-cli" "-p" "slowdown-gui" "--features" "slowdown-cli/mp3" ]; # MP3 export on in the package (ADR 0007)
            doCheck = false; # `cargo xtask check` is the test gate
            nativeBuildInputs = [ pkgs.pkg-config pkgs.cmake pkgs.rustPlatform.bindgenHook pkgs.makeWrapper ];
            dontUseCmakeConfigure = true; # cmake is only for a -sys crate build script
            buildInputs = [ pkgs.rubberband pkgs.alsa-lib pkgs.pipewire pkgs.libjack2 ];
            postInstall = ''
              for b in slowdown slowdown-gui; do
                wrapProgram $out/bin/$b \
                  --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (runtimeLibsOf pkgs)}
              done
              install -Dm644 packaging/nix/slowdown-gui.desktop $out/share/applications/slowdown-gui.desktop
              install -Dm644 packaging/icons/slowdown.svg $out/share/icons/hicolor/scalable/apps/slowdown.svg
              install -Dm644 LICENSE $out/share/licenses/slowdown/LICENSE
              cp -r packaging/licenses/. $out/share/licenses/slowdown/
            '';
            meta = {
              description = "Music slow-downer: change speed without changing pitch, loops, practice tools";
              license = pkgs.lib.licenses.gpl3Plus;
              mainProgram = "slowdown";
              platforms = pkgs.lib.platforms.linux;
            };
          };
        in {
          inherit slowdown;
          default = slowdown;
        });

      apps = forAll (pkgs: {
        slowdown-gui = { type = "app"; program = "${self.packages.${pkgs.system}.slowdown}/bin/slowdown-gui"; };
        slowdown = { type = "app"; program = "${self.packages.${pkgs.system}.slowdown}/bin/slowdown"; };
      });

      devShells = forAll (pkgs:
        let
          runtimeLibs = runtimeLibsOf pkgs;
        in {
          default = pkgs.mkShell {
            packages = with pkgs; [
              # Rust toolchain
              rustc cargo clippy rustfmt rust-analyzer cargo-deny
              # Native build
              pkg-config clang llvmPackages.libclang cmake
              # Audio / DSP
              rubberband
              # Tooling
              git git-lfs reuse jq
              # Test-fixture generation only (spikes, xtask fixtures). Never linked.
              ffmpeg fdk-aac-encoder
              # Software Vulkan (lavapipe) for headless egui_kittest snapshots. Not forced:
              # set VK_DRIVER_FILES=$LAVAPIPE_ICD to use only it (ADR 0004).
              mesa
              # Release 0.1 packaging: dist tarball (patchelf) and .desktop validation.
              desktop-file-utils patchelf
            ] ++ runtimeLibs;

            shellHook = ''
              export LAVAPIPE_ICD=$(echo ${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.*.json)
            '';

            LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;
            RUST_BACKTRACE = "1";
          };
        });
    };
}

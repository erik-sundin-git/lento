{
  description = "slowdown - clean-room music slow-downer (GUI + CLI)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
    in {
      devShells = forAll (pkgs:
        let
          # Libraries loaded at runtime by winit/wgpu/cpal (dlopen'd, so they must be on LD_LIBRARY_PATH).
          runtimeLibs = with pkgs; [
            alsa-lib pipewire libjack2
            libxkbcommon wayland vulkan-loader libGL
            libx11 libxcursor libxi libxrandr
          ];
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
              # Release 0.1 packaging (ADR 0006): Flatpak build, cargo-sources generator, metadata checks.
              flatpak flatpak-builder appstream desktop-file-utils patchelf
              (python3.withPackages (p: [ p.aiohttp p.tomlkit ]))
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

{
  description = "NoUSB OS Switcher CLI and TUI";

  # Nixpkgs 26.05. Pin the revision so an older release builds from the same inputs.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/3c1b4aef12b6d7161428c0a4caf721a9ebc69277";

  outputs = { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
    in {
      packages.${system}.default = pkgs.rustPlatform.buildRustPackage {
        pname = "nousb";
        version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
        src = pkgs.lib.cleanSource ./.;
        cargoLock.lockFile = ./Cargo.lock;
        nativeBuildInputs = [ pkgs.makeWrapper ];
        nativeCheckInputs = [ pkgs.util-linux ];
        cargoBuildFlags = [ "-p" "nousb" "--no-default-features" ];
        cargoTestFlags = [ "--workspace" ];

        postInstall = ''
          install -Dm644 -t "$out/share/doc/nousb" README.md CHANGELOG.md docs/SAFETY_MODEL.md
          install -Dm644 -t "$out/share/licenses/nousb" LICENSE-APACHE LICENSE-MIT
        '';

        postFixup = ''
          wrapProgram "$out/bin/nousb" \
            --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.util-linux pkgs.coreutils ]}
        '';

        meta = {
          description = "Safe-first CLI and TUI for planning OS installer staging";
          homepage = "https://github.com/jebarson-caleb/RevX";
          license = with pkgs.lib.licenses; [ asl20 mit ];
          mainProgram = "nousb";
          platforms = [ system ];
        };
      };
    };
}

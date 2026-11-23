{
  description = "Rust multi-crate workspace development environment and packages";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };

        nativeBuildInputs = with pkgs; [
          rustc
          cargo
          pkg-config
        ];

        buildInputs = with pkgs; [
          openssl
        ];

        # Helper to build a single crate from a Cargo workspace
        mkCrate = { pname, version ? "0.1.0", cargoBuildFlags ? [] }:
          pkgs.rustPlatform.buildRustPackage {
            inherit pname version nativeBuildInputs buildInputs;
            src = ./.;

            cargoLock = {
              lockFile = ./Cargo.lock;
            };

            # Build only this member package and its dependencies
            buildAndTestSubdir = null;
            cargoBuildFlags = [ "--package" pname ] ++ cargoBuildFlags;
            cargoTestFlags = [ "--package" pname ];

            OPENSSL_NO_VENDOR = 1;
          };

        cliDemo = mkCrate { pname = "cli-demo"; };
        httpDemo = mkCrate { pname = "http-demo"; };
      in
      {
        packages = {
          default = cliDemo;
          cli-demo = cliDemo;
          http-demo = httpDemo;
        };

        devShells.default = pkgs.mkShell {
          nativeBuildInputs = nativeBuildInputs ++ (with pkgs; [
            rust-analyzer
            clippy
            rustfmt
            cargo-watch
          ]);

          inherit buildInputs;

          RUST_SRC_PATH = "${pkgs.rust.packages.stable.rustPlatform.rustLibSrc}";
          OPENSSL_NO_VENDOR = 1;
        };
      });
}

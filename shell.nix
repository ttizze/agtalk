{ pkgs ? import <nixpkgs> {} }:
let
  # Cargo.lock pins and verifies the crate.
  iroh = builtins.head (builtins.filter (p: p.name == "iroh")
    (builtins.fromTOML (builtins.readFile ./Cargo.lock)).package);
  patched = pkgs.applyPatches {
    name = "iroh-${iroh.version}-idle";
    src = pkgs.fetchurl {
      name = "iroh-${iroh.version}.tar.gz";
      url = "https://static.crates.io/crates/iroh/iroh-${iroh.version}.crate";
      sha256 = iroh.checksum;
    };
    patches = [ ./patches/iroh-idle.patch ];
  };
in pkgs.mkShell {
  packages = with pkgs; [ cargo rustc rustfmt clippy ];
  # A regular config file reaches every Cargo toolchain, including cross builds,
  # and fails loudly once the store path is gone. The remapping keeps the
  # builder's home directory out of released binaries.
  shellHook = ''
    mkdir -p "${toString ./.}/.cargo"
    cat > "${toString ./.}/.cargo/config.toml" <<EOF
    paths = ["${patched}"]
    [build]
    rustflags = ["--remap-path-prefix=$HOME=/build"]
    EOF
  '';
}

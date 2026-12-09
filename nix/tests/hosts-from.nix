# Evaluation check of `lodestar.lib.hostsFrom`: the fields it reads off each agent, that a
# host saying nothing about its role or location still yields an entry (both null), and that
# a configuration without the agent enabled is left out.
{
  pkgs,
  lib,
  hostsFrom,
}:
let
  # hostsFrom only reads `config.services.lodestar-agent` and `pkgs.stdenv.hostPlatform`,
  # so a plain attrset stands in for a configuration.
  stub =
    {
      name,
      system ? "x86_64-linux",
      enable ? true,
      role ? null,
      location ? null,
    }:
    {
      pkgs.stdenv.hostPlatform.system = system;
      config.services.lodestar-agent = {
        inherit
          enable
          role
          location
          ;
        hostName = name;
        channel = "main";
        user = "alice";
      };
    };

  r = hostsFrom {
    nixosConfigurations = {
      plain = stub { name = "plain"; };
      iris = stub {
        name = "iris";
        role = "server";
        location = "hetzner";
      };
      off = stub {
        name = "off";
        enable = false;
      };
    };
    darwinConfigurations = {
      apollo = stub {
        name = "apollo";
        system = "aarch64-darwin";
        role = "workstation";
      };
    };
  };
in
assert
  lib.attrNames r == [
    "apollo"
    "iris"
    "plain"
  ];
# A host that says nothing still gets an entry; both new fields are null, not missing.
assert r.plain.role == null;
assert r.plain.location == null;
assert r.plain.channel == "main";
assert r.plain.user == "alice";
assert r.plain.os == "linux";
assert r.plain.system == "x86_64-linux";
assert r.iris.role == "server";
assert r.iris.location == "hetzner";
# Role and location are independent: apollo sets only the role.
assert r.apollo.role == "workstation";
assert r.apollo.location == null;
assert r.apollo.os == "darwin";
pkgs.runCommand "hosts-from" { } "touch $out"

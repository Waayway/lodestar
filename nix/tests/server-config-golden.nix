# Evaluation check (never built) that today's `services.lodestar-server` options render
# exactly the `config.json` and `hosts.json` this PR pins as golden files. A later PR that
# lets the server describe several repos must still render these two files unchanged for a
# single repo.
{
  pkgs,
  lib,
  nixosModule,
}:
let
  system = lib.nixosSystem {
    system = "x86_64-linux";
    modules = [
      nixosModule
      {
        system.stateVersion = "26.05";
        boot.loader.grub.enable = false;
        fileSystems."/" = {
          device = "/dev/sda1";
          fsType = "ext4";
        };
        networking.hostName = "manager";
        users.users.alice.isNormalUser = true;
        services.tailscale.enable = true;
        services.lodestar-server = {
          enable = true;
          agentPort = 7461;
          repoUrl = "https://example.com/infra.git";
          pushUrl = "git@example.com:infra.git";
          deployKeyFile = "/run/secrets/lodestar-deploy-key";
          listenAddress = "100.64.0.1";
          allowedUsers = [ "alice@github" ];
          allowedTags = [ "tag:lodestar" ];
          hosts = {
            desktop = {
              channel = "unstable";
              os = "linux";
              system = "x86_64-linux";
              user = "alice";
            };
            laptop = {
              channel = "stable";
              os = "darwin";
              system = "aarch64-darwin";
              user = "alice";
            };
          };
        };
      }
    ];
  };

  etcText = name: builtins.unsafeDiscardStringContext system.config.environment.etc.${name}.text;

  configGolden = builtins.readFile ./fixtures/server-config-golden.json;
  hostsGolden = builtins.readFile ./fixtures/server-hosts-golden.json;

  checks = [
    {
      ok = etcText "lodestar-server/config.json" == configGolden;
      what = "config.json from today's options equals the golden file";
    }
    {
      ok = etcText "lodestar-server/hosts.json" == hostsGolden;
      what = "hosts.json from today's options equals the golden file";
    }
  ];

  failed = lib.filter (check: !check.ok) checks;
in
assert lib.assertMsg (failed == [ ])
  "server-config-golden checks failed: ${lib.concatMapStringsSep "; " (check: check.what) failed}";
pkgs.runCommand "lodestar-server-config-golden" { } "touch $out"

# Evaluation check (never built) of `services.lodestar-server.repos.<name>` (design 3.3):
# a one-repo `repos` set renders the `repos` array the Rust side reads
# (`lodestar-server/src/config/repo_config.rs`), several repos keep a stable (attribute-name)
# order, the old options still render today's golden untouched, and each guard (both shapes
# at once, a non-https `fetchTokenFile`, an invalid repo name) is an evaluation error with a
# clear message, each paired with the same case corrected so it passes the other way.
{
  pkgs,
  lib,
  nixosModule,
}:
let
  baseHost = {
    system.stateVersion = "26.05";
    boot.loader.grub.enable = false;
    fileSystems."/" = {
      device = "/dev/sda1";
      fsType = "ext4";
    };
    networking.hostName = "manager";
    users.users.alice.isNormalUser = true;
    services.tailscale.enable = true;
  };

  mkSystem =
    serverConfig:
    lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        nixosModule
        baseHost
        {
          services.lodestar-server = serverConfig // {
            enable = true;
            listenAddress = "100.64.0.1";
          };
        }
      ];
    };

  etcText =
    system: name: builtins.unsafeDiscardStringContext system.config.environment.etc.${name}.text;

  # The messages of failed `assertions` (NixOS module assertions are collected, not thrown,
  # until `system.build.toplevel` is forced; this is the same introspection `flake.nix`'s own
  # `firewallCheck` uses to read a failure without building anything).
  failedAssertions =
    system: map (a: a.message) (lib.filter (a: !a.assertion) system.config.assertions);

  configGolden = builtins.readFile ./fixtures/server-config-golden.json;

  # --- 1. One repo via `repos`: the JSON array the Rust side reads. ---
  oneRepo = mkSystem {
    repos.servers = {
      url = "https://example.com/servers.git";
      pushUrl = "git@example.com:servers.git";
      fetchTokenFile = "/run/secrets/servers-token";
      hosts.desktop = {
        channel = "unstable";
        os = "linux";
        system = "x86_64-linux";
        user = "alice";
      };
    };
  };
  oneRepoConfig = builtins.fromJSON (etcText oneRepo "lodestar-server/config.json");
  oneRepoHosts = builtins.fromJSON (etcText oneRepo "lodestar-server/hosts-servers.json");

  # --- 2. Two repos: attribute-name order, not declaration order. ---
  twoRepos = mkSystem {
    repos = {
      workstations = {
        url = "https://example.com/workstations.git";
        hostsFromFlake = true;
      };
      servers = {
        url = "https://example.com/servers.git";
        hostsFromFlake = true;
      };
    };
  };
  twoReposConfig = builtins.fromJSON (etcText twoRepos "lodestar-server/config.json");
  twoReposNames = map (r: r.name) twoReposConfig.repos;

  # --- 3. Old options alone: still the pinned golden, unaffected by the `repos` option. ---
  oldShape = mkSystem {
    repoUrl = "https://example.com/infra.git";
    pushUrl = "git@example.com:infra.git";
    deployKeyFile = "/run/secrets/lodestar-deploy-key";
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

  # --- 4. Both `repoUrl` and `repos` set: an evaluation error; the twin (4-good) drops
  #        `repoUrl` and passes. ---
  bothShapes = mkSystem {
    repoUrl = "https://example.com/infra.git";
    repos.servers = {
      url = "https://example.com/servers.git";
      hostsFromFlake = true;
    };
  };
  bothShapesGoodTwin = mkSystem {
    repos.servers = {
      url = "https://example.com/servers.git";
      hostsFromFlake = true;
      promote = null;
    };
  };

  # --- 5. `fetchTokenFile` needs an `https://` url; the twin corrects the url and passes. ---
  tokenOverHttp = mkSystem {
    repos.servers = {
      url = "git://example.com/servers.git";
      fetchTokenFile = "/run/secrets/servers-token";
      hostsFromFlake = true;
      promote = null;
    };
  };
  tokenOverHttpGoodTwin = mkSystem {
    repos.servers = {
      url = "https://example.com/servers.git";
      fetchTokenFile = "/run/secrets/servers-token";
      hostsFromFlake = true;
      promote = null;
    };
  };

  # --- 6. An invalid repo name; the twin renames it and passes. ---
  badName = mkSystem {
    repos."Servers-1" = {
      url = "https://example.com/servers.git";
      hostsFromFlake = true;
    };
  };
  badNameGoodTwin = mkSystem {
    repos."servers-1" = {
      url = "https://example.com/servers.git";
      hostsFromFlake = true;
      promote = null;
    };
  };

  # --- 7. The unit's readable paths: each repo's own key and token file, legacy fields
  #        untouched, and no systemd sandboxing was introduced that would need to list them
  #        (the module has none today: see `pr10.md`). ---
  twoReposWithSecrets = mkSystem {
    repos = {
      servers = {
        url = "https://example.com/servers.git";
        pushUrl = "git@example.com:servers.git";
        deployKeyFile = "/run/secrets/servers-deploy-key";
        fetchTokenFile = "/run/secrets/servers-token";
        hostsFromFlake = true;
      };
      workstations = {
        url = "https://example.com/workstations.git";
        deployKeyFile = "/run/secrets/workstations-deploy-key";
        hosts.laptop = {
          channel = "unstable";
          os = "linux";
          system = "x86_64-linux";
          user = "alice";
        };
      };
    };
  };
  secretsConfig = builtins.fromJSON (etcText twoReposWithSecrets "lodestar-server/config.json");
  secretsReadablePaths = lib.concatMap (
    r:
    lib.filter (p: p != null) [
      r.deploy_key_file
      r.fetch_token_file
    ]
  ) secretsConfig.repos;
  secretsServiceConfig = twoReposWithSecrets.config.systemd.services.lodestar-server.serviceConfig;

  checks = [
    {
      ok =
        oneRepoConfig.repos == [
          {
            name = "servers";
            url = "https://example.com/servers.git";
            push_url = "git@example.com:servers.git";
            deploy_key_file = null;
            fetch_token_file = "/run/secrets/servers-token";
            promote = {
              from = "unstable";
              to = "stable";
            };
            hosts = {
              kind = "file";
              path = "/etc/lodestar-server/hosts-servers.json";
            };
          }
        ];
      what = "one repo via `repos` renders the array the Rust side reads";
    }
    {
      ok =
        oneRepoHosts == [
          {
            name = "desktop";
            channel = "unstable";
            os = "linux";
            system = "x86_64-linux";
            user = "alice";
            node_id = null;
            dns_name = null;
            role = null;
            location = null;
          }
        ];
      what = "a file-sourced repo's hosts render to /etc/lodestar-server/hosts-<name>.json";
    }
    {
      ok = !(oneRepoConfig ? repo_url);
      what = "`repo_url` is absent once `repos` is used (the Rust side would otherwise refuse both)";
    }
    {
      ok =
        twoReposNames == [
          "servers"
          "workstations"
        ];
      what = "two repos declared as workstations-then-servers still render in attribute-name order";
    }
    {
      ok = etcText oldShape "lodestar-server/config.json" == configGolden;
      what = "old options alone still render the pinned golden config.json with `repos` present as an option";
    }
    {
      ok = failedAssertions bothShapes != [ ];
      what = "repoUrl and repos together is an evaluation error";
    }
    {
      ok = failedAssertions bothShapesGoodTwin == [ ];
      what = "(twin of the above) repos alone, same repo, evaluates cleanly";
    }
    {
      ok = failedAssertions tokenOverHttp != [ ];
      what = "fetchTokenFile over a non-https url is an evaluation error";
    }
    {
      ok = failedAssertions tokenOverHttpGoodTwin == [ ];
      what = "(twin of the above) fetchTokenFile over https evaluates cleanly";
    }
    {
      ok = failedAssertions badName != [ ];
      what = "an invalid repo name is an evaluation error";
    }
    {
      ok = failedAssertions badNameGoodTwin == [ ];
      what = "(twin of the above) a valid repo name evaluates cleanly";
    }
    {
      ok =
        lib.sort lib.lessThan secretsReadablePaths == lib.sort lib.lessThan [
          "/run/secrets/servers-deploy-key"
          "/run/secrets/servers-token"
          "/run/secrets/workstations-deploy-key"
        ];
      what = "config.json names exactly each repo's own key and token file, nothing else new";
    }
    {
      ok = !(secretsServiceConfig ? ReadOnlyPaths) && !(secretsServiceConfig ? LoadCredential);
      what = "the unit still has no path allow-list to keep in sync (ReadOnlyPaths/LoadCredential absent, as without repos)";
    }
  ];

  failed = lib.filter (check: !check.ok) checks;
in
assert lib.assertMsg (failed == [ ])
  "multirepo-config checks failed: ${lib.concatMapStringsSep "; " (check: check.what) failed}";
pkgs.runCommand "lodestar-multirepo-config" { } "touch $out"

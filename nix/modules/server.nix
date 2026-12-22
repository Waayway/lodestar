# Runs lodestar-server (the dashboard and control plane) as its own user and writes its
# JSON config to /etc/lodestar-server/config.json and the host list to
# /etc/lodestar-server/hosts.json (or, with `repos.<name>` for several repos, one
# /etc/lodestar-server/hosts-<name>.json per statically-listed repo). NixOS only; exported
# as `nixosModules.server`.
{ packagesFor }:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.lodestar-server;
  inherit (lib) mkOption types;
  configPath = "/etc/lodestar-server/config.json";
  stateDir = "/var/lib/lodestar-server";

  proxyEnabled = cfg.proxyListen.address != null;
  # The channel the updater must never push to ("stable" when promote is off).
  promoteTarget = if cfg.promote == null then "stable" else cfg.promote.to;
  isIpv6 = lib.hasInfix ":";
  ipv4Proxies = lib.filter (a: !isIpv6 a) cfg.trustedProxies;
  ipv6Proxies = lib.filter isIpv6 cfg.trustedProxies;
  proxyPort = toString cfg.proxyListen.port;
  # Socket address: IPv6 needs brackets.
  proxySocket =
    if isIpv6 cfg.proxyListen.address then
      "[${cfg.proxyListen.address}]:${proxyPort}"
    else
      "${cfg.proxyListen.address}:${proxyPort}";

  metricsPort = toString cfg.metrics.port;
  metricsListen =
    if isIpv6 cfg.metrics.address then
      "[${cfg.metrics.address}]:${metricsPort}"
    else
      "${cfg.metrics.address}:${metricsPort}";

  softwareType = types.submodule {
    options = {
      input = mkOption {
        type = types.str;
        example = "nixpkgs-unstable";
        description = "Flake input the updater bumps when a host runs a newer version.";
      };
      upstream.github = mkOption {
        type = types.str;
        example = "tailscale/tailscale";
        description = "GitHub repository (`owner/repo`) whose latest release is the upstream version.";
      };
    };
  };

  linkType = import ../lib/linkType.nix { inherit lib; } { hostType = types.str; };

  promoteType = types.submodule {
    options = {
      from = mkOption {
        type = types.str;
        description = "Channel whose head is promoted.";
      };
      to = mkOption {
        type = types.str;
        description = "Channel that is fast-forwarded.";
      };
    };
  };
  defaultPromote = {
    from = "unstable";
    to = "stable";
  };

  hostType = types.submodule {
    options = {
      channel = mkOption {
        type = types.str;
        description = "Branch the host follows.";
      };
      os = mkOption {
        type = types.enum [
          "linux"
          "darwin"
        ];
        description = "Operating system of the host.";
      };
      system = mkOption {
        type = types.str;
        example = "x86_64-linux";
        description = "Nix system of the host.";
      };
      user = mkOption {
        type = types.str;
        description = "Account that owns the host's flake checkout.";
      };
      nodeId = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "nAbCdEf1CNTRL";
        description = "The host's stable Tailscale node ID; the server talks to its agent only on that node.";
      };
      dnsName = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "laptop.example.ts.net";
        description = "The host's full MagicDNS name; with `nodeId` both must match. One of the two is required (unless `testing.staticAddresses` is set): the HostName a device reports is never trusted.";
      };
      role = mkOption {
        type = types.nullOr (
          types.enum [
            "server"
            "workstation"
          ]
        );
        default = null;
        description = "What the host is for; null leaves it unsaid.";
      };
      location = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "hetzner";
        description = "Where the host stands, free-form; null leaves it unsaid.";
      };
    };
  };

  repoType = types.submodule {
    options = {
      url = mkOption {
        type = types.str;
        example = "https://github.com/alice/infra";
        description = "Git URL the server mirrors (read-only) for this repo's channel heads and commit subjects.";
      };
      pushUrl = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "git@github.com:alice/infra.git";
        description = "Git remote the server pushes this repo's promotions (and the updater, if it is `updates.repo`) to; required unless this repo's `promote` is null.";
      };
      deployKeyFile = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = ''
          SSH key with write access to `pushUrl` (needed for promote); a path outside the
          Nix store, readable by the `lodestar-server` user, from a secrets module such
          as opnix (`services.onepassword-secrets.secrets.<name> = { reference = "op://…";
          owner = "lodestar-server"; mode = "0400"; };` and
          `deployKeyFile = config.services.onepassword-secrets.secretPaths.<name>;`) or
          sops-nix (`config.sops.secrets.<name>.path`).
        '';
      };
      fetchTokenFile = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "/run/opnix/lodestarGithubReadonly";
        description = ''
          Read-only token for an `https://` `url`; a path outside the Nix store, owned by
          `lodestar-server` with mode 0400, created by the consumer (e.g. a second opnix
          secret of the same item as `deployKeyFile`). This module neither creates nor
          reads this file, and never adds `lodestar-server` to any group for it: the
          server itself answers git's credential request from the file's content, and
          re-reads it on every fetch, so a rotation needs no restart.
        '';
      };
      promote = mkOption {
        type = types.nullOr promoteType;
        default = defaultPromote;
        description = "Promote fast-forwards `to` to a commit of `from` in this repo; null disables promote for it.";
      };
      hosts = mkOption {
        type = types.attrsOf hostType;
        default = { };
        description = ''
          This repo's managed hosts, by host name, in the same shape as the top-level
          `hosts` option; written to `/etc/lodestar-server/hosts-<name>.json`. Must be
          empty while `hostsFromFlake` is true, and non-empty while it is false.
        '';
      };
      hostsFromFlake = mkOption {
        type = types.bool;
        default = false;
        description = ''
          True: this repo's host list comes from its own flake (`hostsAttr`), evaluated
          at each channel head at runtime (usually `lodestar.lib.hostsFrom { ... }`),
          instead of the static `hosts`. Exactly one of `hostsFromFlake` or a non-empty
          `hosts` is required.
        '';
      };
      hostsAttr = mkOption {
        type = types.str;
        default = "lodestar.hosts";
        description = "Dotted flake output read while `hostsFromFlake` is true.";
      };
    };
  };

  hasRepos = cfg.repos != { };

  # The `repos` array as the Rust side reads it (`config/repo_config.rs`), in attribute-name
  # order (design 3.3; also the order a contested host's tie is broken by).
  repoEntries = lib.mapAttrsToList (name: r: {
    inherit name;
    inherit (r) url;
    push_url = r.pushUrl;
    deploy_key_file = r.deployKeyFile;
    fetch_token_file = r.fetchTokenFile;
    promote = if r.promote == null then null else { inherit (r.promote) from to; };
    hosts =
      if r.hostsFromFlake then
        {
          kind = "flake";
          attr = r.hostsAttr;
        }
      else
        {
          kind = "file";
          path = "/etc/lodestar-server/hosts-${name}.json";
        };
  }) cfg.repos;

  # Static (non-flake) per-repo host lists, rendered like the legacy `hosts.json`.
  repoHostsJson = lib.mapAttrs (
    _: r:
    builtins.toJSON (
      lib.mapAttrsToList (name: h: {
        inherit name;
        inherit (h)
          system
          user
          channel
          os
          role
          location
          ;
        node_id = h.nodeId;
        dns_name = h.dnsName;
      }) r.hosts
    )
  ) (lib.filterAttrs (_: r: !r.hostsFromFlake) cfg.repos);
in
{
  options.services.lodestar-server = {
    enable = lib.mkEnableOption "the Lodestar server (dashboard and control plane)";

    package = mkOption {
      type = types.package;
      default = (packagesFor pkgs.stdenv.hostPlatform.system).lodestar-server;
      defaultText = lib.literalExpression "lodestar.packages.\${pkgs.stdenv.hostPlatform.system}.lodestar-server";
      description = "The lodestar-server package (with the dashboard embedded).";
    };

    hosts = mkOption {
      type = types.attrsOf hostType;
      default = { };
      example = lib.literalExpression ''
        lodestar.lib.hostsFrom { inherit (self) nixosConfigurations darwinConfigurations; }
      '';
      description = ''
        The managed hosts, by host name (the agent's `hostName`). Usually computed with
        `lodestar.lib.hostsFrom` from every configuration that enables the agent.
      '';
    };

    links = mkOption {
      type = types.attrsOf linkType;
      default = { };
      example = lib.literalExpression ''
        lodestar.lib.linksFrom { inherit (self) nixosConfigurations darwinConfigurations; }
      '';
      description = ''
        Service links shown in the Services tab, by id. Usually computed with
        `lodestar.lib.linksFrom` from every configuration's `lodestar.links`.
      '';
    };

    repoUrl = mkOption {
      type = types.nullOr types.str;
      default = null;
      example = "https://github.com/alice/infra";
      description = "Git URL the server mirrors (read-only) for channel heads and commit subjects; required unless `repos` is set (mutually exclusive with it).";
    };

    repos = mkOption {
      type = types.attrsOf repoType;
      default = { };
      example = lib.literalExpression ''
        {
          servers.url = "https://github.com/alice/servers";
          servers.hostsFromFlake = true;
          workstations.url = "https://github.com/alice/workstations";
          workstations.hostsFromFlake = true;
        }
      '';
      description = ''
        Several repos, by name (`[a-z][a-z0-9-]{0,31}`), each mirrored, built and
        (optionally) promoted and pushed on its own. Mutually exclusive with `repoUrl`
        (set one or the other); while this is set, the top-level `hosts` must be empty -
        list each repo's hosts at `repos.<name>.hosts` or `repos.<name>.hostsFromFlake`
        instead. Rendered into `config.json`'s `repos` array, and each static repo's
        hosts into its own `/etc/lodestar-server/hosts-<name>.json`, in attribute-name
        order (also the order that breaks a tie for a host two repos list).
      '';
    };

    pushUrl = mkOption {
      type = types.nullOr types.str;
      default = null;
      example = "git@github.com:alice/infra.git";
      description = "Git remote the server pushes promotions to; required unless `promote` is null.";
    };

    deployKeyFile = mkOption {
      type = types.nullOr types.str;
      default = null;
      description = ''
        SSH key with write access to `pushUrl` (needed for promote); a path outside the
        Nix store, readable by the `lodestar-server` user, from a secrets module such
        as opnix (`services.onepassword-secrets.secrets.<name> = { reference = "op://…";
        owner = "lodestar-server"; mode = "0400"; };` and
        `deployKeyFile = config.services.onepassword-secrets.secretPaths.<name>;`) or
        sops-nix (`config.sops.secrets.<name>.path`).
      '';
    };

    listenAddress = mkOption {
      type = types.str;
      example = "100.64.0.1";
      description = ''
        This host's Tailscale IP address. With Tailscale access control the server refuses
        to listen on anything else.
      '';
    };

    listenPort = mkOption {
      type = types.port;
      default = 8080;
      description = "TCP port of the dashboard and API.";
    };

    allowedHostnames = mkOption {
      type = types.listOf types.str;
      default = lib.optional (config.networking.hostName != "") config.networking.hostName;
      defaultText = lib.literalExpression ''lib.optional (config.networking.hostName != "") config.networking.hostName'';
      example = [
        "manager"
        "manager.tail0000.ts.net"
      ];
      description = ''
        Host names the dashboard answers to besides `listenAddress` (which always works):
        usually this host's MagicDNS short name and its full `<host>.<tailnet>.ts.net` name.
        A request whose `Host` is anything else is refused (403), so a page on another site
        cannot reach the dashboard by pointing its own DNS name at this address (DNS
        rebinding). Names are compared exactly, case-insensitively, never resolved; no ports
        or wildcards.
      '';
    };

    allowedUsers = mkOption {
      type = types.listOf types.str;
      default = [ ];
      example = [ "alice@github" ];
      description = "Tailscale logins allowed to use the dashboard and API.";
    };

    allowedTags = mkOption {
      type = types.listOf types.str;
      default = [ ];
      example = [ "tag:admin" ];
      description = "Tailscale node tags allowed to use the dashboard and API.";
    };

    proxyListen = {
      address = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "10.0.10.170";
        description = ''
          LAN address of the router entrance: a second listener that only the
          `trustedProxies` may reach, for the public URL. Null (default) turns it off and
          leaves the dashboard on the tailnet only.
        '';
      };
      port = mkOption {
        type = types.port;
        default = 8081;
        description = "TCP port of the router entrance.";
      };
    };

    trustedProxies = mkOption {
      type = types.listOf types.str;
      default = [ ];
      example = [ "10.0.10.110" ];
      description = ''
        Addresses of the reverse proxies allowed to reach the router entrance; the firewall
        opens `proxyListen.port` for these sources only, and the server refuses every other
        peer. Required when `proxyListen.address` is set.
      '';
    };

    publicUrl = mkOption {
      type = types.nullOr types.str;
      default = null;
      example = "https://lodestar.example.com";
      description = "Public URL of the dashboard, `https://host[:port]` (the OIDC redirect is `<publicUrl>/auth/callback`). Plain http is refused at startup: the session cookie is `__Host-…; Secure`.";
    };

    oidc = {
      issuer = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "https://id.example.com/oauth2/openid/lodestar";
        description = "OpenID Connect issuer URL used for login on the router entrance.";
      };
      clientId = mkOption {
        type = types.str;
        default = "lodestar";
        description = "OAuth2 client id.";
      };
      clientSecretFile = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = ''
          File with the OAuth2 client secret, outside the Nix store and readable by the
          `lodestar-server` user, from a secrets module such as opnix
          (`services.onepassword-secrets.secrets.<name> = { reference = "op://…";
          owner = "lodestar-server"; mode = "0400"; };` and
          `clientSecretFile = config.services.onepassword-secrets.secretPaths.<name>;`).
        '';
      };
      readerGroup = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "lodestar-users@example.com";
        description = "Group (exact `groups` claim value) whose members may read the dashboard.";
      };
      adminGroup = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "admins@example.com";
        description = "Group (exact `groups` claim value) whose members may act; wins over `readerGroup`.";
      };
    };

    agentTokenFiles = mkOption {
      type = types.attrsOf types.str;
      default = { };
      example = lib.literalExpression ''
        lib.mapAttrs (name: _: config.sops.secrets."lodestar-agent-''${name}".path)
          config.services.lodestar-server.hosts
      '';
      description = ''
        Per managed host (every key of `hosts` needs one), the file with the token the
        server sends to that host's agent (`Authorization: Bearer <token>`): the same token
        as the agent's `services.lodestar-agent.tokenFile`. Paths outside the Nix store,
        owned by `lodestar-server` with mode 0400 or 0600 (the server refuses a file group
        or others may read), one token per file. Read on every call: a rotation needs no
        restart. The server refuses to start while a host has none.
      '';
    };

    agentPort = mkOption {
      type = types.port;
      default = config.services.lodestar-agent.port or 7461;
      defaultText = lib.literalExpression "config.services.lodestar-agent.port or 7461";
      description = ''
        TCP port of the agents. One port for every host: set the same
        `services.lodestar-agent.port` everywhere.
      '';
    };

    promote = mkOption {
      type = types.nullOr promoteType;
      default = defaultPromote;
      description = "Promote fast-forwards `to` to a commit of `from`; null disables promote.";
    };

    updates = {
      channel = mkOption {
        type = types.str;
        default = "unstable";
        description = "Channel the updater pushes flake.lock bumps to; never the promote target (`stable` when promote is off).";
      };
      intervalSecs = mkOption {
        type = types.ints.positive;
        default = 86400;
        description = "Seconds between updater runs.";
      };
      upstreamIntervalSecs = mkOption {
        type = types.ints.positive;
        default = 21600;
        description = "Seconds between checks of the latest upstream releases.";
      };
      software = mkOption {
        type = types.attrsOf softwareType;
        default = { };
        example = lib.literalExpression ''
          { tailscale = { input = "nixpkgs-unstable"; upstream.github = "tailscale/tailscale"; }; }
        '';
        description = ''
          Software to track, by name (a key of the agents' `versions`). Empty turns the
          updater off.
        '';
      };
      repo = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "servers";
        description = ''
          Which configured repo (a key of `repos`) the updater pushes `flake.lock` bumps
          to; required while several repos are configured and `updates.software` tracks
          something, optional with one repo (or `repoUrl`).
        '';
      };
    };

    builds = {
      enable = mkOption {
        type = types.bool;
        default = false;
        description = ''
          Build every Linux host's system once on the builder (`store`) and publish it
          before agents may apply. Off keeps the server building nothing.
        '';
      };
      store = mkOption {
        type = types.str;
        default = "";
        example = "ssh-ng://lodestar@10.0.10.171";
        description = "The builder's store URL; `ssh-ng://` or `ssh://`. Required while enabled.";
      };
      sshKeyFile = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = ''
          SSH key for the builder; a path outside the Nix store readable by the
          `lodestar-server` user (see `deployKeyFile`).
        '';
      };
      publishCommand = mkOption {
        type = types.listOf types.str;
        default = [ "cache-publish" ];
        description = "Command (program and arguments) that publishes the built paths.";
      };
      timeoutSecs = mkOption {
        type = types.ints.positive;
        default = 7200;
        description = "Seconds before a build of one commit is given up.";
      };
    };

    nixSandbox.readFiles = mkOption {
      type = types.listOf types.path;
      default = [ ];
      example = [ "/var/lib/opnix/secrets/githubReadonly" ];
      description = ''
        Files every `nix` the server runs on a channel's flake may read (never write), on top
        of what its Landlock sandbox already allows. Every such command, and the git it
        starts, can read them, so list only what fetching an input needs. This is for a git
        credential helper's token, which lets the updater and the evaluations fetch a private
        flake input. A path that does not exist is left out. Use a path outside the Nix store, from
        a secrets module, readable by the `lodestar-server` user (see `deployKeyFile`).
      '';
    };

    metrics = {
      address = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "10.0.10.170";
        description = ''
          Address of a Prometheus `/metrics` listener; null (default) runs none. The module
          does not open the port in the firewall: the scraper's host does that.
        '';
      };
      port = mkOption {
        type = types.port;
        default = 9466;
        description = "TCP port of the metrics listener.";
      };
    };

    testing = {
      staticAddresses = mkOption {
        type = types.nullOr (types.attrsOf types.str);
        default = null;
        description = "TEST ONLY (VM test): fixed host -> ip[:port] map instead of Tailscale reachability.";
      };
      disableAccess = mkOption {
        type = types.bool;
        default = false;
        description = "TEST ONLY (VM test): disable dashboard access control.";
      };
      pollSecs = mkOption {
        type = types.nullOr types.ints.positive;
        default = null;
        description = "TEST ONLY (VM test): agent poll interval in seconds; null keeps the server default (60).";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion =
          cfg.testing.staticAddresses != null
          || lib.all (h: h.nodeId != null || h.dnsName != null) (lib.attrValues cfg.hosts);
        message = "services.lodestar-server.hosts: every host needs nodeId or dnsName (its Tailscale identity), missing for: ${
          toString (lib.attrNames (lib.filterAttrs (_: h: h.nodeId == null && h.dnsName == null) cfg.hosts))
        }. With lodestar.lib.hostsFrom, pass `tailnet = \"<your>.ts.net\";` or set the agents' services.lodestar-agent.tailscale.nodeId.";
      }
      {
        # Only meaningful for the old shape: with `repos` set, each repo's own `promote`
        # and `pushUrl` are checked below instead.
        assertion = hasRepos || cfg.promote == null || cfg.pushUrl != null;
        message = "services.lodestar-server.pushUrl must be set while promote is enabled (or set promote = null).";
      }
      {
        # The server's `allowed_hosts` check (bare DNS names here; the listen address is
        # always allowed).
        assertion = lib.all (
          name:
          let
            labels = lib.splitString "." (lib.removeSuffix "." name);
          in
          builtins.match "([A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?)(\\.[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?)*\\.?" name
          != null
          && lib.stringLength name <= 254
          && lib.all (label: lib.stringLength label <= 63) labels
          && builtins.match "[0-9]+" (lib.last labels) == null
        ) cfg.allowedHostnames;
        message = "services.lodestar-server.allowedHostnames must be valid bare DNS names (labels at most 63 characters; no scheme, port or wildcard): ${builtins.toJSON cfg.allowedHostnames}.";
      }
      {
        assertion = !proxyEnabled || cfg.trustedProxies != [ ];
        message = "services.lodestar-server.trustedProxies must not be empty while proxyListen.address is set.";
      }
      {
        assertion =
          !proxyEnabled
          || (
            cfg.publicUrl != null
            && cfg.oidc.issuer != null
            && cfg.oidc.clientSecretFile != null
            && cfg.oidc.readerGroup != null
            && cfg.oidc.adminGroup != null
          );
        message = "services.lodestar-server: publicUrl, oidc.issuer, oidc.clientSecretFile, oidc.readerGroup and oidc.adminGroup must be set while proxyListen.address is set.";
      }
      {
        # The server's `valid_channel`: letters, digits, `_` `.` `/` `-`, not starting with
        # `-` `.` `/`, no `..`.
        assertion =
          builtins.match "[A-Za-z0-9_][A-Za-z0-9_./-]*" cfg.updates.channel != null
          && !lib.hasInfix ".." cfg.updates.channel;
        message = "services.lodestar-server.updates.channel = \"${cfg.updates.channel}\" is not a valid channel name.";
      }
      {
        # Only meaningful for the old shape's single, implicit updater repo; with `repos`
        # set the server itself checks `updates.channel` against `updates.repo`'s target.
        assertion = hasRepos || cfg.updates.channel != promoteTarget;
        message = "services.lodestar-server.updates.channel must not be the promote target (${promoteTarget}).";
      }
      {
        assertion = !cfg.builds.enable || cfg.builds.store != "";
        message = "services.lodestar-server.builds.store must be set while builds.enable is true.";
      }
      {
        # The server's `valid_store`: scheme, then [user@]host[:port], host not starting with `-`.
        assertion =
          !cfg.builds.enable
          ||
            builtins.match "ssh(-ng)?://([A-Za-z0-9._-]+@)?[A-Za-z0-9.][A-Za-z0-9.-]*(:[0-9]+)?" cfg.builds.store
            != null;
        message = "services.lodestar-server.builds.store = \"${cfg.builds.store}\" must be ssh-ng://[user@]host[:port] (or ssh://).";
      }
      {
        assertion =
          !cfg.builds.enable
          || (cfg.builds.publishCommand != [ ] && lib.head cfg.builds.publishCommand != "");
        message = "services.lodestar-server.builds.publishCommand must not be empty while builds.enable is true.";
      }
      {
        # The server's own `RepoConfig::resolve`: both shapes together is refused there too.
        assertion = cfg.repos == { } || cfg.repoUrl == null;
        message = "services.lodestar-server: repoUrl and repos must not both be set (config must set either \"repo_url\" (one repo) or \"repos\" (several repos), not both).";
      }
      {
        assertion = cfg.repos != { } || cfg.repoUrl != null;
        message = "services.lodestar-server: either repoUrl (one repo) or repos (several repos) must be set.";
      }
      {
        assertion = cfg.repos == { } || cfg.hosts == { };
        message = "services.lodestar-server.hosts must be empty while repos is set: list each repo's hosts at repos.<name>.hosts or repos.<name>.hostsFromFlake instead.";
      }
    ]
    ++ lib.concatLists (
      lib.mapAttrsToList (name: r: [
        {
          # The server's `is_valid_repo_name` (design D1).
          assertion = builtins.match "[a-z][a-z0-9-]{0,31}" name != null;
          message = "services.lodestar-server.repos.${name}: name \"${name}\" must match [a-z][a-z0-9-]{0,31}.";
        }
        {
          assertion = r.fetchTokenFile == null || lib.hasPrefix "https://" r.url;
          message = "services.lodestar-server.repos.${name}.fetchTokenFile needs an https:// url (repos.${name}.url = \"${r.url}\").";
        }
        {
          assertion = r.hostsFromFlake != (r.hosts != { });
          message = "services.lodestar-server.repos.${name}: exactly one of hostsFromFlake or a non-empty hosts is required.";
        }
        {
          assertion = r.promote == null || r.pushUrl != null;
          message = "services.lodestar-server.repos.${name}.pushUrl must be set while repos.${name}.promote is enabled (or set repos.${name}.promote = null).";
        }
      ]) cfg.repos
    )
    ++ map (name: {
      assertion = cfg.agentTokenFiles ? ${name};
      message = "services.lodestar-server.agentTokenFiles.${name} must be set: the server authenticates to every agent with its token file.";
    }) (lib.attrNames cfg.hosts)
    ++ lib.mapAttrsToList (name: path: {
      assertion = lib.hasPrefix "/" path && !(lib.hasPrefix builtins.storeDir path);
      message = "services.lodestar-server.agentTokenFiles.${name} must be an absolute path outside the Nix store (a secret file).";
    }) cfg.agentTokenFiles
    ++ lib.concatLists (
      lib.mapAttrsToList (name: sw: [
        {
          assertion = builtins.match "[a-z0-9_-]+" name != null;
          message = "services.lodestar-server.updates.software: name \"${name}\" must match [a-z0-9_-]+.";
        }
        {
          assertion = builtins.match "[A-Za-z0-9_-]+" sw.input != null;
          message = "services.lodestar-server.updates.software.${name}.input = \"${sw.input}\" must match [A-Za-z0-9_-]+.";
        }
        {
          assertion = builtins.match "[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+" sw.upstream.github != null;
          message = "services.lodestar-server.updates.software.${name}.upstream.github = \"${sw.upstream.github}\" must be owner/repo (letters, digits, `_`, `.`, `-`).";
        }
      ]) cfg.updates.software
    );

    users.users.lodestar-server = {
      isSystemUser = true;
      group = "lodestar-server";
      # ssh (StrictHostKeyChecking=accept-new) keeps its known_hosts under $HOME.
      home = stateDir;
    };
    users.groups.lodestar-server = { };

    # Lets the unprivileged server use `tailscale status` / `tailscale whois`.
    services.tailscale.extraSetFlags = [ "--operator=lodestar-server" ];

    # The dashboard is reached over the tailnet only.
    networking.firewall.interfaces.tailscale0.allowedTCPPorts = [ cfg.listenPort ];

    # The router entrance is open to the trusted proxies only, never to every source.
    networking.firewall.extraInputRules = lib.mkIf (proxyEnabled && config.networking.nftables.enable) (
      lib.concatStringsSep "\n" (
        lib.optional (
          ipv4Proxies != [ ]
        ) "ip saddr { ${lib.concatStringsSep ", " ipv4Proxies} } tcp dport ${proxyPort} accept"
        ++ lib.optional (
          ipv6Proxies != [ ]
        ) "ip6 saddr { ${lib.concatStringsSep ", " ipv6Proxies} } tcp dport ${proxyPort} accept"
      )
    );
    networking.firewall.extraCommands = lib.mkIf (proxyEnabled && !config.networking.nftables.enable) (
      lib.concatStringsSep "\n" (
        map (a: "iptables -A nixos-fw -p tcp -s ${a} --dport ${proxyPort} -j nixos-fw-accept") ipv4Proxies
        ++ map (
          a: "ip6tables -A nixos-fw -p tcp -s ${a} --dport ${proxyPort} -j nixos-fw-accept"
        ) ipv6Proxies
      )
    );

    environment.etc = {
      "lodestar-server/hosts.json".text = builtins.toJSON (
        lib.mapAttrsToList (name: h: {
          inherit name;
          inherit (h)
            system
            user
            channel
            os
            role
            location
            ;
          node_id = h.nodeId;
          dns_name = h.dnsName;
        }) cfg.hosts
      );
      "lodestar-server/links.json".text = builtins.toJSON (
        lib.mapAttrsToList (id: l: {
          inherit id;
          inherit (l)
            title
            url
            group
            description
            icon
            host
            ;
          check = {
            inherit (l.check) enable url;
            expect_status = l.check.expectStatus;
            insecure_tls = l.check.insecureTls;
          };
        }) cfg.links
      );
      "lodestar-server/config.json".text = builtins.toJSON (
        {
          listen = "${cfg.listenAddress}:${toString cfg.listenPort}";
          agent_port = cfg.agentPort;
          # Paths only: the tokens never enter the Nix store.
          agent_token_files = cfg.agentTokenFiles;
          links_file = "/etc/lodestar-server/links.json";
          state_dir = stateDir;
          access =
            if cfg.testing.disableAccess then
              { kind = "disabled"; }
            else
              {
                kind = "tailscale";
                allowed_users = cfg.allowedUsers;
                allowed_tags = cfg.allowedTags;
              };
          allowed_hosts = cfg.allowedHostnames;
          online =
            if cfg.testing.staticAddresses != null then
              {
                kind = "static";
                addresses = cfg.testing.staticAddresses;
              }
            else
              { kind = "tailscale"; };
          tailscale_bin = lib.getExe' config.services.tailscale.package "tailscale";
          nix_bin = "${config.nix.package}/bin/nix";
          updates = {
            inherit (cfg.updates) channel;
            interval_secs = cfg.updates.intervalSecs;
            upstream_interval_secs = cfg.updates.upstreamIntervalSecs;
            software = lib.mapAttrs (_: sw: {
              inherit (sw) input;
              upstream = {
                inherit (sw.upstream) github;
              };
            }) cfg.updates.software;
          }
          // lib.optionalAttrs (cfg.updates.repo != null) { repo = cfg.updates.repo; };
        }
        // (
          if hasRepos then
            { repos = repoEntries; }
          else
            {
              hosts_file = "/etc/lodestar-server/hosts.json";
              repo_url = cfg.repoUrl;
              # Only used by promote; without it nothing is ever pushed.
              push_url = if cfg.pushUrl != null then cfg.pushUrl else cfg.repoUrl;
              deploy_key_file = cfg.deployKeyFile;
              promote = if cfg.promote == null then null else { inherit (cfg.promote) from to; };
            }
        )
        // {
          builds = {
            inherit (cfg.builds) enable store;
            publish_command = cfg.builds.publishCommand;
            timeout_secs = cfg.builds.timeoutSecs;
          }
          // lib.optionalAttrs (cfg.builds.sshKeyFile != null) { ssh_key_file = cfg.builds.sshKeyFile; };
        }
        // lib.optionalAttrs (cfg.nixSandbox.readFiles != [ ]) {
          nix_sandbox_read_files = cfg.nixSandbox.readFiles;
        }
        // lib.optionalAttrs (cfg.metrics.address != null) { metrics.listen = metricsListen; }
        // lib.optionalAttrs (cfg.testing.pollSecs != null) { poll_secs = cfg.testing.pollSecs; }
        // lib.optionalAttrs proxyEnabled {
          proxy = {
            listen = proxySocket;
            trusted_proxies = cfg.trustedProxies;
            public_url = cfg.publicUrl;
            oidc = {
              inherit (cfg.oidc) issuer;
              client_id = cfg.oidc.clientId;
              client_secret_file = cfg.oidc.clientSecretFile;
              reader_group = cfg.oidc.readerGroup;
              admin_group = cfg.oidc.adminGroup;
            };
          };
        }
      );
    }
    // lib.mapAttrs' (name: hostsJson: {
      name = "lodestar-server/hosts-${name}.json";
      value = {
        text = hostsJson;
      };
    }) repoHostsJson;

    systemd.services.lodestar-server = {
      description = "Lodestar server";
      wantedBy = [ "multi-user.target" ];
      after = [
        "tailscaled.service"
        "network-online.target"
      ];
      wants = [ "network-online.target" ];
      environment.HOME = stateDir;
      path = [
        pkgs.git
        pkgs.openssh
        config.services.tailscale.package
      ];
      restartTriggers = [
        config.environment.etc."lodestar-server/config.json".source
        config.environment.etc."lodestar-server/hosts.json".source
        config.environment.etc."lodestar-server/links.json".source
      ]
      ++ map (name: config.environment.etc."lodestar-server/hosts-${name}.json".source) (
        lib.attrNames repoHostsJson
      );
      serviceConfig = {
        ExecStart = "${lib.getExe cfg.package} serve --config ${configPath}";
        User = "lodestar-server";
        Group = "lodestar-server";
        StateDirectory = "lodestar-server";
        # The tailnet address may not exist yet at boot: retry until it does.
        Restart = "on-failure";
        RestartSec = 5;
      };
    };
  };
}

# Several repos end to end (design 3.2, 4.1-4.3, 9's R-steps): a plain git:// remote whose
# own flake supplies `lodestar.hosts` (`hostsFromFlake`), and a second remote behind an
# https basic-auth `git http-backend` (nginx + fcgiwrap, the same shape the Rust test
# `lodestar-server/tests/token_fetch.rs` exercises in-process) that only `fetchTokenFile`
# can read - also discovered through its own flake's `lodestar.hosts`, so a host showing up
# there is proof the private fetch itself succeeded. One real apply against the plain
# remote's host, as `nix/tests/vm.nix` does, checks the rest of the server still works with
# `repos` set instead of the old options.
#
# NOT RUN HERE (this host has no KVM): written and evaluated only
# (`nix eval .#checks.x86_64-linux.vm-multirepo.drvPath`); the lead runs it elsewhere.
{ pkgs, modules }:
let
  user = "alice";
  serversUrl = "git://remote1/servers.git";
  # The snakeoil certificate nixpkgs' own tests use (as nix/tests/vm.nix reuses for
  # Kanidm); its domain stands in for remote2's name, resolved by hand below.
  certs = import "${pkgs.path}/nixos/tests/common/acme/server/snakeoil-certs.nix";
  domain = certs.domain;
  certsPath = pkgs.runCommand "snakeoil-certs" { } ''
    mkdir $out
    cp ${certs.${domain}.cert} $out/snakeoil.crt
    cp ${certs.${domain}.key} $out/snakeoil.key
  '';
  workstationsUrl = "https://${domain}/workstations.git";
  # TEST ONLY: shared by remote2's htpasswd and the server's fetchTokenFile content.
  workstationsToken = "very-strong-test-only-token-for-workstations";

  revFile = "/var/lib/lodestar-agent/fake-revision";
  fakeRebuild = pkgs.writeShellScript "fake-rebuild" ''
    echo "$2" > ${revFile}
  '';
  fakeRevision = pkgs.writeShellScript "fake-revision" ''
    ${pkgs.coreutils}/bin/cat ${revFile} 2>/dev/null || true
  '';

  # TEST ONLY: a fixed token per agent host, written by tmpfiles at boot (real deployments
  # use a secrets module; see nix/tests/vm.nix for the same pattern).
  agentToken = host: builtins.hashString "sha256" "lodestar-vm-multirepo-test-only-${host}";
  managedHosts = [ "laptop1" ];

  agentNode = {
    imports = modules;
    services.lodestar-agent = {
      enable = true;
      inherit user;
      repoUrl = serversUrl;
      channel = "unstable";
      managerHost = "manager";
      listen = "0.0.0.0:7461";
      rebuildCommand = [ "${fakeRebuild}" ];
      revisionCommand = [ "${fakeRevision}" ];
      tokenFile = "/run/lodestar-agent-token";
    };
    systemd.tmpfiles.rules = [
      "f /run/lodestar-agent-token 0400 root root - ${agentToken "laptop1"}"
    ];
    users.users.${user}.isNormalUser = true;
    environment.systemPackages = [ pkgs.git ];
    # TEST ONLY: the module opens the agent port on tailscale0, which these VMs lack.
    networking.firewall.interfaces.eth1.allowedTCPPorts = [ 7461 ];
  };
in
pkgs.testers.runNixOSTest {
  name = "lodestar-vm-multirepo";

  nodes = {
    # The `servers` repo: a plain git daemon, no auth, `hostsFromFlake`.
    remote1 =
      { ... }:
      {
        services.gitDaemon = {
          enable = true;
          basePath = "/srv/git";
          exportAll = true;
        };
        systemd.tmpfiles.rules = [ "d /srv/git 0755 root root -" ];
        environment.systemPackages = [ pkgs.git ];
        programs.git = {
          enable = true;
          config.safe.directory = "*";
        };
        networking.firewall.allowedTCPPorts = [ 9418 ];
      };

    # The `workstations` repo: `git http-backend` (fcgiwrap) behind nginx Basic auth, the
    # username `x-access-token` and the fetch token file's content as the password - the
    # same contract `lodestar-server git-credential` answers (design 3.2).
    remote2 =
      { config, ... }:
      {
        networking.firewall.allowedTCPPorts = [ 443 ];
        users.users.git-http = {
          isSystemUser = true;
          group = "git-http";
        };
        users.groups.git-http = { };
        systemd.tmpfiles.rules = [ "d /srv/git 0755 git-http git-http -" ];
        services.fcgiwrap.instances.git = {
          process = {
            user = "git-http";
            group = "git-http";
          };
          socket = {
            inherit (config.services.nginx) user group;
          };
        };
        services.nginx = {
          enable = true;
          virtualHosts."${domain}" = {
            onlySSL = true;
            sslCertificate = "${certsPath}/snakeoil.crt";
            sslCertificateKey = "${certsPath}/snakeoil.key";
            locations."/".extraConfig = ''
              auth_basic "workstations";
              auth_basic_user_file /etc/git-http/htpasswd;
              include ${config.services.nginx.package}/conf/fastcgi_params;
              fastcgi_param PATH_INFO $uri;
              fastcgi_param GIT_HTTP_EXPORT_ALL "";
              fastcgi_param GIT_PROJECT_ROOT /srv/git;
              fastcgi_param SCRIPT_FILENAME ${pkgs.git}/libexec/git-core/git-http-backend;
              fastcgi_pass unix:${config.services.fcgiwrap.instances.git.socket.address};
            '';
          };
        };
        # TEST ONLY: unhashed secret directly in the store, for ease of testing (as
        # nixpkgs' own nixos/tests/gitolite-fcgiwrap.nix does for the same reason).
        environment.etc."git-http/htpasswd".source = pkgs.runCommand "htpasswd" { } ''
          ${pkgs.apacheHttpd}/bin/htpasswd -bc "$out" x-access-token ${workstationsToken}
        '';
      };

    manager =
      { nodes, ... }:
      {
        imports = modules;
        environment.systemPackages = [ pkgs.jq ];
        # Trusts the snakeoil CA and finds remote2 by the domain its certificate names.
        security.pki.certificateFiles = [ certs.ca.cert ];
        networking.hosts.${nodes.remote2.networking.primaryIPAddress} = [ domain ];
        systemd.tmpfiles.rules = [
          "d /run/lodestar-server-tokens 0700 lodestar-server lodestar-server -"
        ]
        ++ map (
          host:
          "f /run/lodestar-server-tokens/${host} 0400 lodestar-server lodestar-server - ${agentToken host}"
        ) managedHosts
        ++ [
          "f /run/lodestar-server-tokens/workstations-fetch 0400 lodestar-server lodestar-server - ${workstationsToken}"
        ];
        networking.firewall.interfaces.eth1.allowedTCPPorts = [ 8080 ];
        services.lodestar-server = {
          enable = true;
          repos = {
            servers = {
              url = serversUrl;
              hostsFromFlake = true;
              promote = null;
            };
            workstations = {
              url = workstationsUrl;
              fetchTokenFile = "/run/lodestar-server-tokens/workstations-fetch";
              hostsFromFlake = true;
              promote = null;
            };
          };
          agentTokenFiles = pkgs.lib.genAttrs managedHosts (host: "/run/lodestar-server-tokens/${host}");
          listenAddress = "0.0.0.0";
          testing = {
            disableAccess = true;
            pollSecs = 5;
            staticAddresses = {
              laptop1 = nodes.laptop1.networking.primaryIPAddress;
            };
          };
        };
      };

    laptop1 = agentNode;
  };

  testScript = ''
    import json

    def snapshot():
        return json.loads(manager.succeed("curl -sf localhost:8080/api/snapshot"))

    def apply(name):
        out = manager.succeed(
            f"curl -s -w '\\n%{{http_code}}' -X POST -H 'X-Lodestar: 1' localhost:8080/api/hosts/{name}/apply"
        )
        body, code = out.strip().rsplit("\n", 1)
        assert code == "202", f"apply {name}: HTTP {code}: {body}"
        return json.loads(body)

    start_all()

    # `servers`: a plain remote whose own flake lists `laptop1` (hostsFromFlake).
    remote1.wait_for_unit("git-daemon.service")
    remote1.succeed("""
      set -e
      export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
      git init -q -b unstable /tmp/servers
      cat > /tmp/servers/flake.nix <<'FLAKE'
    {
      outputs = _: {
        lodestar.hosts.laptop1 = {
          channel = "unstable";
          user = "alice";
          os = "linux";
          system = "x86_64-linux";
        };
      };
    }
    FLAKE
      cd /tmp/servers
      git add flake.nix
      git commit -q -m c0
      echo '# c1' >> flake.nix
      git commit -q -am c1
      git clone -q --bare /tmp/servers /srv/git/servers.git
    """)
    servers_head = remote1.succeed("git -C /tmp/servers rev-parse unstable").strip()

    # `workstations`: behind Basic auth; its flake lists `ws1`, readable only once the
    # server's fetchTokenFile lets it fetch this remote at all.
    remote2.wait_for_unit("nginx.service")
    remote2.wait_for_file("/run/fcgiwrap-git.sock")
    remote2.succeed("""
      set -e
      export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
      git init -q -b unstable /tmp/workstations
      cat > /tmp/workstations/flake.nix <<'FLAKE'
    {
      outputs = _: {
        lodestar.hosts.ws1 = {
          channel = "unstable";
          user = "alice";
          os = "linux";
          system = "x86_64-linux";
        };
      };
    }
    FLAKE
      cd /tmp/workstations
      git add flake.nix
      git commit -q -m c0
      git clone -q --bare /tmp/workstations /srv/git/workstations.git
      chown -R git-http:git-http /srv/git/workstations.git
    """)

    # The remote itself gates on the token: wrong credentials are refused before the
    # server is ever asked to use the right one.
    code = remote2.succeed(
        "curl -sk -o /dev/null -w '%{http_code}' -u x-access-token:wrong "
        "--resolve ${domain}:443:127.0.0.1 "
        "'https://${domain}/workstations.git/info/refs?service=git-upload-pack'"
    ).strip()
    assert code == "401", code

    manager.wait_for_unit("lodestar-server.service")
    manager.wait_for_open_port(8080)
    laptop1.wait_for_unit("lodestar-agent.service")
    laptop1.wait_for_open_port(7461)
    laptop1.succeed(
        "su - alice -c 'git clone -q -b unstable git://remote1/servers.git ~/.flake "
        "&& git -C ~/.flake reset -q --hard HEAD~1'"
    )

    # `servers`' flake-sourced host list reached the dashboard (hostsFromFlake, 4.1-4.2).
    manager.wait_until_succeeds(
        "curl -sf localhost:8080/api/snapshot | jq -e '.hosts[] | select(.name==\"laptop1\")'",
        timeout=60,
    )

    # `workstations` is only reachable with the right token: ws1 showing up proves the
    # private fetch succeeded (3.2), not just that the repo is configured.
    manager.wait_until_succeeds(
        "curl -sf localhost:8080/api/snapshot | jq -e '.hosts[] | select(.name==\"ws1\")'",
        timeout=60,
    )

    # The rest of the server still works with `repos` set: a real apply against the
    # `servers` host, as nix/tests/vm.nix checks for the old options.
    res = apply("laptop1")
    assert res["agent_status"] in ("202", "200"), res
    manager.wait_until_succeeds(
        f"curl -sf localhost:8080/api/snapshot | jq -e '.hosts[] | select(.name==\"laptop1\") | .running == \"{servers_head}\"'"
    )
  '';
}

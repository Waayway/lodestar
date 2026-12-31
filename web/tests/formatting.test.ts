// Labels and copy: everything the dashboard says about a host, an apply or the fleet.
import { describe, expect, it } from "vitest";
import type { ApplyRecord } from "@/bindings/ApplyRecord";
import type { HostView } from "@/bindings/HostView";
import type { AuditEvent } from "@/bindings/AuditEvent";
import type { CheckoutStatus } from "@/bindings/CheckoutStatus";
import {
  activationText,
  agentStatusText,
  applyBadge,
  auditLine,
  behindLabel,
  channelRole,
  checkoutFlags,
  fleetCounts,
  GROUP_MODES,
  groupHosts,
  hostGroup,
  hostStatus,
  hostTone,
  locationLabel,
  needsAttention,
  onlineLabel,
  osBrand,
  osLabel,
  roleLabel,
  shortRev,
  skipReasonText,
  triggerLabel,
} from "@/lib/format";
import { hostStatusStyle } from "@/lib/tones";
import { GROUP_KEY, readGroupMode, writeGroupMode } from "@/lib/groupMode";
import { ago, durationLabel } from "@/lib/time";

const REV = "0123456789abcdef0123456789abcdef01234567";

function host(over: Partial<HostView>): HostView {
  return {
    name: "desktop",
    os: "nixos",
    role: null,
    location: null,
    channel: "unstable",
    online: "on",
    last_seen: null,
    running: REV,
    running_dirty: false,
    behind: 0,
    checkout: null,
    last_apply: null,
    desired_apply_id: null,
    last_activation: null,
    versions: {},
    ...over,
  };
}

function apply(over: Partial<ApplyRecord>): ApplyRecord {
  return {
    apply_id: "a1",
    commit: REV,
    state: "ok",
    skip_reason: null,
    message: null,
    exit_code: null,
    started_at: 100,
    finished_at: 110,
    ...over,
  };
}

describe("shortRev", () => {
  it("keeps 7 characters", () => {
    expect(shortRev(REV)).toBe("0123456");
  });
  it("keeps -dirty", () => {
    expect(shortRev(`${REV}-dirty`)).toBe("0123456-dirty");
  });
  it("leaves short strings alone", () => {
    expect(shortRev("unknown")).toBe("unknown");
  });
});

describe("behindLabel", () => {
  it("up to date", () => expect(behindLabel(0)).toBe("up to date"));
  it("n behind", () => expect(behindLabel(3)).toBe("3 behind"));
  it("unknown", () => expect(behindLabel(null)).toBe("unknown"));
});

describe("onlineLabel", () => {
  const now = 10_000;
  it("off with last seen", () => {
    expect(onlineLabel(host({ online: "off", last_seen: now - 5 * 60 }), now)).toBe(
      "Off · last seen 5m ago",
    );
  });
  it("off, last seen hours ago", () => {
    expect(onlineLabel(host({ online: "off", last_seen: now - 2 * 3600 - 30 }), now)).toBe(
      "Off · last seen 2h ago",
    );
  });
  it("off, never seen", () => {
    expect(onlineLabel(host({ online: "off", last_seen: null }), now)).toBe("Off");
  });
  it("agent unreachable", () => {
    expect(onlineLabel(host({ online: "agent_unreachable" }), now)).toBe("Agent not answering");
  });
  it("on", () => {
    expect(onlineLabel(host({ online: "on" }), now)).toBe("Online");
  });
});

describe("applyBadge", () => {
  it("no apply yet", () => {
    expect(applyBadge(null)).toEqual({ text: "Never applied", tone: "idle" });
  });
  it("running", () => {
    expect(applyBadge(apply({ state: "running", finished_at: null }))).toEqual({
      text: "Applying",
      tone: "running",
    });
  });
  it("ok", () => {
    expect(applyBadge(apply({ state: "ok", exit_code: 0 }))).toEqual({
      text: "Applied",
      tone: "ok",
    });
  });
  it("skipped on a dirty checkout", () => {
    expect(applyBadge(apply({ state: "skipped", skip_reason: "dirty" }))).toEqual({
      text: "Skipped: local changes in the checkout",
      tone: "skipped",
    });
    expect(
      applyBadge(apply({ state: "skipped", skip_reason: "dirty" }), "/home/alice/infra"),
    ).toEqual({ text: "Skipped: local changes in /home/alice/infra", tone: "skipped" });
  });
  it("failed build with exit code", () => {
    expect(
      applyBadge(
        apply({ state: "failed", exit_code: 1, message: "nix build failed (exit status: 1)" }),
      ),
    ).toEqual({ text: "Build failed (exit 1)", tone: "failed" });
  });
  it("failed without exit code", () => {
    expect(applyBadge(apply({ state: "failed", message: "interrupted" }))).toEqual({
      text: "Failed",
      tone: "failed",
    });
  });
  it("idle", () => {
    expect(applyBadge(apply({ state: "idle" }))).toEqual({ text: "Idle", tone: "idle" });
  });
});

describe("hostStatus", () => {
  const now = 10_000;
  const text = (over: Partial<HostView>) => hostStatus(host(over), now);

  it("takes the apply that is running, failed or was skipped first", () => {
    expect(text({ online: "off", behind: 9, last_apply: apply({ state: "running" }) })).toEqual({
      tone: "running",
      text: "Applying",
      behind: null,
    });
    expect(
      text({ online: "agent_unreachable", last_apply: apply({ state: "failed", exit_code: 4 }) }),
    ).toEqual({ tone: "failed", text: "Failed (exit 4)", behind: null });
    expect(text({ online: "off", last_apply: apply({ state: "skipped", skip_reason: "dirty" }) })).toEqual({
      tone: "skipped",
      text: "Skipped: local changes in the checkout",
      behind: null,
    });
  });

  it("then an agent that does not answer, then off", () => {
    expect(text({ online: "agent_unreachable" })).toEqual({
      tone: "warn",
      text: "Agent not answering",
      behind: null,
    });
    expect(text({ online: "off", last_seen: now - 7200 })).toEqual({
      tone: "off",
      text: "Off · last seen 2h ago",
      behind: null,
    });
  });

  it("then how the machine stands, with the behind note only when nothing is wrong", () => {
    expect(text({ behind: 0 })).toEqual({ tone: "ok", text: "Up to date", behind: null });
    const applied = apply({ state: "ok" });
    expect(text({ behind: 11, last_apply: applied })).toEqual({ tone: "idle", text: "Applied", behind: "11 behind" });
  });

  it("claims no apply for a machine never applied, or one whose distance is unknown", () => {
    expect(text({ behind: 11 })).toEqual({ tone: "unknown", text: "Never applied", behind: "11 behind" });
    expect(text({ behind: null })).toEqual({ tone: "unknown", text: "Unknown", behind: null });
    expect(text({ behind: null, last_apply: apply({ state: "ok" }) })).toEqual({
      tone: "unknown",
      text: "Unknown",
      behind: null,
    });
    expect(hostStatusStyle.unknown.tone).toBe("neutral");
  });
});

describe("roleLabel", () => {
  it("names the role, and says nothing when the host does not", () => {
    expect(roleLabel("server")).toBe("server");
    expect(roleLabel("workstation")).toBe("workstation");
    expect(roleLabel(null)).toBeNull();
  });
});

describe("locationLabel", () => {
  it("reads an unset location as home, and anything else as away", () => {
    expect(locationLabel(null)).toEqual({ text: "home", away: false });
    expect(locationLabel("home")).toEqual({ text: "home", away: false });
    expect(locationLabel("hetzner")).toEqual({ text: "hetzner", away: true });
    // A site nobody has named yet needs no change here.
    expect(locationLabel("office")).toEqual({ text: "office", away: true });
  });
});

describe("skipReasonText", () => {
  it("has a distinct phrase for every reason", () => {
    const reasons = [
      "fetch_failed",
      "commit_not_found",
      "commit_not_on_channel",
      "wrong_branch",
      "dirty",
      "not_fast_forward",
    ] as const;
    const texts = reasons.map((r) => skipReasonText(r));
    for (const t of texts) expect(t).toMatch(/^[a-z].{8,}$/);
    expect(new Set(texts).size).toBe(reasons.length);
    expect(skipReasonText("dirty")).toBe("local changes in the checkout");
    expect(skipReasonText("wrong_branch", "/Users/alice/.flake")).toBe(
      "/Users/alice/.flake is on a different branch",
    );
  });
});

describe("time labels", () => {
  it("ago", () => {
    expect(ago(100, 130)).toBe("just now");
    expect(ago(0, 5 * 60)).toBe("5m ago");
    expect(ago(0, 3 * 86400)).toBe("3d ago");
    expect(ago(200, 100)).toBe("just now");
  });
  it("durationLabel", () => {
    expect(durationLabel(null, null, 100)).toBe("");
    expect(durationLabel(100, 145, 999)).toBe("45s");
    expect(durationLabel(100, null, 225)).toBe("2m 05s");
  });
});

describe("agentStatusText", () => {
  it("is silent when the apply started, and explains every other answer", () => {
    expect(agentStatusText("desktop", "202")).toBeNull();
    expect(agentStatusText("desktop", "200")).toBe("desktop already ran this apply");
    expect(agentStatusText("desktop", "unreachable")).toBe(
      "desktop: agent not answering. The apply is queued and sent when it is back.",
    );
    expect(agentStatusText("desktop", "409")).toMatch(/^desktop is busy/);
    expect(agentStatusText("desktop", "error")).toBe("desktop: the agent returned an error");
  });
});

describe("fleetCounts", () => {
  it("splits the fleet into up to date, updating and needing attention", () => {
    const hosts = [
      host({ name: "a", behind: 0, last_apply: apply({ state: "ok" }) }),
      host({ name: "b", behind: 2, last_apply: apply({ state: "running", finished_at: null }) }),
      host({ name: "c", behind: 1, last_apply: apply({ state: "failed" }) }),
      host({ name: "d", online: "off", behind: 3, last_apply: apply({ state: "skipped", skip_reason: "dirty" }) }),
      host({ name: "e", online: "agent_unreachable", behind: 0 }),
      host({ name: "f", behind: 4 }),
    ];
    expect(fleetCounts(hosts)).toEqual({ total: 6, upToDate: 1, updating: 1, attention: 3 });
    expect(fleetCounts([])).toEqual({ total: 0, upToDate: 0, updating: 0, attention: 0 });
  });
});

describe("checkoutFlags", () => {
  const co = (over: Partial<CheckoutStatus>): CheckoutStatus => ({
    branch: "main",
    head: REV,
    dirty: false,
    untracked: 0,
    ahead: 0,
    last_fetch_at: null,
    flake_path: null,
    ...over,
  });
  it("is empty for a clean checkout of the running system", () => {
    expect(checkoutFlags(co({}), REV)).toEqual([]);
    expect(checkoutFlags(co({}), `${REV}-dirty`)).toEqual([]);
  });
  it("lists local changes, untracked files, commits ahead and a different checkout", () => {
    expect(checkoutFlags(co({ dirty: true, untracked: 2, ahead: 1, head: "f".repeat(40) }), REV)).toEqual([
      { text: "local changes", warn: true },
      { text: "2 untracked", warn: false },
      { text: "1 ahead", warn: true },
      { text: "checkout is not the running system", warn: true },
    ]);
  });
});

describe("activationText", () => {
  it("joins age, revision, trigger and generation", () => {
    const e = { line: 1, time: 0, store_path: "/nix/store/x", revision: REV, generation: 11, trigger: "apply:a1", sudo_user: null };
    expect(activationText(e, 7200)).toBe("2h ago · 0123456 · Lodestar apply · gen 11");
    expect(activationText({ ...e, generation: null, trigger: "manual", sudo_user: "alice" }, 30)).toBe(
      "just now · 0123456 · manual (alice)",
    );
  });
});

describe("triggerLabel", () => {
  it("names Lodestar applies and manual switches", () => {
    expect(triggerLabel({ trigger: "apply:a1", sudo_user: null })).toBe("Lodestar apply");
    expect(triggerLabel({ trigger: "manual", sudo_user: "alice" })).toBe("manual (alice)");
    expect(triggerLabel({ trigger: "manual", sudo_user: null })).toBe("manual");
    expect(triggerLabel({ trigger: "boot", sudo_user: null })).toBe("boot");
  });
});

describe("channelRole and OS", () => {
  it("draws the promote target as stable and its source as unstable", () => {
    const pair = { from: "main", to: "release" };
    expect(channelRole("release", pair)).toBe("stable");
    expect(channelRole("main", pair)).toBe("unstable");
    expect(channelRole("other", pair)).toBe("other");
    expect(channelRole("stable", null)).toBe("stable");
    expect(channelRole("main", null)).toBe("other");
  });
  it("maps agent OS words to brands and labels", () => {
    expect(osBrand("nixos")).toBe("nixos");
    expect(osBrand("linux")).toBe("nixos");
    expect(osBrand("darwin")).toBe("apple");
    expect(osBrand("freebsd")).toBeNull();
    expect(osLabel("darwin")).toBe("macOS");
    expect(osLabel("linux")).toBe("NixOS");
    expect(osLabel("freebsd")).toBe("freebsd");
  });
});

describe("auditLine", () => {
  const ev = (over: Partial<AuditEvent>): AuditEvent => ({
    id: 1,
    time: 0,
    host: "desktop",
    kind: "apply_requested",
    actor: "alice@example.com",
    details: {},
    ...over,
  });
  it("apply requested", () => {
    expect(auditLine(ev({ details: { commit: REV, apply_id: "a1", channel: "unstable" } }))).toEqual({
      icon: "apply",
      title: "Apply newest on desktop",
      meta: "alice@example.com · 0123456",
    });
  });
  it("apply finished, in the badge's words", () => {
    const rec = apply({ state: "failed", exit_code: 1, message: "nix build failed" });
    expect(auditLine(ev({ kind: "apply_finished", actor: "agent", details: rec as never }))).toEqual({
      icon: "failed",
      title: "desktop · Build failed (exit 1)",
      meta: "apply · 0123456",
    });
  });
  it("activations by an apply and by hand", () => {
    expect(
      auditLine(ev({ kind: "activation", details: { trigger: "apply:a1", revision: REV, sudo_user: null } })),
    ).toEqual({ icon: "applied", title: "desktop switched to 0123456", meta: "activation · apply" });
    expect(
      auditLine(ev({ kind: "activation", details: { trigger: "manual", revision: REV, sudo_user: "alice" } })),
    ).toEqual({ icon: "activation", title: "desktop switched by hand", meta: "activation · manual · alice" });
  });
  it("promote, and kinds it doesn't know", () => {
    expect(
      auditLine(ev({ kind: "promote", host: null, details: { commit: REV, previous: null, channel: "stable" } })),
    ).toEqual({ icon: "promote", title: "stable moved to 0123456", meta: "promote · alice@example.com" });
    expect(auditLine(ev({ kind: "something_new", details: null }))).toEqual({
      icon: "other",
      title: "something_new on desktop",
      meta: "alice@example.com",
    });
  });
  it("promote names repo:channel when the details carry a repo", () => {
    expect(
      auditLine(
        ev({
          kind: "promote",
          host: null,
          details: { commit: REV, previous: null, channel: "stable", repo: "servers" },
        }),
      ),
    ).toEqual({ icon: "promote", title: "servers:stable moved to 0123456", meta: "promote · alice@example.com" });
  });
});

describe("hostTone and needs attention", () => {
  it("classifies a machine the same in the tiles and the row", () => {
    const offFailed = host({ online: "off", behind: 1, last_apply: apply({ state: "failed" }) });
    expect(hostTone(offFailed)).toBe("failed");
    expect(needsAttention(hostTone(offFailed))).toBe(true);
    expect(fleetCounts([offFailed]).attention).toBe(1);

    const offOk = host({ online: "off", behind: 0, last_apply: apply({ state: "ok" }) });
    expect(hostTone(offOk)).toBe("off");
    expect(needsAttention(hostTone(offOk))).toBe(false);
    expect(fleetCounts([offOk])).toEqual({ total: 1, upToDate: 1, updating: 0, attention: 0 });

    const unreachable = host({ online: "agent_unreachable", last_apply: apply({ state: "ok" }) });
    expect(hostTone(unreachable)).toBe("warn");
    expect(fleetCounts([unreachable]).attention).toBe(1);

    const running = host({ online: "off", last_apply: apply({ state: "running", finished_at: null }) });
    expect(hostTone(running)).toBe("running");
    expect(fleetCounts([running]).updating).toBe(1);
  });
  it("agrees for every combination of online state, apply state and behind", () => {
    const onlines = ["on", "agent_unreachable", "off"] as const;
    const states = [null, "idle", "running", "ok", "skipped", "failed"] as const;
    for (const online of onlines)
      for (const state of states)
        for (const behind of [0, 2, null]) {
          const h = host({ online, behind, last_apply: state ? apply({ state }) : null });
          const c = fleetCounts([h]);
          const t = hostTone(h);
          expect(c.updating).toBe(t === "running" ? 1 : 0);
          expect(c.attention).toBe(needsAttention(t) ? 1 : 0);
        }
  });
});

describe("groupHosts by status", () => {
  it("sections the machines by status, by channel then name inside a section", () => {
    const groups = groupHosts(
      [
        host({ name: "desktop", channel: "unstable" }),
        host({ name: "nas", channel: "stable", last_apply: apply({ state: "failed" }) }),
        host({ name: "builder", channel: "stable", behind: 4 }),
        host({ name: "router", channel: "stable", online: "off" }),
        host({ name: "laptop", channel: "unstable", last_apply: apply({ state: "running" }) }),
        host({ name: "monitor", channel: "stable", online: "agent_unreachable" }),
        host({ name: "cache", channel: "stable", last_apply: apply({ state: "skipped", skip_reason: "dirty" }) }),
      ],
      "status",
    );
    expect(groups.map((g) => [g.key, g.label, g.hosts.map((h) => h.name)])).toEqual([
      ["attention", "Needs attention", ["cache", "monitor", "nas"]],
      ["updating", "Updating", ["laptop"]],
      ["off", "Off", ["router"]],
      // Behind its channel is still applied, so `builder` is ok.
      ["ok", "OK", ["builder", "desktop"]],
    ]);
  });
  it("leaves out a section with no machines, and keeps every machine exactly once", () => {
    expect(groupHosts([], "status").length).toBe(0);
    const ok = host({ name: "desktop" });
    expect(groupHosts([ok], "status").map((g) => g.key)).toEqual(["ok"]);

    const onlines = ["on", "agent_unreachable", "off"] as const;
    const states = [null, "idle", "running", "ok", "skipped", "failed"] as const;
    const hosts = onlines.flatMap((online, index) =>
      states.map((state, inner) =>
        host({ name: `host-${index}-${inner}`, online, last_apply: state ? apply({ state }) : null }),
      ),
    );
    const groups = groupHosts(hosts, "status");
    expect(groups.every((g) => g.hosts.length > 0)).toBe(true);
    expect(groups.flatMap((g) => g.hosts).length).toBe(hosts.length);
    // Every machine lands where its own status cell puts it.
    for (const g of groups) for (const h of g.hosts) expect(hostGroup(h, "status")).toBe(g.key);
  });
});

describe("groupHosts by type", () => {
  it("sections the machines by what they are, servers first, by channel then name inside", () => {
    const groups = groupHosts(
      [
        host({ name: "desktop", role: "workstation", channel: "unstable" }),
        host({ name: "nas", role: "server", channel: "stable" }),
        host({ name: "laptop", role: "workstation", channel: "stable" }),
        host({ name: "builder", role: "server", channel: "stable" }),
      ],
      "type",
    );
    expect(groups.map((g) => [g.key, g.label, g.hosts.map((h) => h.name)])).toEqual([
      ["server", "Servers", ["builder", "nas"]],
      ["workstation", "Workstations", ["laptop", "desktop"]],
    ]);
  });

  it("puts a machine that does not say what it is with the servers, as its role chip reads it", () => {
    expect(hostGroup(host({ role: null }), "type")).toBe("server");
    expect(groupHosts([host({ name: "mystery", role: null })], "type").map((g) => g.key)).toEqual(["server"]);
  });

  it("leaves out a section with no machines, and keeps every machine exactly once", () => {
    expect(groupHosts([], "type").length).toBe(0);
    expect(groupHosts([host({ name: "desktop", role: "workstation" })], "type").map((g) => g.key)).toEqual([
      "workstation",
    ]);

    const roles = ["server", "workstation", null] as const;
    const hosts = roles.map((role, index) => host({ name: `host-${index}`, role }));
    const groups = groupHosts(hosts, "type");
    expect(groups.every((g) => g.hosts.length > 0)).toBe(true);
    expect(groups.flatMap((g) => g.hosts).length).toBe(hosts.length);
    for (const g of groups) for (const h of g.hosts) expect(hostGroup(h, "type")).toBe(g.key);
  });

  it("does not care about a machine's status: the same machine sits under its own type", () => {
    const states = [null, "running", "ok", "skipped", "failed"] as const;
    for (const state of states)
      for (const role of ["server", "workstation"] as const)
        expect(hostGroup(host({ role, last_apply: state ? apply({ state }) : null }), "type")).toBe(role);
  });
});

describe("the stored grouping mode", () => {
  it("falls back to status when nothing is stored, the value is junk, or storage throws", () => {
    expect(readGroupMode({ getItem: () => null })).toBe("status");
    expect(readGroupMode({ getItem: () => "location" })).toBe("status");
    expect(
      readGroupMode({
        getItem: () => {
          throw new Error("blocked");
        },
      }),
    ).toBe("status");
  });

  it("reads back every mode the toggle offers", () => {
    for (const mode of GROUP_MODES) expect(readGroupMode({ getItem: () => mode })).toBe(mode);
  });

  it("stores a mode under one key, clears the key for the default, and survives blocked storage", () => {
    const store = new Map<string, string>();
    const storage = {
      setItem: (k: string, v: string) => void store.set(k, v),
      removeItem: (k: string) => void store.delete(k),
    };
    writeGroupMode("type", storage);
    expect([...store]).toEqual([[GROUP_KEY, "type"]]);
    writeGroupMode("status", storage);
    expect(store.size).toBe(0);

    const broken = {
      setItem: () => {
        throw new Error("blocked");
      },
      removeItem: () => {
        throw new Error("blocked");
      },
    };
    expect(() => writeGroupMode("type", broken)).not.toThrow();
    expect(() => writeGroupMode("status", broken)).not.toThrow();
  });
});

describe("auditLine for server events", () => {
  const ev = (kind: string, details: object, host: string | null = null): AuditEvent => ({
    id: 1,
    time: 0,
    host,
    kind,
    actor: "alice",
    details: details as never,
  });
  const commit = REV;

  it("words update runs, build retries and refusals", () => {
    expect(auditLine(ev("update", { input: "nixpkgs", result: "build-failed", host: "router" }))).toEqual({
      icon: "failed",
      title: "Update of nixpkgs: build failed",
      meta: "update · router",
    });
    expect(auditLine(ev("update", { input: "nixpkgs", result: "pushed", commit, changes: [] })).meta).toBe("update · 0123456");
    expect(auditLine(ev("build-retry", { commit, hosts: ["router", "nas"] }))).toEqual({
      icon: "other",
      title: "Build of 0123456 retried",
      meta: "alice · router, nas",
    });
    expect(auditLine(ev("apply-refused", { commit, channel: "stable", repo: "servers", failed_hosts: ["nas"] }))).toEqual({
      icon: "failed",
      title: "Apply of 0123456 on servers:stable refused",
      meta: "alice · build failed on nas",
    });
    expect(auditLine(ev("promote-refused", { commit, channel: "stable", repo: "default", reason: "its build has not finished" }))).toEqual({
      icon: "failed",
      title: "Promote of 0123456 to stable refused",
      meta: "alice · its build has not finished",
    });
  });

  it("does not name an unknown revision as a commit", () => {
    const line = auditLine(ev("activation", { trigger: "boot", revision: "unknown" }, "hephaestus"));
    expect(line.title).toBe("hephaestus switched to a new system");
  });
});
